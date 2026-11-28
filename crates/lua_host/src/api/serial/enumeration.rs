//! 端口枚举：`ctx.serial.list`（原始端口列表）与 `devices`（统一设备清单形态）。

use mlua::{Lua, Table};
use serde_json::json;
use tool_transport::TransportManager;

use crate::convert::json_to_lua_value;

/// ── 端口枚举 ──：`list`（原始端口列表）、`devices`（统一设备清单形态）。
pub(super) fn register_port_enumeration(
    lua: &Lua,
    serial: &Table,
    transport: &TransportManager,
) -> mlua::Result<()> {
    let transport_for_list = transport.clone();

    serial.set(
        "list",
        lua.create_function(move |lua, ()| {
            let ports = transport_for_list
                .list_serial_ports()
                .map_err(mlua::Error::external)?
                .into_iter()
                .map(|port| json!({ "port_name": port.port_name, "port_type": port.port_type }))
                .collect::<Vec<_>>();

            json_to_lua_value(lua, &serde_json::Value::Array(ports))
        })?,
    )?;

    let transport_for_devices = transport.clone();
    serial.set(
        "devices",
        lua.create_function(move |lua, ()| {
            let devices = transport_for_devices
                .list_serial_ports()
                .map_err(mlua::Error::external)?
                .into_iter()
                .map(|port| {
                    let id = port.port_name;
                    json!({
                        "id": id.clone(),
                        "label": id,
                        "kind": "serial",
                        "authorized": true,
                    })
                })
                .collect::<Vec<_>>();
            json_to_lua_value(lua, &serde_json::Value::Array(devices))
        })?,
    )?;

    Ok(())
}
