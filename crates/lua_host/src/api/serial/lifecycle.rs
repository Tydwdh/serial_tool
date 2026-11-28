//! 端口生命周期与状态：`open` / `close` / `close_port` / `status_port` / `open_ports`。
//!
//! `close` 只关闭本插件通过 `ctx.serial.open` 打开的端口，避免误关用户手动打开的串口。

use std::sync::Arc;
use std::sync::Mutex;

use mlua::{Lua, Table, Value};
use serde_json::json;
use tool_transport::TransportManager;

use crate::convert::{json_to_lua_value, lua_value_to_serial_config};

/// ── 端口生命周期 ──：`open` / `close` / `close_port`。
pub(super) fn register_port_lifecycle(
    lua: &Lua,
    serial: &Table,
    transport: &TransportManager,
) -> mlua::Result<()> {
    let transport_for_open = transport.clone();
    // 记录本插件通过 ctx.serial.open 打开的端口，供 close() 只关闭自己打开的端口。
    let opened_by_plugin: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let opened_open = opened_by_plugin.clone();

    serial.set(
        "open",
        lua.create_function(move |_lua, config: Value| {
            let cfg = lua_value_to_serial_config(config)?;
            transport_for_open
                .open_serial(cfg.clone())
                .map_err(mlua::Error::external)?;
            opened_open
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(cfg.port_name);
            Ok(())
        })?,
    )?;

    let transport_for_close = transport.clone();
    let opened_close = opened_by_plugin.clone();

    serial.set(
        "close",
        lua.create_function(move |_lua, ()| {
            // 只关闭本插件通过 ctx.serial.open 打开的端口，避免误关用户手动打开的串口。
            let owned: Vec<String> = opened_close
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .drain(..)
                .collect();
            for port in &owned {
                transport_for_close.close_port(port);
            }
            Ok(())
        })?,
    )?;

    let transport_for_close_port = transport.clone();

    serial.set(
        "close_port",
        lua.create_function(move |_lua, port: String| {
            transport_for_close_port.close_port(&port);
            Ok(())
        })?,
    )?;

    Ok(())
}

/// ── 端口状态查询 ──：`status_port`、`open_ports`。
pub(super) fn register_port_status_apis(
    lua: &Lua,
    serial: &Table,
    transport: &TransportManager,
) -> mlua::Result<()> {
    let transport_for_status_port = transport.clone();

    serial.set(
        "status_port",
        lua.create_function(move |lua, port: String| {
            let status = transport_for_status_port.status_port(&port);

            json_to_lua_value(
                lua,
                &json!({
                    "open": status.open,
                    "port_name": status.port_name,
                    "baud_rate": status.baud_rate,
                }),
            )
        })?,
    )?;

    let transport_for_open_ports = transport.clone();

    serial.set(
        "open_ports",
        lua.create_function(move |_lua, ()| Ok(transport_for_open_ports.open_ports()))?,
    )?;

    Ok(())
}
