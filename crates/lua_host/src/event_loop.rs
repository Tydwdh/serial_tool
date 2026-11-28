//! 插件常驻事件循环：建沙箱、装 `ctx`、跑脚本、分发总线事件，直到停止或没有活动。
//!
//! 一条插件线程的全部输入（总线接收端、停止/存活标记、宿主服务、结局槽）收在
//! `PluginEventLoop` 里；组装点在 `runtime::run_plugin`，本文件只负责推进循环。
//!
//! 职责边界：`ctx.*` 的安装归 `ctx`，定时器/任务唤醒计算归 `scheduler`，插件命令事件归
//! `command`，VM 构造与加固归 `sandbox`。本文件是唯一决定"插件什么时候该醒来、什么时候
//! 该结束"的地方。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, RecvTimeoutError};
use mlua::{Function, Lua, Table, Value};
use parking_lot::Mutex as ParkingMutex;

use tool_core::{Event, LogLevel, Payload, topic_matches, topics};
use tool_databus::{DataBus, Subscription, TopicFilter};
use tool_transport::{TransportManager, serial_topics};

use crate::api::task::{call_disable, install_task_helpers, process_tasks};
use crate::command::handle_plugin_command_event;
use crate::convert::event_to_lua_table;
use crate::ctx::install_ctx;
use crate::globals::{
    PLUGIN_CALLBACKS, PLUGIN_COMMANDS, PLUGIN_TASKS, PLUGIN_TIMERS, TASK_FINISHED,
};
use crate::host_services::{LuaHostServices, line_buffer_key};
use crate::sandbox::sandbox_lua;
use crate::scheduler::{min_wait, next_task_wait, next_timer_wait, process_timers};
use crate::{LuaRunConfig, LuaRunState, has_permission};

const LUA_PLUGIN_INTERNAL_SERIAL_RX_CAPACITY: usize = 4096;
const LUA_PLUGIN_INTERNAL_SERIAL_RX_DRAIN_LIMIT: usize = 512;

/// 一条插件事件线程的完整环境。
///
/// 这些值在 `run_plugin` 里已经是现成的局部变量，字段直接由结构体字面量装配；把循环
/// 需要的借用集中到 `&self` 上，循环体不再逐个接收参。
pub(crate) struct PluginEventLoop {
    pub(crate) source: String,
    pub(crate) config: LuaRunConfig,
    pub(crate) bus: DataBus,
    pub(crate) transport: TransportManager,
    pub(crate) event_receiver: Receiver<Event>,
    pub(crate) stop: Arc<AtomicBool>,
    pub(crate) alive: Arc<AtomicBool>,
    pub(crate) host_services: LuaHostServices,
    pub(crate) outcome: Arc<ParkingMutex<Option<LuaRunState>>>,
}

impl PluginEventLoop {
    /// 事件线程主体：启动失败时 `fail_startup` 已写好 `Failed` 结局并关掉存活标记。
    pub(crate) fn run(self) {
        let Some(lua) = self.start_lua() else {
            return;
        };
        let serial_rx = self.serial_rx_subscription();
        if !self.execute_script(&lua) {
            return;
        }

        if !has_active_work(&lua) {
            self.bus.publish(Event::system_log(
                LogLevel::Info,
                &self.config.source,
                "插件已完成（无回调）",
            ));
            self.alive.store(false, Ordering::Relaxed);
            return;
        }

        self.drive(&lua, &serial_rx);
    }

    /// 建 VM、装停止 hook、装 `ctx`、注入 task 辅助函数；任何一步失败都整机不启动。
    fn start_lua(&self) -> Option<Lua> {
        let lua = match sandbox_lua() {
            Ok(lua) => lua,
            Err(error) => {
                self.fail_startup(format!("创建/加固 Lua 沙箱失败：{error}"));
                return None;
            }
        };

        if let Err(error) = self.install_stop_hook(&lua) {
            self.fail_startup(format!("设置指令 hook 失败：{error}"));
            return None;
        }

        if let Err(error) = install_ctx(
            &lua,
            self.bus.clone(),
            self.transport.clone(),
            &self.config,
            &self.host_services,
        ) {
            self.fail_startup(format!("安装上下文失败：{error}"));
            return None;
        }

        // 注入 task 辅助函数（必须在用户脚本之前）
        if let Err(error) = install_task_helpers(&lua) {
            self.fail_startup(format!("安装任务辅助函数失败：{error}"));
            return None;
        }

        Some(lua)
    }

