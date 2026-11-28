//! ctx.serial.* — 串口 API（list/open/close/send/expect/read_line/write_line_and_expect）。
//!
//! 本文件是子表装配与跨子模块共享原语（当前任务 id、yield op 挂载、补行）的唯一所有者；
//! 端口枚举、生命周期/状态、直发、等待响应分别在 `enumeration`/`lifecycle`/`send`/
//! `expect`。子模块只注册自己的方法，不互相调用。
//!
//! 注册顺序不变量：`install_serial_blocking_wrappers`（`expect`）必须最后执行，它用 Lua
//! wrapper 覆盖此前注册的 `expect`/`read_line`/`write_line_and_expect` 底层方法。

mod enumeration;
mod expect;
mod lifecycle;
mod send;

use mlua::{Lua, Table};
use tool_databus::DataBus;
use tool_transport::TransportManager;

use crate::globals::{CURRENT_TASK_ID, PLUGIN_TASKS, TASK_YIELD_OP};
use crate::host_services::LuaHostServices;

/// Shared ctx pattern matcher.
pub(crate) use tool_plugin_api::ctx::match_pattern as match_pat;

pub(crate) fn create_serial_api(
    lua: &Lua,
    bus: DataBus,
    transport: TransportManager,
    host_services: &LuaHostServices,
) -> mlua::Result<Table> {
    let table = lua.create_table()?;

    // 注册顺序不可调整：`install_serial_blocking_wrappers` 会用 Lua wrapper 覆盖
    // 前面注册的同名底层方法（expect / read_line / write_line_and_expect）。
    enumeration::register_port_enumeration(lua, &table, &transport)?;
    lifecycle::register_port_lifecycle(lua, &table, &transport)?;
    send::register_send_apis(lua, &table, &transport)?;
    lifecycle::register_port_status_apis(lua, &table, &transport)?;
    expect::register_expect_apis(lua, &table, &bus, &transport, host_services)?;
    send::register_line_buffer_apis(lua, &table, &transport, host_services)?;
    expect::register_read_line_apis(lua, &table, &transport, host_services)?;
    expect::register_write_line_and_expect_apis(lua, &table, &transport, host_services)?;
    expect::install_serial_blocking_wrappers(lua, &table)?;

    Ok(table)
}

/// 当前是否在 ctx.task 协程内（依据 CURRENT_TASK_ID 是否为空）。
fn current_task_id(lua: &Lua) -> String {
    lua.globals()
        .get::<String>(CURRENT_TASK_ID)
        .unwrap_or_default()
}

/// 取当前任务 id；不在 `ctx.task` 协程内时报错。`api` 只影响消息里的函数名。
fn require_task_id(lua: &Lua, api: &str) -> mlua::Result<String> {
    let task_id = current_task_id(lua);
    if task_id.is_empty() {
        return Err(mlua::Error::RuntimeError(format!(
            "ctx.serial.{api} 必须在 ctx.task 协程内调用"
        )));
    }
    Ok(task_id)
}

/// 取该任务在 `PLUGIN_TASKS` 里的 state 表；任务不在表里（已退出）时给 `None`。
/// 读不到 `PLUGIN_TASKS` 全局本身仍按错误上抛，与各调用点原行为一致。
fn task_state(lua: &Lua, task_id: &str) -> mlua::Result<Option<Table>> {
    let tasks: Table = lua.globals().get(PLUGIN_TASKS)?;
    Ok(tasks.get::<Table>(task_id).ok())
}

/// 把 yield op 挂到该任务的 state 上，供 `process_tasks` 下一帧消费。
/// state 取不到时静默跳过 —— op 仍会返回给 Lua 侧去 yield，与原实现一致。
fn attach_yield_op(lua: &Lua, task_id: &str, op: &Table) -> mlua::Result<()> {
    if let Some(state) = task_state(lua, task_id)? {
        let _ = state.set(TASK_YIELD_OP, op.clone());
    }
    Ok(())
}

/// 按行发送：调用方没自带换行时补一个，避免各 API 各写一遍补行逻辑。
fn with_newline(line: String) -> String {
    if line.ends_with('\n') {
        line
    } else {
        format!("{line}\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_pat_anchor_matches_plain_line() {
        // 行首无 (...) 前缀：行为与原 starts_with 一致
        assert!(match_pat("ok*43", "^ok"));
        assert!(match_pat("ok", "^ok"));
        assert!(!match_pat("rookie", "^ok"));
        assert!(!match_pat("Bed OK", "^ok"));
    }

    #[test]
    fn match_pat_anchor_skips_paren_prefix() {
        // 部分 Marlin 分支给每行加 (数字) 前缀，^ 锚定应跳过它
        assert!(match_pat("(0.00000)ok*43", "^ok"));
        assert!(match_pat("(2.00000)Resend: N5", "^Resend:"));
        assert!(match_pat("(1.00000)Error:Printer halted", "^Error"));
        assert!(match_pat("(0.00000)OK", "^OK"));
    }

    #[test]
    fn match_pat_anchor_with_paren_prefix_still_precise() {
        // 跳过前缀后仍需精确 starts_with，避免误匹配
        assert!(!match_pat("(0.00000)rookie", "^ok"));
        assert!(!match_pat("(0.00000)Bed OK", "^ok"));
    }

    #[test]
    fn match_pat_substring_unaffected() {
        // 无 ^ 的 pattern 走 contains，不受前缀跳过影响
        assert!(match_pat("(0.00000)echo:busy: processing", "busy"));
        assert!(!match_pat("(0.00000)ok", "resend"));
    }

    #[test]
    fn match_pat_paren_prefix_no_close_is_left_as_is() {
        // 行首 ( 但无 )：不当作前缀，原样 starts_with（必然不匹配 ^ok）
        assert!(!match_pat("(unclosed ok", "^ok"));
    }

    #[test]
    fn match_pat_regex_prefix() {
        // re: 前缀走正则（Rust regex 语法），自动跳过 (...) 前缀后匹配
        assert!(match_pat("done", "re:^done$"));
        assert!(!match_pat("DONE", "re:^done$")); // regex 默认区分大小写
        assert!(match_pat("(0.00000)done", "re:^done$"));
        assert!(match_pat("M105 ok 12.3", "re:\\d+\\.\\d+"));
        assert!(!match_pat("M105 ok 12.3", "re:^error"));
        assert!(!match_pat("rookie ok", "re:^ok"));
    }

    #[test]
    fn match_pat_regex_skips_paren_prefix() {
        assert!(match_pat("(1.234)ok", "re:^ok"));
        assert!(!match_pat("(1.234)rookie", "re:^ok"));
        assert!(match_pat("(1.234)Error:Line Number", "re:^Error"));
    }

    #[test]
    fn match_pat_invalid_regex_returns_false() {
        // 非法正则不 panic，按不匹配处理
        assert!(!match_pat("anything", "re:["));
    }

    #[test]
    fn match_pat_regex_ignore_case_flag() {
        // (?i) 内联标志可用
        assert!(match_pat("DONE", "re:(?i)^done$"));
    }
}
