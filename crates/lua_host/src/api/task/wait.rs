//! task 协程等待与恢复：每帧判断哪些等待到点/命中，写结果槽并 resume 对应 coroutine。
//!
//! 四类等待共用一套结果槽约定（`_read_result` / `_read_result_err` 与
//! `_expect_result` / `_expect_err`），`process_tasks` 是唯一消费这些槽的入口。
//! 超时判定与命中判定的顺序即原内联实现的顺序，改动会改变插件可观察行为。

use mlua::{Lua, Table, Thread, Value};
use tool_core::{Event, LogLevel};
use tool_databus::DataBus;

use crate::LuaRunConfig;
use crate::api::serial::match_pat;
use crate::globals::{
    CURRENT_TASK_ID, EXPECT_ACTION, EXPECT_PATTERN, PLUGIN_TASKS, TASK_CANCELLED, TASK_FINISHED,
    TASK_YIELD_OP, YIELD_CONTINUE_RESETS_TIMEOUT, YIELD_DEADLINE_MS, YIELD_EXPECT, YIELD_KIND,
    YIELD_PORT, YIELD_READ_LINE, YIELD_SLEEP, YIELD_TIMEOUT_MS, YIELD_WAIT_PAUSED,
    YIELD_WRITE_LINE_AND_EXPECT,
};
use crate::host_services::{LineBufferMap, LuaHostServices, line_buffer_key};

use super::MAX_TASK_RESUMES_PER_TICK;

/// 把字符串写进 task state 的某个键。`create_string` 失败时退回 nil：
/// 调度循环每帧都跑，这里绝不允许因为一次字符串分配失败而 panic。
fn write_state_string(lua: &Lua, state: &Table, key: &str, value: &str) {
    let _ = state.set(
        key,
        lua.create_string(value)
            .map(Value::String)
            .unwrap_or(Value::Nil),
    );
}

/// 一次等待以失败收尾：结果置 nil + 错误原因（"cancelled" / "timeout"）。
fn wait_failed(lua: &Lua, state: &Table, result_key: &str, err_key: &str, reason: &str) {
    let _ = state.set(result_key, Value::Nil);
    write_state_string(lua, state, err_key, reason);
}

/// 一次等待以命中收尾：结果 + 清空错误。
fn wait_hit(lua: &Lua, state: &Table, result_key: &str, err_key: &str, value: &str) {
    write_state_string(lua, state, result_key, value);
    let _ = state.set(err_key, Value::Nil);
}

/// 每帧恢复可运行的 task coroutine。
pub(crate) fn process_tasks(
    lua: &Lua,
    bus: &DataBus,
    config: &LuaRunConfig,
    host_services: &LuaHostServices,
) {
    let tasks: Table = match lua.globals().get(PLUGIN_TASKS) {
        Ok(t) => t,
        Err(_) => return,
    };

    // 先收集需要恢复的 task id
    let ready_ids = collect_ready_tasks(lua, &tasks, host_services);

    // 再按每帧上限恢复这些 coroutine
    resume_ready_tasks(lua, bus, config, &tasks, &ready_ids);

    // 清除当前 task id
    let _ = lua.globals().set(CURRENT_TASK_ID, Value::Nil);
}

/// 收集本帧可恢复的 task id：判定 cancelled / sleep / read_line / expect 的到点
/// 与命中，并把结果写进各等待的结果槽。判定与副作用的顺序同原内联实现。
fn collect_ready_tasks(lua: &Lua, tasks: &Table, host_services: &LuaHostServices) -> Vec<String> {
    let now_ms = tool_core::now_timestamp_ms();
    let mut ready_ids: Vec<String> = Vec::new();
    for (id, state) in tasks.pairs::<String, Table>().flatten() {
        if state.get::<bool>(TASK_FINISHED).unwrap_or(true) {
            continue;
        }

        // ── cancelled 优先：打断 sleep/read_line/expect/paused 等一切等待 ──
        if state.get::<bool>(TASK_CANCELLED).unwrap_or(false) {
            wake_cancelled_wait(lua, &state);
            ready_ids.push(id);
            continue;
        }

        // ── 非 cancelled：正常调度 ──
        if state.get::<bool>("paused").unwrap_or(false) {
            continue;
        }

        if let Ok(op) = state.get::<Table>(TASK_YIELD_OP)
            && !wait_is_due(lua, &state, &op, now_ms, host_services)
        {
            continue;
        }
        ready_ids.push(id);
    }
    ready_ids
}