    /// 安装指令 hook：防止死循环卡死禁用/退出。
    fn install_stop_hook(&self, lua: &Lua) -> mlua::Result<()> {
        let hook_stop = Arc::clone(&self.stop);
        lua.set_hook(
            mlua::HookTriggers::new().every_nth_instruction(10_000),
            move |_lua, _debug| {
                if hook_stop.load(Ordering::Relaxed) {
                    return Err(mlua::Error::RuntimeError("插件已停止".into()));
                }
                Ok(mlua::VmState::Continue)
            },
        )
    }

    /// 执行插件源码；语法/运行期错误一律按启动失败处理。
    fn execute_script(&self, lua: &Lua) -> bool {
        if let Err(error) = lua
            .load(&self.source)
            .set_name(&self.config.script_name)
            .exec()
        {
            self.fail_startup(format!("脚本错误：{error}"));
            return false;
        }
        true
    }

    /// 有 serial 权限且宿主提供行缓冲区时，循环内自带一条无损 RX 订阅。
    fn serial_rx_subscription(&self) -> Option<Subscription> {
        let enabled =
            has_permission(&self.config, "serial") && self.host_services.line_buffers.is_some();
        enabled.then(|| {
            self.bus.subscribe_lossy_bounded(
                TopicFilter::exact(serial_topics::SERIAL_RX),
                LUA_PLUGIN_INTERNAL_SERIAL_RX_CAPACITY,
            )
        })
    }

    /// 主循环：停止 → 收摊；否则每帧"喂缓冲区 → 定时器/任务 → 等事件 → 分发"。
    fn drive(&self, lua: &Lua, serial_rx: &Option<Subscription>) {
        loop {
            if self.stop.load(Ordering::Relaxed) {
                call_disable(lua, &self.bus, &self.config);
                break;
            }

            self.pump_serial_rx(serial_rx);
            if !self.step(lua, serial_rx) {
                break;
            }
        }

        self.alive.store(false, Ordering::Relaxed);
    }

    /// 把订阅手里已有的 RX 事件全部喂进行缓冲区（不等事件）。
    fn pump_serial_rx(&self, serial_rx: &Option<Subscription>) {
        if let Some(subscription) = serial_rx {
            for event in subscription.drain_limited(LUA_PLUGIN_INTERNAL_SERIAL_RX_DRAIN_LIMIT) {
                self.buffer_serial_rx(&event);
            }
        }
    }

    /// 单帧推进；返回 `false` 表示应当退出循环。
    fn step(&self, lua: &Lua, serial_rx: &Option<Subscription>) -> bool {
        process_timers(lua, &self.bus, &self.config);
        process_tasks(lua, &self.bus, &self.config, &self.host_services);

        let wait_duration = min_wait(next_timer_wait(lua), next_task_wait(lua))
            .unwrap_or_else(|| Duration::from_millis(50))
            .min(Duration::from_millis(50));

        match self.wait_event(serial_rx, wait_duration) {
            Some(Ok(event)) => self.dispatch_event(lua, &event, serial_rx),
            None => {}
            Some(Err(())) => return false,
        }

        has_active_work(lua) || !self.event_receiver.is_empty()
    }

    /// 等到下一条宿主事件或 `wait_duration` 到期。
    ///
    /// 带内部 RX 订阅时用三路 select：两个通道加超时。RX 事件在这里直接进缓冲区，
    /// 不作为插件事件分发，与不带订阅时的 `drain_serial_rx_to_buffers` 对齐。
    fn wait_event(
        &self,
        serial_rx: &Option<Subscription>,
        wait_duration: Duration,
    ) -> Option<Result<Event, ()>> {
        let Some(subscription) = serial_rx else {
            return match self.event_receiver.recv_timeout(wait_duration) {
                Ok(event) => Some(Ok(event)),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => Some(Err(())),
            };
        };

        crossbeam_channel::select! {
            recv(self.event_receiver) -> message => match message {
                Ok(event) => Some(Ok(event)),
                Err(_) => Some(Err(())),
            },
            recv(subscription.receiver_arc()) -> message => {
                if let Ok(event) = message {
                    self.buffer_serial_rx(&event);
                    for event in subscription.drain_limited(LUA_PLUGIN_INTERNAL_SERIAL_RX_DRAIN_LIMIT) {
                        self.buffer_serial_rx(&event);
                    }
                }
                None
            },
            default(wait_duration) => None,
        }
    }

