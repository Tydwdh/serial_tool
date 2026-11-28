//! 插件事件循环的唤醒调度：算出下一帧该睡多久，并触发到期的 `ctx.timer` 回调。
//!
//! 单一职责：只读 `__plugin_timers` / `__plugin_tasks` 两张全局表的调度字段，不执行回调
//! 之外的工作。`event_loop` 每帧调用 `process_timers` 与 `next_*_wait`；任务的 coroutine
//! 恢复本身在 `api::task`。到期判定与 `process_tasks` 共用同一套字段名（`globals`）。

use std::time::Duration;

use mlua::{Function, Lua, Table, Value};
use tool_core::{Event, LogLevel};
use tool_databus::DataBus;

use crate::LuaRunConfig;
use crate::globals::{
    PLUGIN_TASKS, PLUGIN_TIMERS, TASK_CANCELLED, TASK_FINISHED, TASK_YIELD_OP, YIELD_DEADLINE_MS,
    YIELD_EXPECT, YIELD_KIND, YIELD_READ_LINE, YIELD_SLEEP, YIELD_WAIT_PAUSED,
    YIELD_WRITE_LINE_AND_EXPECT,
};

/// 下一个到点的定时器还有多久；没有定时器时给 `None`（不需要为此醒来）。
pub(crate) fn next_timer_wait(lua: &Lua) -> Option<Duration> {
    let timers: Table = lua.globals().get(PLUGIN_TIMERS).ok()?;
    let now_ms = tool_core::now_timestamp_ms();

    let mut next_trigger_at = u64::MAX;

    for (_, timer) in timers.pairs::<String, Table>().flatten() {
        let trigger_at_ms: u64 = timer.get("trigger_at_ms").unwrap_or(u64::MAX);
        next_trigger_at = next_trigger_at.min(trigger_at_ms);
    }

    wait_until_ms(next_trigger_at, now_ms)
}

/// 下一个需要恢复的任务还有多久；可立即恢复（取消/无 op）时给零。
pub(crate) fn next_task_wait(lua: &Lua) -> Option<Duration> {
    let tasks: Table = lua.globals().get(PLUGIN_TASKS).ok()?;
    let now_ms = tool_core::now_timestamp_ms();
    let mut next_wake_at = u64::MAX;

    for (_, state) in tasks.pairs::<String, Table>().flatten() {
        if state.get::<bool>(TASK_FINISHED).unwrap_or(true) {
            continue;
        }
        if state.get::<bool>(TASK_CANCELLED).unwrap_or(false) {
            return Some(Duration::ZERO);
        }
        if state.get::<bool>("paused").unwrap_or(false) {
            continue;
        }

        let Some(op) = state.get::<Option<Table>>(TASK_YIELD_OP).ok().flatten() else {
            return Some(Duration::ZERO);
        };
        let kind: String = op.get(YIELD_KIND).unwrap_or_default();
        match kind.as_str() {
            YIELD_SLEEP => {
                let wake_at_ms: u64 = state.get("wake_at_ms").unwrap_or(0);
                next_wake_at = next_wake_at.min(wake_at_ms);
            }
            YIELD_READ_LINE | YIELD_WRITE_LINE_AND_EXPECT => {
                let deadline_ms: u64 = op.get(YIELD_DEADLINE_MS).unwrap_or(0);
                if deadline_ms > 0 {
                    next_wake_at = next_wake_at.min(deadline_ms);
                }
            }
            YIELD_EXPECT => {
                let deadline_ms: u64 = op.get(YIELD_DEADLINE_MS).unwrap_or(0);
                next_wake_at = next_wake_at.min(deadline_ms);
            }
            YIELD_WAIT_PAUSED => {}
            _ => {}
        }
    }

    wait_until_ms(next_wake_at, now_ms)
}

/// 把"最早一个到点时刻"换算成本轮该等待的时长。
///
/// `u64::MAX` 是没有等待者的哨兵（返回 `None`）；时刻已到或已过返回零，让调用方立刻再跑
/// 一轮定时器/任务；其余情况等到那个时刻为止。
fn wait_until_ms(target_ms: u64, now_ms: u64) -> Option<Duration> {
    if target_ms == u64::MAX {
        return None;
    }

    if target_ms <= now_ms {
        return Some(Duration::ZERO);
    }

    Some(Duration::from_millis(target_ms - now_ms))
}

/// 两个"还要等多久"取较早者；任一侧有等待就以它为准。
pub(crate) fn min_wait(a: Option<Duration>, b: Option<Duration>) -> Option<Duration> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(wait), None) | (None, Some(wait)) => Some(wait),
        (None, None) => None,
    }
}

/// 触发所有到期的 `ctx.timer` 回调：周期性的重排下一次触发，一次性的从表里移除。
pub(crate) fn process_timers(lua: &Lua, bus: &DataBus, config: &LuaRunConfig) {
    let Ok(timers) = lua.globals().get::<Table>(PLUGIN_TIMERS) else {
        return;
    };

    let now_ms = tool_core::now_timestamp_ms();
    let mut expired = Vec::new();

    for (id, timer) in timers.pairs::<String, Table>().flatten() {
        let trigger_at_ms: u64 = timer.get("trigger_at_ms").unwrap_or(u64::MAX);

        if now_ms < trigger_at_ms {
            continue;
        }

        if let Ok(function) = timer.get::<Function>("callback")
            && let Err(error) = function.call::<()>(())
        {
            bus.publish(Event::system_log(
                LogLevel::Warn,
                &config.source,
                format!("定时器错误：{error}"),
            ));
        }

        let interval_ms: u64 = timer.get("interval_ms").unwrap_or(0);

        if interval_ms > 0 {
            let _ = timer.set("trigger_at_ms", now_ms + interval_ms);
        } else {
            expired.push(id);
        }
    }

    for id in expired {
        let _ = timers.set(id, Value::Nil);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::globals::{TASK_CANCELLED, TASK_FINISHED, TASK_YIELD_OP, YIELD_SLEEP};
    use mlua::Lua;

    #[test]
    fn next_task_wait_tracks_sleep_wake_time() {
        let lua = Lua::new();
        let tasks = lua.create_table().unwrap();
        lua.globals().set(PLUGIN_TASKS, tasks.clone()).unwrap();

        let state = lua.create_table().unwrap();
        state.set(TASK_FINISHED, false).unwrap();
        state.set(TASK_CANCELLED, false).unwrap();
        state.set("paused", false).unwrap();
        state
            .set("wake_at_ms", tool_core::now_timestamp_ms() + 10)
            .unwrap();

        let op = lua.create_table().unwrap();
        op.set(YIELD_KIND, YIELD_SLEEP).unwrap();
        state.set(TASK_YIELD_OP, op).unwrap();
        tasks.set("sleepy", state).unwrap();

        let wait = next_task_wait(&lua).expect("sleeping task should set next wait");
        assert!(
            wait <= Duration::from_millis(10),
            "sleeping task wait should be <= 10ms, got {wait:?}"
        );
    }
}