/// 取消时按当前等待类型写入失败结果，让 coroutine 恢复后立刻看到 cancelled。
fn wake_cancelled_wait(lua: &Lua, state: &Table) {
    if let Ok(op) = state.get::<Table>(TASK_YIELD_OP) {
        let kind: String = op.get(YIELD_KIND).unwrap_or_default();
        match kind.as_str() {
            YIELD_READ_LINE => {
                wait_failed(lua, state, "_read_result", "_read_result_err", "cancelled");
            }
            // expect 与 write_line_and_expect 共用同一对结果槽
            YIELD_EXPECT | YIELD_WRITE_LINE_AND_EXPECT => {
                wait_failed(lua, state, "_expect_result", "_expect_err", "cancelled");
            }
            _ => {
                // sleep / wait_paused / unknown: 直接恢复
            }
        }
    }
}

/// 该 task 的等待是否已到点或已命中：true 表示可以恢复 coroutine，
/// false 表示本帧继续等待（原各分支的 `continue`）。
fn wait_is_due(
    lua: &Lua,
    state: &Table,
    op: &Table,
    now_ms: u64,
    host_services: &LuaHostServices,
) -> bool {
    let kind: String = op.get(YIELD_KIND).unwrap_or_default();
    match kind.as_str() {
        YIELD_SLEEP => {
            let wake_at_ms: u64 = state.get("wake_at_ms").unwrap_or(0);
            now_ms >= wake_at_ms
        }
        // 暂停中：由 wait_if_paused 自己决定何时恢复
        YIELD_WAIT_PAUSED => false,
        YIELD_READ_LINE => read_line_is_due(lua, state, op, now_ms, host_services),
        YIELD_EXPECT => expect_is_due(lua, state, op, now_ms, host_services),
        YIELD_WRITE_LINE_AND_EXPECT => {
            write_line_and_expect_is_due(lua, state, op, now_ms, host_services)
        }
        _ => false,
    }
}

/// `read_line` 等待：超时写失败结果，否则消费一行写回结果槽。
fn read_line_is_due(
    lua: &Lua,
    state: &Table,
    op: &Table,
    now_ms: u64,
    host_services: &LuaHostServices,
) -> bool {
    let port: String = op.get(YIELD_PORT).unwrap_or_default();
    let deadline_ms: u64 = op.get(YIELD_DEADLINE_MS).unwrap_or(0);
    if deadline_ms > 0 && now_ms > deadline_ms {
        wait_failed(lua, state, "_read_result", "_read_result_err", "timeout");
    } else {
        let Some(map) = &host_services.line_buffers else {
            return false;
        };
        let key = line_buffer_key(&host_services.plugin_id, &port);
        let mut map_lock = map.lock();
        let Some(buffer) = map_lock.get_mut(&key) else {
            return false;
        };
        let Some(line) = buffer.next_line() else {
            return false;
        };
        wait_hit(lua, state, "_read_result", "_read_result_err", &line);
    }
    true
}

