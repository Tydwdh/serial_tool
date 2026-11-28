//! 插件命令事件分发：把 `plugin.command.execute` 事件交给插件注册的处理函数。
//!
//! 只处理管理面发来的命令执行请求；`plugin.command.registered/unregistered` 与
//! `ui.contribution.set_value` 等管理面事件由 `event_loop` 在更前面直接跳过。命令表
//! `__plugin_commands` 由 `ctx.commands.register` 写入（`api::commands`）。

use mlua::{Function, Lua, Table, Value};
use serde_json::Value as JsonValue;
use tool_core::{Event, LogLevel, Payload, topics};
use tool_databus::DataBus;

use crate::LuaRunConfig;
use crate::convert::json_to_lua_value;
use crate::globals::PLUGIN_COMMANDS;
use crate::host_services::LuaHostServices;

/// 处理一条插件命令事件；返回 `true` 表示事件已被本函数消费（含被丢弃的情况）。
///
/// 非命令 topic 返回 `false`，让调用方继续走普通 `ctx.bus.on` 回调路径。
pub(crate) fn handle_plugin_command_event(
    lua: &Lua,
    bus: &DataBus,
    config: &LuaRunConfig,
    host_services: &LuaHostServices,
    event: &Event,
) -> bool {
    if event.topic != topics::PLUGIN_COMMAND_EXECUTE {
        return false;
    }

    let Some(payload) = json_payload(bus, config, event) else {
        return true;
    };

    if payload.get("plugin_id").and_then(JsonValue::as_str)
        != Some(host_services.plugin_id.as_str())
    {
        return true;
    }

    let Some(command) = payload
        .get("command")
        .and_then(JsonValue::as_str)
        .filter(|command| !command.trim().is_empty())
    else {
        warn(bus, config, "已忽略插件命令事件：缺少 command 字段");
        return true;
    };

    let Some(commands) = command_table(lua, bus, config) else {
        return true;
    };

    let Some(handler) = command_handler(&commands, command, bus, config) else {
        return true;
    };

    invoke_handler(lua, bus, config, command, handler, payload);
    true
}

/// 取出事件里的 JSON payload；类型不对时记警告并返回 `None`。
fn json_payload<'a>(
    bus: &DataBus,
    config: &LuaRunConfig,
    event: &'a Event,
) -> Option<&'a JsonValue> {
    match &event.payload {
        Payload::Json(payload) => Some(payload),
        _ => {
            warn(bus, config, "已忽略插件命令事件：payload 不是 JSON");
            None
        }
    }
}

/// 读插件的命令表；读不到时记警告并返回 `None`（事件按已消费处理）。
fn command_table(lua: &Lua, bus: &DataBus, config: &LuaRunConfig) -> Option<Table> {
    match lua.globals().get(PLUGIN_COMMANDS) {
        Ok(commands) => Some(commands),
        Err(error) => {
            warn(bus, config, format!("插件命令表不可用：{error}"));
            None
        }
    }
}

/// 按命令名取处理函数；未注册只记 debug，不当作错误。
fn command_handler(
    commands: &Table,
    command: &str,
    bus: &DataBus,
    config: &LuaRunConfig,
) -> Option<Function> {
    match commands.get(command) {
        Ok(handler) => Some(handler),
        Err(_) => {
            bus.publish(Event::system_log(
                LogLevel::Debug,
                &config.source,
                format!("插件命令 '{command}' 未注册"),
            ));
            None
        }
    }
}

/// 把 payload 转成 Lua 值后调用处理函数；转换/执行失败都只记日志。
fn invoke_handler(
    lua: &Lua,
    bus: &DataBus,
    config: &LuaRunConfig,
    command: &str,
    handler: Function,
    payload: &JsonValue,
) {
    match json_to_lua_value(lua, payload) {
        Ok(args) => {
            if let Err(error) = handler.call::<Value>(args) {
                warn(
                    bus,
                    config,
                    format!("插件命令 '{command}' 执行失败：{error}"),
                );
            }
        }
        Err(error) => {
            warn(
                bus,
                config,
                format!("插件命令 '{command}' payload 转换失败：{error}"),
            );
        }
    }
}

/// 统一以 Warn 级别把命令事件相关原因写进系统日志。
fn warn(bus: &DataBus, config: &LuaRunConfig, reason: impl Into<String>) {
    bus.publish(Event::system_log(
        LogLevel::Warn,
        &config.source,
        reason.into(),
    ));
}
