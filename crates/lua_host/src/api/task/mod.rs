//! ctx.task.* — Task API（start/cancel/pause/resume/list）+ task 生命周期收尾。
//!
//! 本文件持有 task 子表装配、启动/控制/清单，以及插件 disable 时的收尾；协程等待与每帧
//! 恢复在 `wait`，task 对象的 state/方法表在 `table`。
//!
//! 不变量：task state 的字段名（`id`/`title`/`thread`/`cancelled`/`paused`/`finished`/…）
//! 是 UI 与插件共同读取的契约，初值只在 `table::new_task_state` 定义一次。

mod table;
mod wait;

use mlua::{Function, Lua, Table, Thread, Value};
use tool_core::{Event, LogLevel};
use tool_databus::DataBus;

use crate::LuaRunConfig;
use crate::globals::{
    CURRENT_TASK_ID, PLUGIN_DISABLE, PLUGIN_TASKS, TASK_CANCELLED, TASK_FINISHED, TASK_YIELD_OP,
};

pub(crate) use wait::process_tasks;

/// 每帧最多恢复的 coroutine 数，同时限制 disable 时的唤醒轮数。
pub(super) const MAX_TASK_RESUMES_PER_TICK: usize = 50;

/// 注入 task 辅助函数（供 coroutine 内调用 yield）
pub(crate) fn install_task_helpers(lua: &Lua) -> mlua::Result<()> {
    lua.load(
        r#"
    -- 内部 yield 辅助：所有阻塞操作都通过纯 Lua wrapper yield。
    function __task_yield(yield_op)
        return coroutine.yield(yield_op)
    end
"#,
    )
    .set_name("task-helpers")
    .exec()?;
    Ok(())
}

/// ctx.task API
pub(crate) fn create_task_api(
    lua: &Lua,
    bus: DataBus,
    source: String,
    plugin_id: String,
) -> mlua::Result<Table> {
    let table = lua.create_table()?;

    let methods = table::create_task_methods_table(lua)?;
    register_start_api(lua, &table, &bus, &source, &plugin_id, &methods)?;
    register_control_apis(lua, &table, &bus, &source)?;
    register_list_api(lua, &table)?;

    Ok(table)
}

/// ── 任务启动 ──：`start(config, fn)` 建 coroutine、登记 state、首次 resume。
fn register_start_api(
    lua: &Lua,
    task_api: &Table,
    bus: &DataBus,
    source: &str,
    plugin_id: &str,
    methods: &Table,
) -> mlua::Result<()> {
    let bus_start = bus.clone();
    let src_start = source.to_owned();
    let pid_start = plugin_id.to_owned();
    let methods = methods.clone();
    task_api.set(
        "start",
        lua.create_function(move |lua, (config, func): (Table, Function)| {
            let id: String = config.get("id")?;
            let title: String = config.get("title").unwrap_or_else(|_| id.clone());
            let cancellable: bool = config.get("cancellable").unwrap_or(true);
            let pausable: bool = config.get("pausable").unwrap_or(true);

            // 创建 coroutine
            let thread = lua.create_thread(func)?;

            // 创建 task 内部状态表
            let state = table::new_task_state(lua, &id, &title, &thread, cancellable, pausable)?;

            // 存入全局任务表 — 检查同 ID 是否已有未完成任务
            let tasks: Table = lua.globals().get(PLUGIN_TASKS)?;
            if let Ok(existing) = tasks.get::<Table>(id.as_str()) {
                let finished: bool = existing.get("finished").unwrap_or(true);
                if !finished {
                    return Err(mlua::Error::external(format!(
                        "task id '{id}' is already running"
                    )));
                }
            }
            tasks.set(id.clone(), &state)?;

            // 创建用户可见的 task 对象
            let task_obj = table::create_task_object(lua, &methods, &id)?;

            bus_start.publish(Event::system_log(
                LogLevel::Info,
                &src_start,
                format!("[插件:{}] 任务 {} 已启动", pid_start, id),
            ));

            // 首次 resume：把 task_obj 传给 function(task)
            resume_new_task(lua, &state, &thread, &task_obj, &id);

            Ok(Value::Table(task_obj))
        })?,
    )?;
    Ok(())
}

/// 首次 resume：把 task_obj 传给 function(task)。
/// 如果 task 立即 yield（如 sleep），resume 返回 yield 值；
/// coroutine 的 yield_op / wake_at_ms 已在 sleep_ms 等函数中设置。
fn resume_new_task(lua: &Lua, state: &Table, thread: &Thread, task_obj: &Table, id: &str) {
    let _ = lua.globals().set(CURRENT_TASK_ID, id);
    let resume_result = thread.resume::<Value>(task_obj.clone());
    let _ = lua.globals().set(CURRENT_TASK_ID, Value::Nil);

    match resume_result {
        Ok(_) => {
            // coroutine 正常返回（未 yield，函数执行完毕）
            match thread.status() {
                mlua::ThreadStatus::Resumable => {
                    // yielded — yield_op 已由 Lua 侧设置
                }
                _ => {
                    let _ = state.set(TASK_FINISHED, true);
                }
            }
        }
        Err(_) => {
            let _ = state.set(TASK_FINISHED, true);
        }
    }
}