/// `expect` 等待：超时写失败结果，否则消费行直到命中。
fn expect_is_due(
    lua: &Lua,
    state: &Table,
    op: &Table,
    now_ms: u64,
    host_services: &LuaHostServices,
) -> bool {
    let port: String = op.get(YIELD_PORT).unwrap_or_default();
    let pattern: String = op.get("pattern").unwrap_or_default();
    let deadline_ms: u64 = op.get(YIELD_DEADLINE_MS).unwrap_or(0);
    if deadline_ms > 0 && now_ms > deadline_ms {
        wait_failed(lua, state, "_expect_result", "_expect_err", "timeout");
    } else {
        let Some(map) = &host_services.line_buffers else {
            return false;
        };
        let key = line_buffer_key(&host_services.plugin_id, &port);
        let mut map_lock = map.lock();
        let Some(buffer) = map_lock.get_mut(&key) else {
            return false;
        };
        // 逐行消费到命中为止：不匹配的行属于本次 expect 的无关输出
        let mut matched: Option<String> = None;
        while let Some(line) = buffer.next_line() {
            if match_pat(&line, &pattern) {
                matched = Some(line);
                break;
            }
        }
        let Some(line) = matched else {
            return false;
        };
        wait_hit(lua, state, "_expect_result", "_expect_err", &line);
    }
    true
}

/// `write_line_and_expect` 等待：超时先判，再扫描一批候选行匹配多组 pattern。
///
/// 未命中的候选行属于本次 expect 的无关输出，扫描后必须消费；否则 64 行以上的
/// 噪声会被反复回灌并永久挡住后续 ACK。命中 return 时，只保留命中行之后尚未
/// 检查的尾部。
fn write_line_and_expect_is_due(
    lua: &Lua,
    state: &Table,
    op: &Table,
    now_ms: u64,
    host_services: &LuaHostServices,
) -> bool {
    let port: String = op.get(YIELD_PORT).unwrap_or_default();
    let deadline_ms: u64 = op.get(YIELD_DEADLINE_MS).unwrap_or(0);
    if deadline_ms > 0 && now_ms > deadline_ms {
        wait_failed(lua, state, "_expect_result", "_expect_err", "timeout");
        return true;
    }

    let Some(map) = &host_services.line_buffers else {
        return false;
    };
    let key = line_buffer_key(&host_services.plugin_id, &port);

    // 在锁内只收集行，释放锁后再做 Lua 匹配（避免死锁）
    let Some(lines) = drain_expect_candidates(map, &key) else {
        return false;
    };

    let (matched, matched_through) = scan_expect_patterns(state, op, &lines, now_ms);
    {
        let mut map_lock = map.lock();
        if let Some(buffer) = map_lock.get_mut(&key) {
            buffer.finish_expect_scan(lines, matched_through);
        }
    }

    let Some((name, line)) = matched else {
        return false;
    };
    write_expect_result(lua, state, &name, &line);
    true
}

/// 一次性取出本批候选行；该 key 没有缓冲区时返回 None（本帧继续等待）。
fn drain_expect_candidates(map: &LineBufferMap, key: &str) -> Option<Vec<String>> {
    let mut map_lock = map.lock();
    let buffer = map_lock.get_mut(key)?;
    let mut buf = Vec::new();
    while let Some(line) = buffer.next_line() {
        buf.push(line);
        // 最多取 64 行避免无限循环
        if buf.len() >= 64 {
            break;
        }
    }
    Some(buf)
}

