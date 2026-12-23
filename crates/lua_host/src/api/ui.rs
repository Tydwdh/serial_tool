//! `ctx.ui.*` — 宿主 UI contribution 与状态栏通知 API。

use mlua::{Lua, Table, Value};

use tool_core::{Direction, Event, Payload, topics};
use tool_databus::DataBus;

use crate::convert::lua_value_to_json;

pub(crate) fn create_ui_api(lua: &Lua, bus: DataBus, source: String) -> mlua::Result<Table> {
    let table = lua.create_table()?;
    register_contribution_value_api(lua, &table, &bus, &source)?;
    register_set_status_api(lua, &table, &bus, &source)?;
    Ok(table)
}

/// ── Contribution 状态 ──：`ctx.ui.set_contribution_value(contribution_id, value)`
/// 用于更新 toggle / progress / label 等 UI contribution 的运行时状态。
fn register_contribution_value_api(
    lua: &Lua,
    ui: &Table,
    bus: &DataBus,
    source: &str,
) -> mlua::Result<()> {
    let bus_scv = bus.clone();
    let src_scv = source.to_owned();
    ui.set(
        "set_contribution_value",
        lua.create_function(move |_lua, (contribution_id, value): (String, Value)| {
            bus_scv.publish(Event::new(
                topics::UI_CONTRIBUTION_SET_VALUE,
                src_scv.clone(),
                Direction::Internal,
                Payload::Json(serde_json::json!({
                    "panel_id": "__contribution__",
                    "field_id": contribution_id,
                    "value": lua_value_to_json(value).unwrap_or(serde_json::Value::Null),
                })),
            ));
            Ok(())
        })?,
    )?;

    Ok(())
}

/// ── 状态栏 ──：`ctx.ui.set_status(text)` — 向状态栏推送一条通知（Info 级别）。
fn register_set_status_api(lua: &Lua, ui: &Table, bus: &DataBus, source: &str) -> mlua::Result<()> {
    let bus_status = bus.clone();
    let src_status = source.to_owned();
    ui.set(
        "set_status",
        lua.create_function(move |_lua, message: String| {
            bus_status.publish(Event::new(
                topics::UI_SET_STATUS,
                src_status.clone(),
                Direction::Internal,
                Payload::Json(serde_json::json!({ "message": message })),
            ));
            Ok(())
        })?,
    )?;

    Ok(())
}