    /// 分发一条宿主事件：串口 RX 先进缓冲区，管理面事件不进插件，命令事件走命令表，
    /// 其余按 `ctx.bus.on` 注册的回调匹配。
    fn dispatch_event(&self, lua: &Lua, event: &Event, serial_rx: &Option<Subscription>) {
        if serial_rx.is_none() {
            self.buffer_serial_rx(event);
        }

        // 管理面事件不进插件事件循环
        if event.topic == topics::PLUGIN_COMMAND_REGISTERED
            || event.topic == topics::PLUGIN_COMMAND_UNREGISTERED
            || event.topic == topics::UI_CONTRIBUTION_SET_VALUE
        {
            return;
        }

        if handle_plugin_command_event(lua, &self.bus, &self.config, &self.host_services, event) {
            return;
        }

        // 回调注册属于 ctx.bus 的能力：没有 bus 权限时，连
        // `__plugin_callbacks` 这张内部表也不该把系统事件送进插件。
        if has_permission(&self.config, "bus")
            && let Some(callback) = get_callback(lua, &event.topic)
            && let Ok(event_table) = lua.create_table()
        {
            let _ = event_to_lua_table(lua, &event_table, event);

            if let Err(error) = callback.call::<Value>(event_table) {
                self.bus.publish(Event::system_log(
                    LogLevel::Warn,
                    &self.config.source,
                    format!("on_event 回调错误：{error}"),
                ));
            }
        }
    }

    /// 串口 RX 事件进本插件的行缓冲区；其它 topic 与没有缓冲区的宿主直接忽略。
    fn buffer_serial_rx(&self, event: &Event) {
        drain_serial_rx_to_buffers(event, &self.host_services, &self.bus);
    }

    /// 插件启动阶段失败：记 `Failed` 结局、把原因发到总线、宣告线程不再存活。
    ///
    /// 三件事必须一起做完 —— 漏写 outcome 宿主会一直等到超时，漏置 `alive` 则事件会继续
    /// 塞进一条已经死掉的循环。原因文本由调用方给出，日志级别统一为 Error。
    fn fail_startup(&self, reason: String) {
        *self.outcome.lock() = Some(LuaRunState::Failed);
        self.bus.publish(Event::system_log(
            LogLevel::Error,
            &self.config.source,
            reason,
        ));
        self.alive.store(false, Ordering::Relaxed);
    }
}

/// 插件是否还有"活着的东西"：回调、命令、定时器、未结束的任务，任一存在即为真。
///
/// 启动后的"没有回调就直接结束"与事件循环的退出条件必须是同一套判据，否则常驻插件会
/// 在某一侧被提前收回。四个全局表读不到时一律按"没有活动"处理（宁可退出，也不会卡住
/// 宿主）；任务按 `finished` 标记计数，缺标记视为已结束。
fn has_active_work(lua: &Lua) -> bool {
    let table_active = |name: &str| -> bool {
        lua.globals()
            .get::<Table>(name)
            .is_ok_and(|table| !table.is_empty())
    };

    let has_tasks = lua.globals().get::<Table>(PLUGIN_TASKS).is_ok_and(|tasks| {
        tasks
            .pairs::<String, Table>()
            .filter_map(|pair| pair.ok())
            .any(|(_, state)| !state.get::<bool>(TASK_FINISHED).unwrap_or(true))
    });

    table_active(PLUGIN_CALLBACKS)
        || table_active(PLUGIN_COMMANDS)
        || table_active(PLUGIN_TIMERS)
        || has_tasks
}

/// 按 topic 找回调：先精确匹配，再遍历注册的模式（显式 `*` 后缀才按前缀匹配）。
fn get_callback(lua: &Lua, topic: &str) -> Option<Function> {
    let callbacks: Table = lua.globals().get(PLUGIN_CALLBACKS).ok()?;

    if let Ok(callback) = callbacks.get::<Function>(topic) {
        return Some(callback);
    }

    // 遍历注册的模式：显式 `*` 后缀才按前缀匹配，否则必须精确
    for (pattern, function) in callbacks.pairs::<String, Function>().flatten() {
        if topic_matches(&pattern, topic) {
            return Some(function);
        }
    }

    None
}

