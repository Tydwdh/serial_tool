//! `ctx.test.*` — 测试框架 API（case / assert / raw_packets / latest_event_id / publish_report）。
//!
//! 本文件把宿主侧的 `__test_host` 表交给 `test_bootstrap.lua`：元数据与查询方法由 Rust
//! 注册，`test.*` 的 Lua 侧语义（case/assert 组织报告）在 bootstrap 脚本里。报告只通过
//! 总线上的 `test.result` 发出，不直接改宿主状态。

use mlua::{Lua, Table, Value};
use tool_core::{Direction, Event, Payload};
use tool_databus::DataBus;
use tool_testing::TestPacketLog;
use tool_transport::serial_topics;

use crate::LuaRunConfig;
use crate::convert::{json_to_lua_value, lua_value_to_json};

pub(crate) fn install_test_api(
    lua: &Lua,
    ctx: &Table,
    bus: DataBus,
    config: &LuaRunConfig,
) -> mlua::Result<()> {
    let host = test_host_table(lua, &bus, config)?;
    register_packet_apis(lua, &host, bus, &config.source)?;

    lua.globals().set("__test_host", host)?;

    install_bootstrap(lua, ctx)
}

/// 测试运行元数据与事件 id 查询：`run_id` / `source` / `script_name` / `now_ms` /
/// `latest_event_id`。
fn test_host_table(lua: &Lua, bus: &DataBus, config: &LuaRunConfig) -> mlua::Result<Table> {
    let host = lua.create_table()?;
    let bus_for_latest = bus.clone();

    let run_started_ms = tool_core::now_timestamp_ms();
    let run_id = format!("{}-{run_started_ms}", config.script_name);

    host.set("run_id", run_id)?;
    host.set("source", config.source.clone())?;
    host.set("script_name", config.script_name.clone())?;
    host.set("run_started_ms", run_started_ms)?;

    host.set(
        "now_ms",
        lua.create_function(|_lua, ()| Ok(tool_core::now_timestamp_ms()))?,
    )?;

    host.set(
        "latest_event_id",
        lua.create_function(move |_lua, ()| {
            Ok(bus_for_latest
                .history()
                .into_iter()
                .map(|event| event.id)
                .max()
                .unwrap_or_default())
        })?,
    )?;

    Ok(host)
}

/// 原始串口包抓取与报告发布：`raw_packets_since(start_id)`、`publish_report(report)`。
fn register_packet_apis(lua: &Lua, host: &Table, bus: DataBus, source: &str) -> mlua::Result<()> {
    let bus_for_packets = bus.clone();
    let bus_for_publish = bus;
    let source = source.to_owned();

    host.set(
        "raw_packets_since",
        lua.create_function(move |lua, start_id: u64| {
            let packets = bus_for_packets
                .history()
                .into_iter()
                .filter(|event| {
                    event.id > start_id
                        && matches!(
                            event.topic.as_str(),
                            serial_topics::SERIAL_RX | serial_topics::SERIAL_TX
                        )
                })
                .map(test_packet_from_event)
                .collect::<Vec<_>>();

            json_to_lua_value(
                lua,
                &serde_json::to_value(packets).map_err(mlua::Error::external)?,
            )
        })?,
    )?;

    host.set(
        "publish_report",
        lua.create_function(move |_lua, report: Value| {
            bus_for_publish.publish(Event::new(
                tool_core::topics::TEST_RESULT,
                source.clone(),
                Direction::Internal,
                Payload::Json(lua_value_to_json(report)?),
            ));

            Ok(())
        })?,
    )?;

    Ok(())
}

/// 跑 bootstrap 脚本，把生成的 `test` 表挂到 `ctx.test`。
fn install_bootstrap(lua: &Lua, ctx: &Table) -> mlua::Result<()> {
    lua.load(crate::TEST_BOOTSTRAP)
        .set_name("test-bootstrap")
        .exec()?;

    let test: Table = lua.globals().get("test")?;
    ctx.set("test", test)?;

    Ok(())
}

pub(crate) fn test_packet_from_event(event: Event) -> TestPacketLog {
    let payload_text = event.payload.text_lossy();

    let payload_hex = event
        .payload
        .as_bytes()
        .map(|bytes| {
            bytes
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .unwrap_or_default();

    TestPacketLog {
        id: event.id,
        timestamp_ms: event.timestamp_ms,
        topic: event.topic,
        direction: event.direction,
        payload_text,
        payload_hex,
    }
}