/// 在候选行上按声明顺序匹配 patterns。
/// 返回 `(命中的 name/line, 已检查到的位置)`；两者总是同时为 Some 或同时为 None。
/// `action = "continue"` 的命中不算结果，只刷新状态文本与超时。
fn scan_expect_patterns(
    state: &Table,
    op: &Table,
    lines: &[String],
    now_ms: u64,
) -> (Option<(String, String)>, Option<usize>) {
    let patterns: Option<Table> = op.get("patterns").ok();
    let mut matched = None;
    let mut matched_through = None;
    for (i, line) in lines.iter().enumerate() {
        if let Some(pts) = &patterns {
            for pair in pts.pairs::<Value, Table>().flatten() {
                let p: Table = pair.1;
                let pat: String = p.get(EXPECT_PATTERN).unwrap_or_default();
                let action: String = p.get(EXPECT_ACTION).unwrap_or_else(|_| "return".to_owned());
                let pname: String = p.get("name").unwrap_or_default();
                if match_pat(line, &pat) {
                    if action == "continue" {
                        let _ = state.set("status", format!("设备忙: {pname}: {line}"));
                        if op
                            .get::<bool>(YIELD_CONTINUE_RESETS_TIMEOUT)
                            .unwrap_or(false)
                        {
                            let timeout_ms: u64 = op.get(YIELD_TIMEOUT_MS).unwrap_or(0);
                            if timeout_ms > 0 {
                                let _ =
                                    op.set(YIELD_DEADLINE_MS, now_ms.saturating_add(timeout_ms));
                            }
                        }
                        break;
                    }
                    matched = Some((p.get::<String>("name").unwrap_or_default(), line.clone()));
                    matched_through = Some(i + 1);
                    break;
                }
            }
        }
        if matched.is_some() {
            break;
        }
    }
    (matched, matched_through)
}

/// 把 expect 命中结果写成 `{name, line, elapsed_ms}` 表放进 `_expect_result`。
fn write_expect_result(lua: &Lua, state: &Table, name: &str, line: &str) {
    // 结果表建不出来时退回 nil：一次分配失败不该弄崩整条调度
    let result = lua.create_table().ok();
    if let Some(r) = &result {
        let _ = r.set("name", name);
        let _ = r.set("line", line);
        let _ = r.set("elapsed_ms", 0_u64);
    }
    let _ = state.set(
        "_expect_result",
        result.map(Value::Table).unwrap_or(Value::Nil),
    );
}

/// 逐个恢复 ready coroutine；每帧最多恢复 `MAX_TASK_RESUMES_PER_TICK` 个，
/// 取不到 state / thread 的 task 不计数（与原实现一致）。
fn resume_ready_tasks(
    lua: &Lua,
    bus: &DataBus,
    config: &LuaRunConfig,
    tasks: &Table,
    ready_ids: &[String],
) {
    let mut resume_count = 0usize;

    for id in ready_ids {
        if resume_count >= MAX_TASK_RESUMES_PER_TICK {
            break;
        }

        let state: Table = match tasks.get(id.as_str()) {
            Ok(s) => s,
            Err(_) => continue,
        };

        let thread: Thread = match state.get("thread") {
            Ok(t) => t,
            Err(_) => continue,
        };

        // 清除 yield_op 标记
        let _ = state.set(TASK_YIELD_OP, Value::Nil);

        // 设置当前 task id，供 read_line 等函数使用
        let _ = lua.globals().set(CURRENT_TASK_ID, id.as_str());

        // resume coroutine
        resume_task_coroutine(lua, bus, config, &state, &thread, id);

        resume_count += 1;
    }
}

/// 恢复单个 coroutine：yield 出去不改状态，结束或报错都标记完成。
fn resume_task_coroutine(
    lua: &Lua,
    bus: &DataBus,
    config: &LuaRunConfig,
    state: &Table,
    thread: &Thread,
    id: &str,
) {
    match thread.resume::<Value>(()) {
        Ok(_values) => {
            // coroutine 可能 yield 了或返回了，检查状态
            match thread.status() {
                mlua::ThreadStatus::Resumable => {
                    // coroutine yielded，yield_op 已在 Lua 侧设置
                }
                _ => {
                    // Finished 或 Error — 标记完成
                    let _ = state.set(TASK_FINISHED, true);
                }
            }
        }
        Err(e) => {
            // CoroutineUnresumable — 记录错误并标记完成
            let _ = state.set(TASK_FINISHED, true);
            let _ = state.set("last_error", lua.create_string(e.to_string()).ok());
            bus.publish(Event::system_log(
                LogLevel::Error,
                &config.source,
                format!("任务 '{id}' 失败：{e}"),
            ));
        }
    }
}
