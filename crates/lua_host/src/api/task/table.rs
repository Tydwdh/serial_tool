//! task 对象的 state 与可调用方法：`__plugin_tasks` 里的内部 state 表、用户可见的 `id`
//! 代理表，以及 `is_cancelled`/`sleep_ms`/`set_progress`/`log` 等方法。
//!
//! 方法通过 `task.id` 反查 state；`sleep_ms` / `wait_if_paused` 的 Rust 半边只负责设置
//! state 并返回 yield op，真正的 `coroutine.yield` 在 Lua wrapper 里。这样的分工让暂停与
//! 唤醒语义只由 `wait` 一处消费。

use mlua::{Function, Lua, Table, Value};

use crate::globals::{
    PLUGIN_TASKS, TASK_CANCELLED, TASK_FINISHED, TASK_YIELD_OP, YIELD_KIND, YIELD_SLEEP,
    YIELD_WAIT_PAUSED,
};

/// 从 task 对象获取 state table
fn get_state_for_task(lua: &Lua, task: &Table) -> mlua::Result<Table> {
    let id: String = task.get("id")?;
    let tasks: Table = lua.globals().get(PLUGIN_TASKS)?;
    tasks.get(id.as_str())
}

/// 注入 task 对象方法，每个方法通过 task.id 查找 __plugin_tasks 中的实际 state
pub(super) fn create_task_methods_table(lua: &Lua) -> mlua::Result<Table> {
    let tbl = lua.create_table()?;

    register_state_queries(lua, &tbl)?;
    register_wait_methods(lua, &tbl)?;
    register_progress_methods(lua, &tbl)?;
    register_log_method(lua, &tbl)?;
    install_task_method_wrappers(lua, &tbl)?;

    Ok(tbl)
}

/// 只读状态查询：`task:is_cancelled()` / `task:is_paused()`。
fn register_state_queries(lua: &Lua, tbl: &Table) -> mlua::Result<()> {
    // task:is_cancelled() → bool
    tbl.set(
        "is_cancelled",
        lua.create_function(|lua, task: Table| {
            let state = get_state_for_task(lua, &task)?;
            Ok(state.get::<bool>(TASK_CANCELLED).unwrap_or(false))
        })?,
    )?;

    // task:is_paused() → bool
    tbl.set(
        "is_paused",
        lua.create_function(|lua, task: Table| {
            let state = get_state_for_task(lua, &task)?;
            Ok(state.get::<bool>("paused").unwrap_or(false))
        })?,
    )?;

    Ok(())
}

/// 会暂停 coroutine 的两个方法的 Rust 半边：只设置 state，返回 yield op。
fn register_wait_methods(lua: &Lua, tbl: &Table) -> mlua::Result<()> {
    // task:sleep_ms(ms) 的 Rust 半边：设置状态并返回 yield op。
    tbl.set(
        "__sleep_ms_begin",
        lua.create_function(|lua, (task, ms): (Table, u64)| {
            let state = get_state_for_task(lua, &task)?;
            let _ = state.set("wake_at_ms", tool_core::now_timestamp_ms() + ms);
            let op = lua.create_table()?;
            op.set(YIELD_KIND, YIELD_SLEEP)?;
            op.set("ms", ms)?;
            let _ = state.set(TASK_YIELD_OP, op.clone());
            Ok(Value::Table(op))
        })?,
    )?;

    // task:wait_if_paused() 的 Rust 半边：暂停时返回 yield op。
    tbl.set(
        "__wait_if_paused_begin",
        lua.create_function(|lua, task: Table| {
            let state = get_state_for_task(lua, &task)?;
            if !state.get::<bool>("paused").unwrap_or(false) {
                return Ok(Value::Nil);
            }
            let op = lua.create_table()?;
            op.set(YIELD_KIND, YIELD_WAIT_PAUSED)?;
            let _ = state.set(TASK_YIELD_OP, op.clone());
            Ok(Value::Table(op))
        })?,
    )?;

    Ok(())
}

/// 进度与状态回写：`set_progress` / `set_progress_percent` / `set_status`。
fn register_progress_methods(lua: &Lua, tbl: &Table) -> mlua::Result<()> {
    // task:set_progress(current, total)
    tbl.set(
        "set_progress",
        lua.create_function(|lua, (task, current, total): (Table, u64, u64)| {
            let state = get_state_for_task(lua, &task)?;
            let _ = state.set("progress_current", current);
            let _ = state.set("progress_total", total);
            Ok(())
        })?,
    )?;

    // task:set_progress_percent(percent)
    tbl.set(
        "set_progress_percent",
        lua.create_function(|lua, (task, percent): (Table, f64)| {
            let state = get_state_for_task(lua, &task)?;
            let _ = state.set("progress_percent", percent.clamp(0.0, 100.0));
            Ok(())
        })?,
    )?;

    // task:set_status(text)
    tbl.set(
        "set_status",
        lua.create_function(|lua, (task, text): (Table, String)| {
            let state = get_state_for_task(lua, &task)?;
            let _ = state.set("status", text);
            Ok(())
        })?,
    )?;

    Ok(())
}

