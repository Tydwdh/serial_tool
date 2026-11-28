//! 串口写路径：直发（`send_to` / `send_hex_to`）与行缓冲写入（`flush_rx` / `write_line`）。
//!
//! 不补换行的直发与补换行的按行发送是两种契约，分别由 `register_send_apis` 与
//! `register_line_buffer_apis` 注册；等待响应的方法在 `expect`。

use mlua::{Lua, Table};
use tool_transport::TransportManager;

use crate::host_services::{LuaHostServices, line_buffer_key};

use super::with_newline;

/// ── 直发 ──：`send_to`（文本）、`send_hex_to`（十六进制），不补换行。
pub(super) fn register_send_apis(
    lua: &Lua,
    serial: &Table,
    transport: &TransportManager,
) -> mlua::Result<()> {
    let transport_for_send_to = transport.clone();

    serial.set(
        "send_to",
        lua.create_function(move |_lua, (port, text): (String, String)| {
            transport_for_send_to
                .send_text_to(&port, &text)
                .map_err(mlua::Error::external)
        })?,
    )?;

    let transport_for_send_hex_to = transport.clone();

    serial.set(
        "send_hex_to",
        lua.create_function(move |_lua, (port, text): (String, String)| {
            transport_for_send_hex_to
                .send_hex_to(&port, &text)
                .map_err(mlua::Error::external)
        })?,
    )?;

    Ok(())
}

/// ── 行缓冲区操作 ──：`flush_rx`（丢弃本插件该端口的已缓存行）、`write_line`（按行发送）。
pub(super) fn register_line_buffer_apis(
    lua: &Lua,
    serial: &Table,
    transport: &TransportManager,
    host_services: &LuaHostServices,
) -> mlua::Result<()> {
    // ctx.serial.flush_rx(port_name)
    let lb_flush = host_services.line_buffers.clone();
    let pid_flush = host_services.plugin_id.clone();
    let transport_flush = transport.clone();
    serial.set(
        "flush_rx",
        lua.create_function(move |_lua, port_name: String| {
            let port_name = transport_flush
                .canonical_open_port_name(&port_name)
                .unwrap_or(port_name);
            if let Some(map) = &lb_flush {
                let key = line_buffer_key(&pid_flush, &port_name);
                map.lock().remove(&key);
            }
            Ok(())
        })?,
    )?;

    // ctx.serial.write_line(port_name, line)
    let transport_wl = transport.clone();
    serial.set(
        "write_line",
        lua.create_function(move |_lua, (port, line): (String, String)| {
            let port = transport_wl.canonical_open_port_name(&port).unwrap_or(port);
            let text = with_newline(line);
            transport_wl
                .send_text_to(&port, &text)
                .map_err(mlua::Error::external)
        })?,
    )?;

    Ok(())
}
