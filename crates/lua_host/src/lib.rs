//! tool-lua-host：Lua 运行时与 `ctx.*` 宿主 API 的 crate 公共面。
//!
//! 本文件只保留 crate 的导出与值类型：错误/配置/运行结局，以及 `LuaPluginRuntime`、
//! `run_plugin`、`run_script_for_test`、`ConfigStore`、宿主服务类型。实现按职责分在
//! `runtime`（生命周期）、`event_loop`（事件循环）、`sandbox`（VM 加固）、`scheduler`
//! （定时器/任务唤醒）、`ctx`（`ctx` 安装）、`command`（插件命令分发）与 `api/*`。
//! 公共路径经 `pub use` 保持与拆分前一致。

mod command;
mod ctx;
mod event_loop;
mod runtime;
mod sandbox;
mod scheduler;

pub mod api;
pub mod codec;
pub mod config;
pub mod convert;
pub mod globals;
pub mod host_services;

pub use config::ConfigStore;
pub use runtime::{LuaPluginRuntime, run_plugin, run_script_for_test};

use serde::{Deserialize, Serialize};
use serde_json::json;
use thiserror::Error;

pub use host_services::{
    DialogRequest, FileAccessBroker, FileFilter, LineBuffer, LineBufferMap, LuaHostServices,
};

const LUA_DEFAULT_PERMISSIONS: &[&str] =
    &["bus", "log", "serial", "ui", "storage", "timer", "testing"];

