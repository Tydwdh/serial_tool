//! 插件运行时生命周期：启动线程、停止/存活标记、结局状态与收尾。
//!
//! 本文件只做"外壳"：创建事件队列与线程、把 `PluginEventLoop` 交给线程、在启动同步失败
//! 时兜底写 `Finished`。循环内部的沙箱、`ctx`、事件分发分别由 `event_loop`/`sandbox`/
//! `ctx` 负责。
//!
//! 另提供阻塞式执行入口：`run_script_for_test`（公开，测试/契约用）与
//! `run_script_blocking`（带超时/停止标记的一次性脚本）。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{Sender, bounded};
use parking_lot::Mutex as ParkingMutex;
use tool_core::{Event, LogLevel};
use tool_databus::DataBus;
use tool_transport::TransportManager;

use crate::ctx::install_ctx;
use crate::event_loop::PluginEventLoop;
use crate::host_services::LuaHostServices;
use crate::sandbox::{install_budget_hook, sandbox_lua};
use crate::{LuaHostResult, LuaRunConfig, LuaRunState};

const LUA_PLUGIN_EVENT_QUEUE_CAPACITY: usize = 4096;

/// 运行中的插件：事件入口、停止/存活标记、结局槽与线程句柄。
pub struct LuaPluginRuntime {
    event_sender: Sender<Event>,
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    outcome: Arc<ParkingMutex<Option<LuaRunState>>>,
    join: Option<JoinHandle<()>>,
}

impl LuaPluginRuntime {
    pub fn on_event(&self, event: &Event) -> bool {
        if !self.alive.load(Ordering::Relaxed) {
            return false;
        }

        self.event_sender.try_send(event.clone()).is_ok()
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    pub fn outcome(&self) -> Option<LuaRunState> {
        *self.outcome.lock()
    }
}

/// 超时 join Lua 线程：防止线程卡住时阻塞 UI 线程的 Drop。
///
/// Lua 线程装有指令 hook，正常情况下几 ms 内就会响应 stop 标记；超时说明它卡在宿主之外
/// （例如阻塞在回调里），此时分离线程、让它自行结束，比无限等待安全。
fn join_with_timeout(join: JoinHandle<()>) {
    const DROP_JOIN_TIMEOUT: Duration = Duration::from_millis(500);

    let deadline = Instant::now() + DROP_JOIN_TIMEOUT;
    while Instant::now() < deadline {
        if join.is_finished() {
            let _ = join.join();
            return;
        }
        std::thread::yield_now();
    }
    // 超时：分离线程，不再等待
}

impl Drop for LuaPluginRuntime {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);

        if let Some(join) = self.join.take() {
            join_with_timeout(join);
        }
    }
}

/// 启动插件事件线程；返回的运行时可 `on_event`/`stop`，`Drop` 时收尾。
pub fn run_plugin(
    source: String,
    config: LuaRunConfig,
    bus: DataBus,
    transport: TransportManager,
    host_services: LuaHostServices,
) -> LuaHostResult<LuaPluginRuntime> {
    let (event_sender, event_receiver) = bounded(LUA_PLUGIN_EVENT_QUEUE_CAPACITY);

    let stop = Arc::new(AtomicBool::new(false));
    let alive = Arc::new(AtomicBool::new(true));

    let thread_stop = Arc::clone(&stop);
    let thread_alive = Arc::clone(&alive);

    let mut host_services = host_services;
    host_services.stop_flag = Some(Arc::clone(&thread_stop));

    bus.publish(Event::system_log(
        LogLevel::Info,
        &config.source,
        format!("正在启动插件 {}", config.script_name),
    ));

    let thread_outcome = Arc::new(ParkingMutex::new(None));
    // 两份克隆各有用途：loop_outcome 会被 move 进事件循环，fallback_outcome 留给兜底判定
    let fallback_outcome = Arc::clone(&thread_outcome);
    let loop_outcome = Arc::clone(&thread_outcome);

    let join = thread::spawn(move || {
        PluginEventLoop {
            source,
            config,
            bus,
            transport,
            event_receiver,
            stop: thread_stop,
            alive: thread_alive,
            host_services,
            outcome: loop_outcome,
        }
        .run();
        // 循环在错误路径已设置 Failed；这里做兜底
        let mut guard = fallback_outcome.lock();
        if guard.is_none() {
            *guard = Some(LuaRunState::Finished);
        }
    });

    Ok(LuaPluginRuntime {
        event_sender,
        stop,
        alive,
        outcome: thread_outcome,
        join: Some(join),
    })
}

/// 在一次性总线上阻塞执行一段脚本（无回调、无事件循环），用于沙箱/契约测试。
pub fn run_script_for_test(
    source: &str,
    bus: DataBus,
    transport: TransportManager,
) -> LuaHostResult<()> {
    run_script_blocking(
        source.to_owned(),
        LuaRunConfig::default(),
        bus,
        transport,
        Arc::new(AtomicBool::new(false)),
    )
}

/// 建沙箱、装 `ctx`、装执行预算 hook，然后同步跑完脚本。
fn run_script_blocking(
    source: String,
    config: LuaRunConfig,
    bus: DataBus,
    transport: TransportManager,
    stop: Arc<AtomicBool>,
) -> LuaHostResult<()> {
    let lua = sandbox_lua()?;

    let test_services = LuaHostServices {
        plugin_root: None,
        plugin_id: "test".to_owned(),
        dialog_sender: None,
        file_broker: None,
        stop_flag: None,
        line_buffers: None,
        config_store: None,
        declared_panel_ids: Default::default(),
    };
    install_ctx(&lua, bus, transport, &config, &test_services)?;
    install_budget_hook(&lua, config.timeout_ms, stop)?;

    lua.load(&source).set_name(&config.script_name).exec()?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::default_lua_permissions;
    use serde_json::json;

    /// 在一次性宿主上阻塞跑一段带 task 权限的脚本：这两个用例的断言全写在 Lua 里，
    /// 跑失败（含 Lua 断言失败）就 panic。
    fn run_task_script(script_name: &str, source: &str) {
        let mut permissions = default_lua_permissions();
        permissions.push("task".to_owned());

        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        run_script_blocking(
            source.to_owned(),
            LuaRunConfig {
                script_name: script_name.to_owned(),
                timeout_ms: 5_000,
                source: "test".to_owned(),
                context: json!({}),
                permissions,
            },
            bus,
            transport,
            Arc::new(AtomicBool::new(false)),
        )
        .unwrap();
    }

    #[test]
    fn task_start_sets_current_task_id_on_first_resume() {
        run_task_script(
            "task-first-resume.lua",
            r#"
local task = ctx.task.start({ id = "instant" }, function()
    assert(__current_task_id == "instant", tostring(__current_task_id))
end)
assert(task.finished == true)
"#,
        );
    }

    #[test]
    fn task_sleep_yields_from_lua_wrapper_inside_pcall() {
        run_task_script(
            "task-sleep-yield.lua",
            r#"
local task = ctx.task.start({ id = "sleepy" }, function(task)
    pcall(function()
        task:sleep_ms(10)
    end)
end)
assert(task.finished == false)
"#,
        );
    }

    #[test]
    fn lua_timeout_stops_busy_loop() {
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());

        let result = run_script_blocking(
            "while true do end".to_owned(),
            LuaRunConfig {
                script_name: "loop.lua".to_owned(),
                timeout_ms: 20,
                source: "lua".to_owned(),
                context: json!({}),
                permissions: default_lua_permissions(),
            },
            bus,
            transport,
            Arc::new(AtomicBool::new(false)),
        );

        assert!(result.is_err());
    }
}
