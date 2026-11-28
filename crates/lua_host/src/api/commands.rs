//! `ctx.commands.*` — 插件命令注册与执行 API。
//!
//! 注册/注销改的是 `__plugin_commands` 全局表，同时向管理面广播注册表变化；`execute`
//! 走总线上的 `plugin.command.execute` 事件，由事件循环分发给本插件（或其它插件）的
//! 处理函数。

use mlua::{Function, Lua, Table, Value, Variadic};
use serde_json::json;
use tool_core::{Direction, Event, Payload, topics};
use tool_databus::DataBus;

use crate::convert::lua_value_to_json;
use crate::globals::PLUGIN_COMMANDS;

pub(crate) fn create_commands_api(
    lua: &Lua,
    bus: DataBus,
    source: String,
    plugin_id: String,
) -> mlua::Result<Table> {
    let table = lua.create_table()?;

    register_register_api(lua, &table, &bus, &source, &plugin_id)?;
    register_unregister_api(lua, &table, &bus, &source, &plugin_id)?;
    register_list_api(lua, &table)?;
    register_execute_api(lua, &table, bus, source, plugin_id)?;

    Ok(table)
}

/// `register(command, handler)`：写入命令表并广播 `plugin.command.registered`。
fn register_register_api(
    lua: &Lua,
    table: &Table,
    bus: &DataBus,
    source: &str,
    plugin_id: &str,
) -> mlua::Result<()> {
    let reg_bus = bus.clone();
    let reg_source = source.to_owned();
    let reg_pid = plugin_id.to_owned();

    table.set(
        "register",
        lua.create_function(move |lua, (command, handler): (String, Function)| {
            let commands: Table = lua.globals().get(PLUGIN_COMMANDS)?;
            commands.set(command.as_str(), handler)?;

            // 通知管理面：命令已注册
            publish_command_change(
                &reg_bus,
                &reg_source,
                &reg_pid,
                topics::PLUGIN_COMMAND_REGISTERED,
                &command,
            );

            Ok(())
        })?,
    )?;

    Ok(())
}

/// `unregister(command)`：清除命令表条目并广播 `plugin.command.unregistered`。
fn register_unregister_api(
    lua: &Lua,
    table: &Table,
    bus: &DataBus,
    source: &str,
    plugin_id: &str,
) -> mlua::Result<()> {
    let unreg_bus = bus.clone();
    let unreg_source = source.to_owned();
    let unreg_pid = plugin_id.to_owned();

    table.set(
        "unregister",
        lua.create_function(move |lua, command: String| {
            let commands: Table = lua.globals().get(PLUGIN_COMMANDS)?;
            commands.set(command.as_str(), Value::Nil)?;

            // 通知管理面：命令已注销
            publish_command_change(
                &unreg_bus,
                &unreg_source,
                &unreg_pid,
                topics::PLUGIN_COMMAND_UNREGISTERED,
                &command,
            );

            Ok(())
        })?,
    )?;

    Ok(())
}

/// `list()`：返回已注册命令名数组。
fn register_list_api(lua: &Lua, table: &Table) -> mlua::Result<()> {
    table.set(
        "list",
        lua.create_function(|lua, ()| {
            let commands: Table = lua.globals().get(PLUGIN_COMMANDS)?;
            let result = lua.create_table()?;
            for (index, command) in commands
                .pairs::<String, Value>()
                .flatten()
                .map(|pair| pair.0)
                .enumerate()
            {
                result.set(index + 1, command)?;
            }
            Ok(Value::Table(result))
        })?,
    )?;

    Ok(())
}

/// `execute(command, args)`：发布 `plugin.command.execute`，由事件循环回调处理函数。
fn register_execute_api(
    lua: &Lua,
    table: &Table,
    bus: DataBus,
    source: String,
    plugin_id: String,
) -> mlua::Result<()> {
    table.set(
        "execute",
        lua.create_function(move |_lua, values: Variadic<Value>| {
            let Some(Value::String(command)) = values.first() else {
                return Err(mlua::Error::RuntimeError(
                    "ctx.commands.execute expects command id as first argument".to_owned(),
                ));
            };
            let command = command.to_string_lossy().to_string();
            let args = values.get(1).cloned().unwrap_or(Value::Nil);
            let args = lua_value_to_json(args).unwrap_or(serde_json::Value::Null);

            bus.publish(Event::new(
                topics::PLUGIN_COMMAND_EXECUTE,
                source.clone(),
                Direction::Internal,
                Payload::Json(json!({
                    "plugin_id": plugin_id,
                    "command": command,
                    "args": args,
                    "origin": "lua.commands.execute"
                })),
            ));

            Ok(())
        })?,
    )?;

    Ok(())
}

/// 向管理面广播命令注册表的变化（注册 / 注销共用，只有 topic 不同）。
fn publish_command_change(
    bus: &DataBus,
    source: &str,
    plugin_id: &str,
    topic: &str,
    command: &str,
) {
    bus.publish(Event::new(
        topic,
        source.to_owned(),
        Direction::Internal,
        Payload::Json(json!({
            "plugin_id": plugin_id,
            "command": command,
        })),
    ));
}