/// 把 `serial.rx` 事件写进本插件的行缓冲区；溢出时发一条带丢弃统计的警告。
fn drain_serial_rx_to_buffers(event: &Event, host_services: &LuaHostServices, bus: &DataBus) {
    if event.topic != serial_topics::SERIAL_RX {
        return;
    }
    let Some(line_buffers) = &host_services.line_buffers else {
        return;
    };
    let port = event
        .metadata
        .as_object()
        .and_then(|m| m.get("port"))
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let key = line_buffer_key(&host_services.plugin_id, port);
    let data = match &event.payload {
        Payload::Bytes(b) => b.clone(),
        Payload::Text(t) => t.as_bytes().to_vec(),
        _ => return,
    };
    let stats = line_buffers.lock().entry(key).or_default().feed(&data);
    if stats.lines_dropped > 0 || stats.bytes_dropped > 0 {
        bus.publish(Event::system_log(
            LogLevel::Warn,
            &host_services.plugin_id,
            format!(
                "{port} 串口缓冲区溢出：丢弃 {} 行、{} 字节",
                stats.lines_dropped, stats.bytes_dropped
            ),
        ));
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::{LuaRunConfig, run_plugin};
    use serde_json::json;
    use tool_databus::DataBus;
    use tool_transport::TransportManager;

    /// 测试用宿主服务：只填 `plugin_id`，其余宿主能力一律不接入。
    fn test_host_services(plugin_id: &str) -> LuaHostServices {
        LuaHostServices {
            plugin_root: None,
            plugin_id: plugin_id.to_owned(),
            dialog_sender: None,
            file_broker: None,
            stop_flag: None,
            line_buffers: None,
            config_store: None,
            declared_panel_ids: Default::default(),
        }
    }

    /// 四处插件可达 VM 里的最后一处 —— 本文件的 `PluginEventLoop`（`run_plugin` 起的常驻
    /// 线程，真实插件全都走这条）此前只靠"它和别人共用 `sandbox_lua`"这条传递论证活着，
    /// 自己没有任何行为背垫：字符串守卫一旦被同义拼法绕过（`Lua::default()` 就是第一种），
    /// 红起来的只会是别的站点的测试。这里让它自己红。
    ///
    /// 判据是线程自己写的结局（`outcome`），不是时序：顶层断言失败会走 fail-closed 分支，结局
    /// 变成 `Failed`；沙箱正常则脚本跑完、以 `Finished` 收尾。失败时再去 `log.system` 取
    /// `脚本错误：…`，把 Lua 的断言原文带进 panic 信息（线程先写结局、后发日志，所以取日志
    /// 需要一点宽限；它只影响报错文案，不影响判定）。
    #[test]
    fn plugin_event_loop_runs_lua_in_the_hardened_sandbox() {
        let bus = DataBus::new();
        let system_logs = bus.subscribe(TopicFilter::exact(topics::LOG_SYSTEM));
        let transport = TransportManager::new(bus.clone());
        let host_services = test_host_services("sandbox-probe");

        let runtime = run_plugin(
            r#"
assert(dofile == nil, "event loop: dofile must be nil, got " .. type(dofile))
assert(loadfile == nil, "event loop: loadfile must be nil, got " .. type(loadfile))
assert(load == nil, "event loop: load must be nil, got " .. type(load))
assert(package.searchpath == nil,
    "event loop: package.searchpath must be nil, got " .. type(package.searchpath))
-- base 不能整个没掉：pcall/assert 还在，说明是逐抹而非断粮
assert(type(pcall) == "function", "event loop: pcall must survive")
"#
            .to_owned(),
            LuaRunConfig {
                script_name: "harden_probe.lua".to_owned(),
                timeout_ms: 5_000,
                source: "plugin:sandbox-probe".to_owned(),
                context: json!({"id": "sandbox-probe"}),
                permissions: vec![],
            },
            bus.clone(),
            transport,
            host_services,
        )
        .expect("插件运行时应能启动");

        let mut script_errors: Vec<String> = Vec::new();
        let collect_errors = |errors: &mut Vec<String>| {
            for event in system_logs.drain() {
                let text = event.payload.text_lossy();
                if text.contains("脚本错误") {
                    errors.push(text);
                }
            }
        };
        let deadline = Instant::now() + Duration::from_secs(5);
        let outcome = loop {
            collect_errors(&mut script_errors);
            if let Some(outcome) = runtime.outcome() {
                break outcome;
            }
            assert!(
                Instant::now() < deadline,
                "插件事件循环未在 5 秒内给出结局；已收到的系统日志：{script_errors:?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        };
        if outcome == LuaRunState::Failed {
            let grace = Instant::now() + Duration::from_millis(500);
            while script_errors.is_empty() && Instant::now() < grace {
                collect_errors(&mut script_errors);
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        assert_eq!(
            outcome,
            LuaRunState::Finished,
            "插件事件循环沙箱断言失败，脚本错误日志：{script_errors:?}"
        );
    }
}