/// `task:log(level, message)`：追加到 state 的 `logs` 数组。
fn register_log_method(lua: &Lua, tbl: &Table) -> mlua::Result<()> {
    // task:log(level, message)
    tbl.set(
        "log",
        lua.create_function(|lua, (task, level, message): (Table, String, String)| {
            let state = get_state_for_task(lua, &task)?;
            let entry = lua.create_table()?;
            entry.set("level", level)?;
            entry.set("message", message)?;
            entry.set("timestamp_ms", tool_core::now_timestamp_ms())?;
            if let Ok(logs) = state.get::<Table>("logs") {
                let idx = logs.raw_len() + 1;
                logs.set(idx, entry)?;
                Ok(())
            } else {
                // 防御降级：极端情况下建表失败则向调用方报告错误，绝不污染全局命名空间。
                let logs = lua.create_table().map_err(|e| {
                    mlua::Error::RuntimeError(format!(
                        "task:log create_table failed: {e}; log entries will be lost"
                    ))
                })?;
                let idx = logs.raw_len() + 1;
                logs.set(idx, entry)?;
                let _ = state.set("logs", logs);
                Ok(())
            }
        })?,
    )?;
    Ok(())
}

/// Lua wrapper：把 `sleep_ms` / `wait_if_paused` 的 yield op 真正 yield 出去。
fn install_task_method_wrappers(lua: &Lua, methods: &Table) -> mlua::Result<()> {
    let install: Function = lua
        .load(
            r#"
return function(methods)
    methods.sleep_ms = function(task, ms)
        local op = methods.__sleep_ms_begin(task, ms)
        if op ~= nil then
            return coroutine.yield(op)
        end
    end

    methods.wait_if_paused = function(task)
        local op = methods.__wait_if_paused_begin(task)
        if op ~= nil then
            return coroutine.yield(op)
        end
    end
end
"#,
        )
        .set_name("task-method-wrappers")
        .eval()?;
    install.call::<()>(methods.clone())
}

/// task 的内部状态表：字段名与初值都是 UI/插件侧读取的契约，逐项与 `start` 原实现一致。
pub(super) fn new_task_state(
    lua: &Lua,
    id: &str,
    title: &str,
    thread: &mlua::Thread,
    cancellable: bool,
    pausable: bool,
) -> mlua::Result<Table> {
    let state = lua.create_table()?;
    state.set("id", id)?;
    state.set("title", title)?;
    state.set("thread", thread)?;
    state.set(TASK_CANCELLED, false)?;
    state.set("paused", false)?;
    state.set("cancellable", cancellable)?;
    state.set("pausable", pausable)?;
    state.set("progress_current", 0_u64)?;
    state.set("progress_total", 0_u64)?;
    state.set("progress_percent", Value::Nil)?;
    state.set("status", "running")?;
    state.set("wake_at_ms", 0_u64)?;
    state.set(TASK_YIELD_OP, Value::Nil)?;
    state.set(TASK_FINISHED, false)?;
    state.set("error", Value::Nil)?;
    state.set("logs", lua.create_table()?)?;
    Ok(state)
}

/// 用户可见的 task 对象：只带 id，其余键经元表先查方法表再查 state。
pub(super) fn create_task_object(lua: &Lua, methods: &Table, id: &str) -> mlua::Result<Table> {
    let task_obj = lua.create_table()?;
    task_obj.set("id", id)?;

    // __index: 先查方法表，再查 state
    let mt = lua.create_table()?;
    let m_ref = methods.clone();
    mt.set(
        "__index",
        lua.create_function(move |lua, (tbl, key): (Table, String)| {
            // 先查方法
            if let Ok(v) = m_ref.get::<Value>(key.as_str())
                && !v.is_nil()
            {
                return Ok(v);
            }
            // 再查 state
            let task_id: String = tbl.get("id")?;
            let tasks: Table = lua.globals().get(PLUGIN_TASKS)?;
            if let Ok(s) = tasks.get::<Table>(task_id.as_str())
                && let Ok(v) = s.get::<Value>(key.as_str())
            {
                return Ok(v);
            }
            Ok(Value::Nil)
        })?,
    )?;
    let _ = task_obj.set_metatable(Some(mt));
    Ok(task_obj)
}