#[derive(Debug, Error)]
pub enum LuaHostError {
    #[error("lua error: {0}")]
    Lua(#[from] mlua::Error),
}

pub type LuaHostResult<T> = Result<T, LuaHostError>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LuaRunConfig {
    pub script_name: String,
    pub timeout_ms: u64,
    pub source: String,
    pub context: serde_json::Value,

    #[serde(default = "default_lua_permissions")]
    pub permissions: Vec<String>,
}

impl Default for LuaRunConfig {
    fn default() -> Self {
        Self {
            script_name: "scratch.lua".to_owned(),
            timeout_ms: 5_000,
            source: "lua".to_owned(),
            context: json!({}),
            permissions: default_lua_permissions(),
        }
    }
}

fn default_lua_permissions() -> Vec<String> {
    LUA_DEFAULT_PERMISSIONS
        .iter()
        .map(|permission| permission.to_string())
        .collect()
}

/// 权限表是唯一真相源（`plugin_api::ctx`）；这里只做一次查询。
pub(crate) fn has_permission(config: &LuaRunConfig, permission: &str) -> bool {
    tool_plugin_api::PluginPermissions::from_permission_names(&config.permissions)
        .allows_ctx(permission)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum LuaRunState {
    Idle,
    Running,
    Finished,
    Failed,
    Stopped,
}

const TEST_BOOTSTRAP: &str = include_str!("test_bootstrap.lua");

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    use mlua::Lua;
    use parking_lot::Mutex as ParkingMutex;
    use serde_json::json;
    use tool_core::{Event, Payload, topics};
    use tool_databus::{DataBus, Subscription, TopicFilter};
    use tool_transport::{TransportManager, serial_rx_event};

    /// 测试用宿主服务：只填 `plugin_id`，对话框/文件/配置/行缓冲区等宿主能力一律不接入。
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

    /// 同上，另接入一个空的行缓冲区映射：`ctx.serial` 的按行读取与 expect 要靠它。
    fn test_host_services_with_line_buffers(plugin_id: &str) -> LuaHostServices {
        LuaHostServices {
            line_buffers: Some(Arc::new(ParkingMutex::new(HashMap::new()))),
            ..test_host_services(plugin_id)
        }
    }

    /// 每 50ms 轮询一次日志订阅、最多等 2 秒，返回第一条命中任一 `needles` 的日志文本。
    ///
    /// 判定与用例原来的手写循环一致：不匹配的日志同样被消费掉（所以下一次轮询接着往
    /// 后读），超时返回 `None`，由各用例自己 `assert` 并给出失败消息。
    fn wait_for_log(logs: &Subscription, needles: &[&str]) -> Option<String> {
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut matched = None;
        while Instant::now() < deadline {
            if let Ok(event) = logs.recv_timeout(Duration::from_millis(50)) {
                let text = event.payload.text_lossy();
                if needles.iter().any(|needle| text.contains(needle)) {
                    matched = Some(text);
                    break;
                }
            }
        }
        matched
    }

    /// 在一对一次性的总线/传输上跑完脚本并交回结果：沙箱用例的断言全在脚本里，
    /// 宿主侧只判断这段脚本有没有跑失败。
    fn run_in_scratch_vm(source: &str) -> LuaHostResult<()> {
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        run_script_for_test(source, bus, transport)
    }

    #[test]
    fn bundled_gcode_sender_lua_tests() {
        let script_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../plugins/gcode-sender/tests/main_test.lua")
            .canonicalize()
            .expect("resolve gcode-sender Lua test path");
        let source = std::fs::read_to_string(&script_path).expect("read gcode-sender Lua tests");

        let lua = Lua::new();
        let arg = lua.create_table().expect("create Lua arg table");
        arg.set(0, script_path.to_string_lossy().as_ref())
            .expect("set Lua script path");
        lua.globals()
            .set("arg", arg)
            .expect("install Lua arg table");

        lua.load(&source)
            .set_name(script_path.to_string_lossy().as_ref())
            .exec()
            .expect("gcode-sender Lua tests failed");
    }

    #[test]
    fn lua_log_reaches_databus() {
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        let logs = bus.subscribe(TopicFilter::prefix("log."));

        run_script_for_test("ctx.log.info('hello from lua')", bus, transport).unwrap();

        let events = logs.drain();

        assert!(
            events.iter().any(|event| event.source == "lua"
                && event.payload.text_lossy().contains("hello from lua"))
        );
    }

    #[test]
    fn lua_bus_publish_accepts_tables() {
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        let rx = bus.subscribe(TopicFilter::exact(topics::PROTOCOL_PID_SAMPLE));

        run_script_for_test(
            "ctx.bus.publish('protocol.pid.sample', { t = 1, target = 2.5, actual = 2.0 })",
            bus,
            transport,
        )
        .unwrap();

        let event = rx.drain().pop().unwrap();

        assert_eq!(event.topic, topics::PROTOCOL_PID_SAMPLE);

        assert_eq!(
            event.payload.text_lossy(),
            r#"{"actual":2.0,"t":1,"target":2.5}"#
        );
    }

    #[test]
    fn plugin_command_event_invokes_registered_handler() {
        let bus = DataBus::new();
        let logs = bus.subscribe(TopicFilter::prefix("log."));
        let transport = TransportManager::new(bus.clone());
        let host_services = test_host_services("cmd.plugin");

        let runtime = run_plugin(
            r#"
ctx.commands.register("cmd.plugin.run", function(payload)
    local context = payload.context or {}
    ctx.log.info("command:" .. tostring(context.value))
end)
"#
            .to_owned(),
            LuaRunConfig {
                script_name: "commands.lua".to_owned(),
                timeout_ms: 5_000,
                source: "plugin:cmd.plugin".to_owned(),
                context: json!({"id": "cmd.plugin"}),
                permissions: vec!["log".to_owned()],
            },
            bus.clone(),
            transport,
            host_services,
        )
        .unwrap();

        let event = Event::new(
            topics::PLUGIN_COMMAND_EXECUTE,
            "test",
            tool_core::Direction::Internal,
            Payload::Json(json!({
                "plugin_id": "cmd.plugin",
                "command": "cmd.plugin.run",
                "context": { "value": "ok" }
            })),
        );
        assert!(runtime.on_event(&event));

        let saw_command = wait_for_log(&logs, &["command:ok"]);
        assert!(
            saw_command.is_some(),
            "registered command handler was not invoked"
        );
    }

    #[test]
    fn serial_blocking_wrappers_are_exported() {
        run_in_scratch_vm(
            r#"
assert(type(ctx.serial.read_line) == "function", type(ctx.serial.read_line))
assert(type(ctx.serial.write_line_and_expect) == "function", type(ctx.serial.write_line_and_expect))
"#,
        )
        .unwrap();
    }

    #[test]
    fn serial_read_line_uses_internal_rx_subscription() {
        let bus = DataBus::new();
        let logs = bus.subscribe(TopicFilter::prefix("log."));
        let transport = TransportManager::new(bus.clone());
        let host_services = test_host_services_with_line_buffers("test-plugin");

        let _runtime = run_plugin(
            r#"
ctx.task.start({ id = "reader" }, function()
    local result = ctx.serial.read_line("COM1", { timeout_ms = 1000 })
    if result.err then
        error(result.err)
    end
    ctx.log.info("read:" .. tostring(result.line))
end)
ctx.log.info("reader-ready")
"#
            .to_owned(),
            LuaRunConfig {
                script_name: "internal-serial-rx.lua".to_owned(),
                timeout_ms: 5_000,
                source: "plugin:test-plugin".to_owned(),
                context: json!({}),
                permissions: vec!["serial".to_owned(), "task".to_owned(), "log".to_owned()],
            },
            bus.clone(),
            transport,
            host_services,
        )
        .unwrap();

        let saw_ready = wait_for_log(&logs, &["reader-ready"]);
        assert!(saw_ready.is_some(), "plugin did not start read task");

        bus.publish(serial_rx_event("serial:COM1", b"ok\n".to_vec()));

        let saw_read = wait_for_log(&logs, &["read:ok"]);
        assert!(
            saw_read.is_some(),
            "ctx.serial.read_line did not receive internal RX"
        );
    }

    #[test]
    fn serial_continue_response_can_reset_inactivity_timeout() {
        let bus = DataBus::new();
        let logs = bus.subscribe(TopicFilter::prefix("log."));
        let transport = TransportManager::new(bus.clone());
        let virtual_port = transport
            .open_virtual_serial("COM1")
            .expect("open virtual serial");
        let host_services = test_host_services_with_line_buffers("busy-plugin");

        let _runtime = run_plugin(
            r#"
ctx.task.start({ id = "sender" }, function()
    local response = ctx.serial.write_line_and_expect("COM1", "M105", {
        timeout_ms = 400,
        continue_resets_timeout = true,
        patterns = {
            { name = "busy", pattern = "busy", action = "continue" },
            { name = "ok", pattern = "^ok", action = "return" },
        },
    })
    if response.err then
        ctx.log.error("expect:" .. response.err)
    else
        ctx.log.info("expect:" .. response.result.name)
    end
end)
ctx.log.info("sender-ready")
"#
            .to_owned(),
            LuaRunConfig {
                script_name: "continue-timeout.lua".to_owned(),
                timeout_ms: 5_000,
                source: "plugin:busy-plugin".to_owned(),
                context: json!({}),
                permissions: vec!["serial".to_owned(), "task".to_owned(), "log".to_owned()],
            },
            bus,
            transport,
            host_services,
        )
        .unwrap();

        let saw_ready = wait_for_log(&logs, &["sender-ready"]);
        assert!(saw_ready.is_some(), "plugin did not start expect task");

        thread::sleep(Duration::from_millis(250));
        virtual_port.inject_rx(b"echo:busy: processing\n".to_vec());
        thread::sleep(Duration::from_millis(250));
        virtual_port.inject_rx(b"ok\n".to_vec());

        let result = wait_for_log(&logs, &["expect:"]);
        assert_eq!(result.as_deref(), Some("expect:ok"));
    }

    #[test]
    fn serial_expect_yields_in_task_and_receives_response() {
        // 验证 expect/expect_from 在 ctx.task 协程内走 yield 路径（不阻塞插件循环），
        // 且能收到后续 RX 响应。
        let bus = DataBus::new();
        let logs = bus.subscribe(TopicFilter::prefix("log."));
        let transport = TransportManager::new(bus.clone());
        let virtual_port = transport
            .open_virtual_serial("COM2")
            .expect("open virtual serial");
        let host_services = test_host_services_with_line_buffers("expect-plugin");

        let _runtime = run_plugin(
            r#"
ctx.task.start({ id = "waiter" }, function()
    local line = ctx.serial.expect_from("COM2", "READY", 1000)
    if line then
        ctx.log.info("got:" .. tostring(line))
    else
        ctx.log.error("timeout")
    end
end)
ctx.log.info("waiter-ready")
"#
            .to_owned(),
            LuaRunConfig {
                script_name: "expect-yield.lua".to_owned(),
                timeout_ms: 5_000,
                source: "plugin:expect-plugin".to_owned(),
                context: json!({}),
                permissions: vec!["serial".to_owned(), "task".to_owned(), "log".to_owned()],
            },
            bus.clone(),
            transport,
            host_services,
        )
        .unwrap();

        let saw_ready = wait_for_log(&logs, &["waiter-ready"]);
        assert!(saw_ready.is_some(), "plugin did not start expect task");

        // 发送匹配的 RX；task 协程应在 yield 后收到并记录。
        virtual_port.inject_rx(b"~ READY ~\n".to_vec());

        let result = wait_for_log(&logs, &["got:", "timeout"]);
        assert!(
            result.as_deref() == Some("got:~ READY ~"),
            "expect should yield and receive the response, got {result:?}"
        );
    }

    #[test]
    fn lua_bus_wait_receives_later_event() {
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        let publisher = bus.clone();

        thread::spawn(move || {
            thread::sleep(Duration::from_millis(25));

            publisher.publish(Event::new(
                "test.ready",
                "test",
                tool_core::Direction::Internal,
                Payload::Text("ready".to_owned()),
            ));
        });

        run_script_for_test(
            "local event = ctx.bus.wait('test.ready', 500)\nassert(event.payload == 'ready')",
            bus,
            transport,
        )
        .unwrap();
    }

    #[test]
    fn lua_serial_expect_matches_rx_text() {
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        let publisher = bus.clone();

        thread::spawn(move || {
            thread::sleep(Duration::from_millis(25));
            publisher.publish(serial_rx_event("test", b"READY\r\n".to_vec()));
        });

        run_script_for_test(
            "local line = ctx.serial.expect('READY', 500)\nassert(line == 'READY\\r\\n')",
            bus,
            transport,
        )
        .unwrap();
    }

    // ── expect / expect_from 的三种模式形态 ────────────────────────────────
    //
    // `write_line_and_expect` 的 patterns 早就能用 `re:` 与 `^`（见
    // `docs/plugins/lua-api.md`「响应模式匹配规则」），但 `expect`/`expect_from`
    // 的匹配点当时是裸 `contains`，同一个 `"re:^ok"` 在这里被当成字面量子串。
    // 下面每个用例只钉一种形态 × 一条路径：阻塞路径与 task yield 路径是**不同的
    // 匹配点**，少任一处都不会被另一处发现。

    #[test]
    fn blocking_expect_honours_regex_prefix() {
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        let publisher = bus.clone();

        thread::spawn(move || {
            thread::sleep(Duration::from_millis(25));
            publisher.publish(serial_rx_event("test", b"READY\r\n".to_vec()));
        });

        run_script_for_test(
            "local line = ctx.serial.expect('re:^READY', 500)\n\
             assert(line == 'READY\\r\\n', 'expect(re:) 应命中，实得 ' .. tostring(line))",
            bus,
            transport,
        )
        .unwrap();
    }

    #[test]
    fn blocking_expect_from_honours_caret_anchor_over_paren_prefix() {
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        let publisher = bus.clone();

        thread::spawn(move || {
            thread::sleep(Duration::from_millis(25));
            publisher.publish(serial_rx_event("test", b"(0.00000)ok\r\n".to_vec()));
        });

        run_script_for_test(
            "local line = ctx.serial.expect_from('test', '^ok', 500)\n\
             assert(line == '(0.00000)ok\\r\\n', 'expect_from(^) 应跳过行首 (…) 后锚定，实得 ' .. tostring(line))",
            bus,
            transport,
        )
        .unwrap();
    }

    #[test]
    fn blocking_expect_caret_anchor_stays_anchored() {
        // 反面：锚定必须真的是锚定。`^ok` 不该命中 "rookie"，否则说明改动只是
        // 把模式串里的 `^` 去掉、退化成宽松子串。
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        let publisher = bus.clone();

        thread::spawn(move || {
            thread::sleep(Duration::from_millis(25));
            publisher.publish(serial_rx_event("test", b"rookie\r\n".to_vec()));
        });

        run_script_for_test(
            "local line = ctx.serial.expect('^ok', 500)\n\
             assert(line == nil, '^ok 不该命中 rookie，实得 ' .. tostring(line))",
            bus,
            transport,
        )
        .unwrap();
    }

    #[test]
    fn blocking_request_honours_regex_prefix() {
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        // 端口必须先开着，`request` 的发送那一支才不会报错；句柄要活着持有。
        let _virtual_port = transport
            .open_virtual_serial("COM9")
            .expect("open virtual serial");
        let publisher = bus.clone();

        thread::spawn(move || {
            thread::sleep(Duration::from_millis(25));
            publisher.publish(serial_rx_event("COM9", b"READY\r\n".to_vec()));
        });

        run_script_for_test(
            "local line = ctx.serial.request({ port = 'COM9', tx = 'M105', expect = 're:^READY', timeout_ms = 500 })\n\
             assert(line == 'READY\\r\\n', 'request(re:) 应命中，实得 ' .. tostring(line))",
            bus,
            transport,
        )
        .unwrap();
    }

    #[test]
    fn blocking_request_caret_anchor_stays_anchored() {
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        let _virtual_port = transport
            .open_virtual_serial("COM9")
            .expect("open virtual serial");
        let publisher = bus.clone();

        thread::spawn(move || {
            thread::sleep(Duration::from_millis(25));
            publisher.publish(serial_rx_event("COM9", b"not ready at all\r\n".to_vec()));
        });

        run_script_for_test(
            "local line = ctx.serial.request({ port = 'COM9', tx = 'M105', expect = '^ready', timeout_ms = 500 })\n\
             assert(line == nil, '^ready 不该命中行中出现的 ready，实得 ' .. tostring(line))",
            bus,
            transport,
        )
        .unwrap();
    }
    #[test]
    fn task_yield_expect_from_honours_regex_prefix() {
        // 与 `serial_expect_yields_in_task_and_receives_response` 同一条路径，
        // 只是模式换成 `re:`：这条走 process_tasks 的 YIELD_EXPECT 分支。
        let bus = DataBus::new();
        let logs = bus.subscribe(TopicFilter::prefix("log."));
        let transport = TransportManager::new(bus.clone());
        let virtual_port = transport
            .open_virtual_serial("COM2")
            .expect("open virtual serial");
        let host_services = test_host_services_with_line_buffers("expect-regex-plugin");

        let _runtime = run_plugin(
            r#"
ctx.task.start({ id = "waiter" }, function()
    local line = ctx.serial.expect_from("COM2", "re:~ READY", 1000)
    if line then
        ctx.log.info("got:" .. tostring(line))
    else
        ctx.log.error("timeout")
    end
end)
ctx.log.info("waiter-ready")
"#
            .to_owned(),
            LuaRunConfig {
                script_name: "expect-yield-regex.lua".to_owned(),
                timeout_ms: 5_000,
                source: "plugin:expect-regex-plugin".to_owned(),
                context: json!({}),
                permissions: vec!["serial".to_owned(), "task".to_owned(), "log".to_owned()],
            },
            bus.clone(),
            transport,
            host_services,
        )
        .unwrap();

        // 必须先确认协程已挂起，否则 inject_rx 早于 yield，YIELD_EXPECT 分支跑不到。
        let saw_ready = wait_for_log(&logs, &["waiter-ready"]);
        assert!(saw_ready.is_some(), "plugin did not start expect task");

        virtual_port.inject_rx(b"~ READY ~\n".to_vec());

        let result = wait_for_log(&logs, &["got:", "timeout"]);
        assert!(
            result.as_deref() == Some("got:~ READY ~"),
            "yield 路径的 expect_from 应按 re: 命中，实得 {result:?}"
        );
    }

    #[test]
    fn lua_ui_create_chart_publishes_panel_event() {
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        let rx = bus.subscribe(TopicFilter::exact(topics::UI_PANEL_CREATE));

        run_script_for_test(
            "ctx.ui.create_chart({ id = 'pid-chart', title = 'PID Chart', topic_prefix = 'protocol.pid.' })",
            bus,
            transport,
        )
        .unwrap();

        let event = rx.drain().pop().unwrap();

        assert_eq!(event.topic, topics::UI_PANEL_CREATE);
        assert!(event.payload.text_lossy().contains("pid-chart"));
    }

    #[test]
    fn lua_ui_create_attitude_publishes_panel_event() {
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        let rx = bus.subscribe(TopicFilter::exact(topics::UI_PANEL_CREATE));

        run_script_for_test(
            "ctx.ui.create_attitude({ id = 'imu-attitude', title = 'IMU Attitude' })",
            bus,
            transport,
        )
        .unwrap();

        let event = rx.drain().pop().unwrap();

        assert_eq!(event.topic, topics::UI_PANEL_CREATE);
        assert!(event.payload.text_lossy().contains("imu-attitude"));
    }

    #[test]
    fn lua_test_case_publishes_passed_report() {
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        let rx = bus.subscribe(TopicFilter::exact(topics::TEST_RESULT));

        run_script_for_test(
            "test.case('math works', function()\n  test.assert(1 + 1 == 2, 'math broke')\nend)",
            bus,
            transport,
        )
        .unwrap();

        let event = rx.drain().pop().unwrap();

        let report: serde_json::Value = match event.payload {
            Payload::Json(value) => value,
            _ => panic!(),
        };

        assert_eq!(report["cases"][0]["name"], "math works");
        assert_eq!(report["cases"][0]["status"], "passed");
    }

    #[test]
    fn lua_test_case_publishes_failed_report() {
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        let rx = bus.subscribe(TopicFilter::exact(topics::TEST_RESULT));

        run_script_for_test(
            "test.case('fails clearly', function()\n  test.assert(false, 'expected failure')\nend)",
            bus,
            transport,
        )
        .unwrap();

        let event = rx.drain().pop().unwrap();

        let report: serde_json::Value = match event.payload {
            Payload::Json(value) => value,
            _ => panic!(),
        };

        assert_eq!(report["cases"][0]["status"], "failed");

        assert!(
            report["cases"][0]["error"]
                .as_str()
                .unwrap()
                .contains("expected failure")
        );
    }

    #[test]
    fn lua_test_case_associates_raw_packets() {
        let bus = DataBus::new();
        let transport = TransportManager::new(bus.clone());
        let rx = bus.subscribe(TopicFilter::exact(topics::TEST_RESULT));

        let publisher = bus.clone();

        thread::spawn(move || {
            thread::sleep(Duration::from_millis(25));
            publisher.publish(serial_rx_event("test", b"OK\r\n".to_vec()));
        });

        run_script_for_test(
            "test.case('waits for serial', function()\n  local line = ctx.serial.expect('OK', 500)\n  test.assert(line ~= nil, 'missing serial response')\nend)",
            bus,
            transport,
        )
        .unwrap();

        let event = rx.drain().pop().unwrap();

        let report: serde_json::Value = match event.payload {
            Payload::Json(value) => value,
            _ => panic!(),
        };

        assert_eq!(report["cases"][0]["status"], "passed");
        assert_eq!(
            report["cases"][0]["raw_packets"][0]["payload_text"],
            "OK\r\n"
        );
    }

    #[test]
    fn default_lua_permissions_come_from_the_declared_permission_table() {
        for permission in LUA_DEFAULT_PERMISSIONS {
            assert!(
                tool_plugin_api::LIVE_PERMISSIONS.contains(permission),
                "默认权限 {permission:?} 不在 `LIVE_PERMISSIONS` 中"
            );
            assert!(
                tool_plugin_api::PluginCapability::from_permission(permission).is_some(),
                "默认权限 {permission:?} 无法映射到能力"
            );
        }
    }
}