/// ── 任务控制 ──：`cancel` / `pause` / `resume`，按 id 改内部 state。
fn register_control_apis(
    lua: &Lua,
    task_api: &Table,
    bus: &DataBus,
    source: &str,
) -> mlua::Result<()> {
    // ctx.task.cancel(id)
    let bus_cancel = bus.clone();
    let src_cancel = source.to_owned();
    task_api.set(
        "cancel",
        lua.create_function(move |lua, id: String| {
            let tasks: Table = lua.globals().get(PLUGIN_TASKS)?;
            if let Ok(state) = tasks.get::<Table>(id.as_str()) {
                let _ = state.set(TASK_CANCELLED, true);
                let _ = state.set("paused", false);
                bus_cancel.publish(Event::system_log(
                    LogLevel::Info,
                    &src_cancel,
                    format!("任务 {} 已取消", id),
                ));
            }
            Ok(())
        })?,
    )?;

    // ctx.task.pause(id)
    task_api.set(
        "pause",
        lua.create_function(move |lua, id: String| {
            let tasks: Table = lua.globals().get(PLUGIN_TASKS)?;
            if let Ok(state) = tasks.get::<Table>(id.as_str())
                && state.get::<bool>("pausable").unwrap_or(false)
            {
                let _ = state.set("paused", true);
            }
            Ok(())
        })?,
    )?;

    // ctx.task.resume(id)
    task_api.set(
        "resume",
        lua.create_function(move |lua, id: String| {
            let tasks: Table = lua.globals().get(PLUGIN_TASKS)?;
            if let Ok(state) = tasks.get::<Table>(id.as_str()) {
                let _ = state.set("paused", false);
            }
            Ok(())
        })?,
    )?;

    Ok(())
}

/// ── 任务清单 ──：`list()` 返回所有 task 摘要。
fn register_list_api(lua: &Lua, task_api: &Table) -> mlua::Result<()> {
    task_api.set(
        "list",
        lua.create_function(move |lua, ()| {
            let tasks: Table = lua.globals().get(PLUGIN_TASKS)?;
            let result = lua.create_table()?;
            for (index, (_id, state)) in tasks.pairs::<String, Table>().flatten().enumerate() {
                let summary = summarize_task(lua, &state)?;
                result.set(index + 1, summary)?;
            }
            Ok(Value::Table(result))
        })?,
    )?;
    Ok(())
}

/// 单个 task 在 `list()` 里的摘要；字段名与缺省值都是清单契约，逐键不变。
fn summarize_task(lua: &Lua, state: &Table) -> mlua::Result<Table> {
    let summary = lua.create_table()?;
    summary.set("id", state.get::<String>("id").unwrap_or_default())?;
    summary.set("title", state.get::<String>("title").unwrap_or_default())?;
    summary.set(
        TASK_CANCELLED,
        state.get::<bool>(TASK_CANCELLED).unwrap_or(false),
    )?;
    summary.set("paused", state.get::<bool>("paused").unwrap_or(false))?;
    summary.set(
        TASK_FINISHED,
        state.get::<bool>(TASK_FINISHED).unwrap_or(false),
    )?;
    summary.set(
        "progress_current",
        state.get::<u64>("progress_current").unwrap_or(0),
    )?;
    summary.set(
        "progress_total",
        state.get::<u64>("progress_total").unwrap_or(0),
    )?;
    summary.set(
        "progress_percent",
        state.get::<f64>("progress_percent").unwrap_or(0.0),
    )?;
    summary.set("status", state.get::<String>("status").unwrap_or_default())?;
    summary.set("error", state.get::<String>("error").unwrap_or_default())?;
    Ok(summary)
}

/// 取消所有 task（插件 disable 时调用），唤醒所有 waiting task 让它们检测取消
pub(crate) fn cancel_all_tasks(lua: &Lua, bus: &DataBus, config: &LuaRunConfig) {
    let tasks: Table = match lua.globals().get(PLUGIN_TASKS) {
        Ok(t) => t,
        Err(_) => return,
    };

    let mut task_ids: Vec<String> = Vec::new();
    for (id, state) in tasks.pairs::<String, Table>().flatten() {
        let _ = state.set(TASK_CANCELLED, true);
        let _ = state.set("paused", false);
        task_ids.push(id);
    }

    // 唤醒所有 task coroutine 让它们发现 cancelled
    for _ in 0..MAX_TASK_RESUMES_PER_TICK {
        let mut any_resumed = false;
        for id in &task_ids {
            let state: Table = match tasks.get(id.as_str()) {
                Ok(s) => s,
                Err(_) => continue,
            };
            if state.get::<bool>(TASK_FINISHED).unwrap_or(true) {
                continue;
            }
            let thread: Thread = match state.get("thread") {
                Ok(t) => t,
                Err(_) => continue,
            };
            let _ = state.set(TASK_YIELD_OP, Value::Nil);
            // 强制 resume，忽略结果，标记为 finished
            let _ = thread.resume::<Value>(());
            let _ = state.set(TASK_FINISHED, true);
            any_resumed = true;
        }
        if !any_resumed {
            break;
        }
    }

    bus.publish(Event::system_log(
        LogLevel::Info,
        &config.source,
        format!("已取消 {} 个任务", task_ids.len()),
    ));
}

/// 插件停止时的收尾：先取消所有 task，再调 `on_disable`。
pub(crate) fn call_disable(lua: &Lua, bus: &DataBus, config: &LuaRunConfig) {
    // 先取消所有 task，让它们检测 cancelled 并退出
    cancel_all_tasks(lua, bus, config);

    if let Ok(function) = lua.globals().get::<Function>(PLUGIN_DISABLE)
        && let Err(error) = function.call::<()>(())
    {
        bus.publish(Event::system_log(
            LogLevel::Warn,
            &config.source,
            format!("on_disable 回调错误：{error}"),
        ));
    }
}
