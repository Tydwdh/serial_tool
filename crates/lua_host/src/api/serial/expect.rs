//! 串口等待响应：`expect` / `expect_from` / `request` / `read_line` / `write_line_and_expect`。
//!
//! 每种等待有两半：Rust 侧内部方法（`__*_inner` / `__*_begin` / `__*_finish`）负责解析参数、
//! 阻塞轮询或在 `ctx.task` 协程里挂 yield op；Lua 侧 wrapper（`install_serial_blocking_wrappers`）
//! 只决定"立即返回 / yield 后取结果"。同一模式串在阻塞路径与 yield 路径是不同的匹配点，
//! 改动必须同时覆盖两处。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use mlua::{Lua, Table, Value};
use tool_databus::{DataBus, Subscription, TopicFilter};
use tool_transport::{TransportManager, serial_topics};

use crate::globals::{
    EXPECT_ACTION, EXPECT_ACTION_RETURN, EXPECT_PATTERN, YIELD_CONTINUE_RESETS_TIMEOUT,
    YIELD_DEADLINE_MS, YIELD_EXPECT, YIELD_KIND, YIELD_PORT, YIELD_READ_LINE, YIELD_TIMEOUT_MS,
    YIELD_WRITE_LINE_AND_EXPECT,
};
use crate::host_services::{LineBufferMap, LuaHostServices, line_buffer_key};

use super::{
    attach_yield_op, current_task_id, match_pat, require_task_id, task_state, with_newline,
};

/// 端口名大小写不敏感比较（Windows 串口号 `com3` / `COM3` 视为同一端口）。
fn same_port(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// 事件是否来自指定端口。metadata 里没有 `port` 时按空串比较。
fn event_matches_port(event: &tool_core::Event, port: &str) -> bool {
    let event_port = event
        .metadata
        .get("port")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    same_port(event_port, port)
}

/// 超时轮询串口事件直到匹配成功或超时。
/// 返回 `Some(text)` 匹配成功，`None` 表示超时/停止/断开。
fn poll_until_match(
    subscription: &Subscription,
    stop_flag: &Option<Arc<AtomicBool>>,
    deadline: Instant,
    mut match_fn: impl FnMut(&tool_core::Event) -> Option<String>,
) -> Option<String> {
    loop {
        if let Some(stop) = stop_flag
            && stop.load(Ordering::Relaxed)
        {
            return None;
        }
        let now = Instant::now();
        if now >= deadline {
            return None;
        }
        let remaining = deadline
            .saturating_duration_since(now)
            .min(Duration::from_millis(50));
        match subscription.recv_timeout(remaining) {
            Ok(event) => {
                if let Some(result) = match_fn(&event) {
                    return Some(result);
                }
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                return None;
            }
        }
    }
}

/// 阻塞轮询的结果转成 Lua 值：命中给字符串，超时/停止给 nil。
fn polled_text_value(lua: &Lua, text: Option<String>) -> mlua::Result<Value> {
    match text {
        Some(text) => Ok(Value::String(lua.create_string(&text)?)),
        None => Ok(Value::Nil),
    }
}

/// 在任务上下文为 expect/request 构造 yield_op，写入 task state 后返回该 op。
fn make_expect_yield_op(
    lua: &Lua,
    port: &str,
    pattern: &str,
    timeout_ms: u64,
) -> mlua::Result<Value> {
    let task_id = require_task_id(lua, "expect/request")?;
    let op = lua.create_table()?;
    op.set(YIELD_KIND, YIELD_EXPECT)?;
    op.set(YIELD_PORT, port)?;
    op.set("pattern", pattern)?;
    // 标记为需要 coroutine.yield 的 op，供 Lua wrapper 识别。
    op.set("__yield", true)?;
    op.set(YIELD_TIMEOUT_MS, timeout_ms)?;
    op.set(
        YIELD_DEADLINE_MS,
        tool_core::now_timestamp_ms() + timeout_ms,
    )?;
    attach_yield_op(lua, &task_id, &op)?;
    Ok(Value::Table(op))
}

/// 不带端口的 expect：解析当前唯一打开的串口作为端口。
fn make_expect_yield_op_with_port(
    lua: &Lua,
    transport: &TransportManager,
    pattern: &str,
    timeout_ms: u64,
) -> mlua::Result<Value> {
    let open = transport.open_ports();
    let port = if open.len() == 1 {
        open[0].clone()
    } else {
        String::new()
    };
    make_expect_yield_op(lua, &port, pattern, timeout_ms)
}

/// ── 等待响应 ──：`__expect_from_inner` / `__expect_inner` / `__request_inner`
/// 三个内部实现，加上任务恢复后取结果的 `__expect_finish`。
/// 对外的 `expect` / `expect_from` / `request` 由 `install_serial_blocking_wrappers`
/// 的 Lua wrapper 包装这几个内部方法得到。
pub(super) fn register_expect_apis(
    lua: &Lua,
    serial: &Table,
    bus: &DataBus,
    transport: &TransportManager,
    host_services: &LuaHostServices,
) -> mlua::Result<()> {
    register_expect_from(lua, serial, bus, transport, host_services)?;
    register_expect(lua, serial, bus, transport, host_services)?;
    register_request(lua, serial, bus, transport, host_services)?;
    register_expect_finish(lua, serial)?;
    Ok(())
}

/// ctx.serial.expect_from(port, pattern, timeout_ms) — 端口级 API
/// 任务上下文（CURRENT_TASK_ID 非空）→ 协程 yield；顶层/测试上下文 → 阻塞轮询。
fn register_expect_from(
    lua: &Lua,
    serial: &Table,
    bus: &DataBus,
    transport: &TransportManager,
    host_services: &LuaHostServices,
) -> mlua::Result<()> {
    let bus = bus.clone();
    let stop = host_services.stop_flag.clone();
    let transport = transport.clone();
    serial.set(
        "__expect_from_inner",
        lua.create_function(
            move |lua, (port, pattern, timeout_ms): (String, String, Option<u64>)| {
                let port = transport.canonical_open_port_name(&port).unwrap_or(port);
                let timeout_ms = timeout_ms.unwrap_or(1_000);
                if !current_task_id(lua).is_empty() {
                    // 任务上下文：yield，交由 process_tasks 消费行缓冲区。
                    return make_expect_yield_op(lua, &port, &pattern, timeout_ms);
                }
                let subscription = bus.subscribe(TopicFilter::exact(serial_topics::SERIAL_RX));
                let deadline = Instant::now() + Duration::from_millis(timeout_ms);
                let result = poll_until_match(&subscription, &stop, deadline, |event| {
                    if !event_matches_port(event, &port) {
                        return None;
                    }
                    let text = event.payload.text_lossy();
                    if match_pat(&text, &pattern) {
                        Some(text)
                    } else {
                        None
                    }
                });
                polled_text_value(lua, result)
            },
        )?,
    )?;
    Ok(())
}

/// ctx.serial.expect(pattern, timeout_ms) — 只允许单端口；多串口打开时拒绝。
fn register_expect(
    lua: &Lua,
    serial: &Table,
    bus: &DataBus,
    transport: &TransportManager,
    host_services: &LuaHostServices,
) -> mlua::Result<()> {
    let bus = bus.clone();
    let transport = transport.clone();
    let stop = host_services.stop_flag.clone();
    serial.set(
        "__expect_inner",
        lua.create_function(move |lua, (pattern, timeout_ms): (String, Option<u64>)| {
            // 多串口打开时拒绝不带端口的 expect，避免匹配错误端口
            let open_ports = transport.open_ports();
            if open_ports.len() > 1 {
                return Err(mlua::Error::RuntimeError(
                    "多个串口已打开，请使用 ctx.serial.expect_from(port, pattern) 或 ctx.serial.request()".into(),
                ));
            }
            let timeout_ms = timeout_ms.unwrap_or(1_000);
            if !current_task_id(lua).is_empty() {
                // 任务上下文：yield。
                return make_expect_yield_op_with_port(lua, &transport, &pattern, timeout_ms);
            }
            let subscription = bus.subscribe(TopicFilter::exact(serial_topics::SERIAL_RX));
            let deadline = Instant::now() + Duration::from_millis(timeout_ms);
            let result = poll_until_match(&subscription, &stop, deadline, |event| {
                let text = event.payload.text_lossy();
                if match_pat(&text, &pattern) {
                    Some(text)
                } else {
                    None
                }
            });
            polled_text_value(lua, result)
        })?,
    )?;
    Ok(())
}

/// ctx.serial.request({ port, tx, expect, timeout_ms })
/// 正确顺序：先注册 subscriber，再发送，再匹配响应（避免竞态）。
fn register_request(
    lua: &Lua,
    serial: &Table,
    bus: &DataBus,
    transport: &TransportManager,
    host_services: &LuaHostServices,
) -> mlua::Result<()> {
    let bus = bus.clone();
    let transport = transport.clone();
    let stop = host_services.stop_flag.clone();
    serial.set(
        "__request_inner",
        lua.create_function(move |lua, opts: Table| {
            let port: String = opts.get("port")?;
            let tx: String = opts.get("tx")?;
            let expect: String = opts.get("expect")?;
            let timeout_ms: u64 = opts.get("timeout_ms").unwrap_or(1_000);
            if !current_task_id(lua).is_empty() {
                // 任务上下文：yield。先发送再进入等待。
                transport
                    .send_text_to(&port, &tx)
                    .map_err(mlua::Error::external)?;
                return make_expect_yield_op(lua, &port, &expect, timeout_ms);
            }
            // 1. 先注册 subscriber
            let subscription = bus.subscribe(TopicFilter::exact(serial_topics::SERIAL_RX));
            let deadline = Instant::now() + Duration::from_millis(timeout_ms);
            // 2. 发送
            transport
                .send_text_to(&port, &tx)
                .map_err(mlua::Error::external)?;
            // 3. 匹配响应
            let result = poll_until_match(&subscription, &stop, deadline, |event| {
                if !event_matches_port(event, &port) {
                    return None;
                }
                let text = event.payload.text_lossy();
                if match_pat(&text, &expect) {
                    Some(text)
                } else {
                    None
                }
            });
            polled_text_value(lua, result)
        })?,
    )?;
    Ok(())
}

/// ctx.serial.__expect_finish — 任务上下文恢复后读取 expect/request 结果。
fn register_expect_finish(lua: &Lua, serial: &Table) -> mlua::Result<()> {
    serial.set(
        "__expect_finish",
        lua.create_function(move |lua, ()| {
            let task_id = current_task_id(lua);
            if task_id.is_empty() {
                return Err(mlua::Error::RuntimeError(
                    "ctx.serial.expect 必须在 ctx.task 协程内使用恢复路径".into(),
                ));
            }
            if let Some(state) = task_state(lua, &task_id)? {
                let matched: Option<String> = state.get("_expect_result").ok();
                let err: Option<String> = state.get("_expect_err").ok();
                let _ = state.set("_expect_result", Value::Nil);
                let _ = state.set("_expect_err", Value::Nil);
                if let Some(text) = matched {
                    return Ok(Value::String(lua.create_string(&text)?));
                }
                if err.as_deref() == Some("cancelled") {
                    return Ok(Value::Nil);
                }
                // 超时或其它：返回 nil
                return Ok(Value::Nil);
            }
            Ok(Value::Nil)
        })?,
    )?;
    Ok(())
}

/// ── read_line ──：`__read_line_begin`（命中缓冲直接返回，否则挂 yield op）
/// 与 `__read_line_finish`（恢复后读结果）。
pub(super) fn register_read_line_apis(
    lua: &Lua,
    serial: &Table,
    transport: &TransportManager,
    host_services: &LuaHostServices,
) -> mlua::Result<()> {
    register_read_line_begin(lua, serial, transport, host_services)?;
    register_read_line_finish(lua, serial)?;
    Ok(())
}

/// `read_line` 的 begin 半边：先查缓冲，命中包 `__ready`，否则返回 yield op。
fn register_read_line_begin(
    lua: &Lua,
    serial: &Table,
    transport: &TransportManager,
    host_services: &LuaHostServices,
) -> mlua::Result<()> {
    let lb_read = host_services.line_buffers.clone();
    let pid_read = host_services.plugin_id.clone();
    let transport_read = transport.clone();
    serial.set(
        "__read_line_begin",
        lua.create_function(move |lua, (port, opts): (String, Table)| {
            let port = transport_read
                .canonical_open_port_name(&port)
                .unwrap_or(port);
            let timeout_ms: u64 = opts.get("timeout_ms").unwrap_or(5_000);
            let delimiter: String = opts.get("delimiter").unwrap_or_else(|_| "\n".to_owned());
            if delimiter != "\n" {
                return Err(mlua::Error::RuntimeError(
                    "v0.3 只支持 delimiter=\"\\n\"".into(),
                ));
            }

            // 先检查行缓冲区是否已有数据
            let key = line_buffer_key(&pid_read, &port);
            if let Some(map) = &lb_read
                && let Some(line) = map.lock().get_mut(&key).and_then(|b| b.next_line())
            {
                let result = lua.create_table()?;
                result.set("line", lua.create_string(&line)?)?;
                result.set("err", Value::Nil)?;
                let ready = lua.create_table()?;
                ready.set("__ready", true)?;
                ready.set("value", result)?;
                return Ok(Value::Table(ready));
            }

            // 无数据，返回 yield op，由 Lua wrapper 执行 coroutine.yield。
            let task_id = require_task_id(lua, "read_line")?;

            let op = lua.create_table()?;
            op.set(YIELD_KIND, YIELD_READ_LINE)?;
            op.set(YIELD_PORT, port)?;
            op.set("delimiter", delimiter)?;
            op.set(YIELD_TIMEOUT_MS, timeout_ms)?;
            op.set(
                YIELD_DEADLINE_MS,
                tool_core::now_timestamp_ms() + timeout_ms,
            )?;
            attach_yield_op(lua, &task_id, &op)?;

            Ok(Value::Table(op))
        })?,
    )?;
    Ok(())
}

/// `read_line` 的 finish 半边：恢复后从 state 读 `{ line, err }`，缺省为 timeout。
fn register_read_line_finish(lua: &Lua, serial: &Table) -> mlua::Result<()> {
    serial.set(
        "__read_line_finish",
        lua.create_function(move |lua, ()| {
            let task_id = require_task_id(lua, "read_line")?;
            // 恢复后，从 state 中读取结果。返回 table { line = ..., err = ... }
            if let Some(state) = task_state(lua, &task_id)? {
                let line: Option<String> = state.get("_read_result").ok();
                let err: Option<String> = state.get("_read_result_err").ok();
                let _ = state.set("_read_result", Value::Nil);
                let _ = state.set("_read_result_err", Value::Nil);
                let result = lua.create_table()?;
                if let Some(l) = line {
                    result.set("line", lua.create_string(&l)?)?;
                    result.set("err", Value::Nil)?;
                    return Ok(Value::Table(result));
                }
                if let Some(e) = err {
                    result.set("line", Value::Nil)?;
                    result.set("err", lua.create_string(&e)?)?;
                    return Ok(Value::Table(result));
                }
            }
            // 默认：超时
            let result = lua.create_table()?;
            result.set("line", Value::Nil)?;
            result.set("err", lua.create_string("timeout")?)?;
            Ok(Value::Table(result))
        })?,
    )?;
    Ok(())
}

/// ── write_line_and_expect ──：`__write_line_and_expect_begin`（发送 + 立即匹配，
/// 未命中则挂 yield op）与 `__write_line_and_expect_finish`（恢复后读结果）。
pub(super) fn register_write_line_and_expect_apis(
    lua: &Lua,
    serial: &Table,
    transport: &TransportManager,
    host_services: &LuaHostServices,
) -> mlua::Result<()> {
    register_write_line_and_expect_begin(lua, serial, transport, host_services)?;
    register_write_line_and_expect_finish(lua, serial)?;
    Ok(())
}

/// `write_line_and_expect` 的 begin 半边：清缓冲 → 发送 → 立即匹配 → 否则挂 yield op。
fn register_write_line_and_expect_begin(
    lua: &Lua,
    serial: &Table,
    transport: &TransportManager,
    host_services: &LuaHostServices,
) -> mlua::Result<()> {
    let lb_expect = host_services.line_buffers.clone();
    let pid_expect = host_services.plugin_id.clone();
    let transport_expect = transport.clone();
    serial.set(
        "__write_line_and_expect_begin",
        lua.create_function(move |lua, (port, line, opts): (String, String, Table)| {
            let port = transport_expect
                .canonical_open_port_name(&port)
                .unwrap_or(port);
            let timeout_ms: u64 = opts.get("timeout_ms").unwrap_or(300_000);
            let continue_resets_timeout: bool =
                opts.get("continue_resets_timeout").unwrap_or(false);
            let delimiter: String = opts.get("delimiter").unwrap_or_else(|_| "\n".to_owned());
            if delimiter != "\n" {
                return Err(mlua::Error::RuntimeError(
                    "v0.3 只支持 delimiter=\"\\n\"".into(),
                ));
            }
            let patterns: Table = opts
                .get("patterns")
                .unwrap_or_else(|_| default_expect_patterns(lua));

            // 发送前清空旧缓冲，避免 stale ok/error 误匹配当前命令
            let flush_before: bool = opts.get("flush_before_send").unwrap_or(true);
            let key = line_buffer_key(&pid_expect, &port);
            if flush_before && let Some(map) = &lb_expect {
                map.lock().remove(&key);
            }

            // 发送
            let text = with_newline(line);
            transport_expect
                .send_text_to(&port, &text)
                .map_err(mlua::Error::external)?;

            // 先检查缓冲区是否有立即匹配
            if let Some(map) = &lb_expect
                && let Some(ready) = scan_immediate_expect(lua, map, &key, &patterns)?
            {
                return Ok(ready);
            }

            // 无匹配，返回 yield op，由 Lua wrapper 执行 coroutine.yield。
            let yield_data = write_expect_yield_op(
                lua,
                &port,
                patterns,
                timeout_ms,
                continue_resets_timeout,
                &delimiter,
            )?;
            Ok(Value::Table(yield_data))
        })?,
    )?;
    Ok(())
}

/// 构造 `write_line_and_expect` 的 yield op 并挂到当前任务 state 上。
fn write_expect_yield_op(
    lua: &Lua,
    port: &str,
    patterns: Table,
    timeout_ms: u64,
    continue_resets_timeout: bool,
    delimiter: &str,
) -> mlua::Result<Table> {
    let task_id = require_task_id(lua, "write_line_and_expect")?;

    // 构造 yield_op（包含 deadline_ms 供 process_tasks 判断超时）
    let yield_data = lua.create_table()?;
    yield_data.set(YIELD_KIND, YIELD_WRITE_LINE_AND_EXPECT)?;
    yield_data.set(YIELD_PORT, port)?;
    yield_data.set("delimiter", delimiter)?;
    yield_data.set(YIELD_TIMEOUT_MS, timeout_ms)?;
    yield_data.set(YIELD_CONTINUE_RESETS_TIMEOUT, continue_resets_timeout)?;
    yield_data.set(
        YIELD_DEADLINE_MS,
        tool_core::now_timestamp_ms() + timeout_ms,
    )?;
    let _ = yield_data.set("patterns", patterns);

    attach_yield_op(lua, &task_id, &yield_data)?;
    Ok(yield_data)
}

/// `write_line_and_expect` 的 finish 半边：恢复后返回 `{ result = {name,line,elapsed_ms}, err }`。
fn register_write_line_and_expect_finish(lua: &Lua, serial: &Table) -> mlua::Result<()> {
    serial.set(
        "__write_line_and_expect_finish",
        lua.create_function(move |lua, ()| {
            let task_id = require_task_id(lua, "write_line_and_expect")?;
            // 恢复后读取结果。返回 table { result = {name,line,elapsed_ms}, err = ... }
            if let Some(state) = task_state(lua, &task_id)? {
                let matched: Option<Table> = state.get("_expect_result").ok();
                let err: Option<String> = state.get("_expect_err").ok();
                let _ = state.set("_expect_result", Value::Nil);
                let _ = state.set("_expect_err", Value::Nil);
                let wrapper = lua.create_table()?;
                if let Some(t) = matched {
                    wrapper.set("result", t)?;
                    wrapper.set("err", Value::Nil)?;
                    return Ok(Value::Table(wrapper));
                }
                if let Some(e) = err {
                    wrapper.set("result", Value::Nil)?;
                    wrapper.set("err", lua.create_string(&e)?)?;
                    return Ok(Value::Table(wrapper));
                }
            }
            let wrapper = lua.create_table()?;
            wrapper.set("result", Value::Nil)?;
            wrapper.set("err", lua.create_string("timeout")?)?;
            Ok(Value::Table(wrapper))
        })?,
    )?;
    Ok(())
}

/// 构建默认 expect pattern 表：`^ok` 命中即 return。
///
/// 建表失败只记日志并退化为一个可用的表，不向 Lua 侧抛错。
fn default_expect_patterns(lua: &Lua) -> Table {
    let t = match lua.create_table() {
        Ok(t) => t,
        Err(e) => {
            log::error!("serial expect create_table failed: {e}");
            return lua.globals();
        }
    };
    let entry = match lua.create_table() {
        Ok(e) => e,
        Err(e) => {
            log::error!("serial expect entry create_table failed: {e}");
            return t;
        }
    };
    let _ = entry.set(EXPECT_PATTERN, "^ok").map_err(|e| {
        log::error!("entry.set EXPECT_PATTERN failed: {e}");
    });
    let _ = entry.set(EXPECT_ACTION, EXPECT_ACTION_RETURN).map_err(|e| {
        log::error!("entry.set EXPECT_ACTION failed: {e}");
    });
    let _ = t.set(1, entry).map_err(|e| {
        log::error!("t.set entry failed: {e}");
    });
    t
}

/// 发送后先扫一遍该端口的行缓冲区做立即匹配，命中则返回 `__ready` 包装
/// （Lua wrapper 据此跳过 `coroutine.yield`），没有命中返回 `None`。
///
/// `patterns` 只借用：未命中时同一个模式表还要挂到 yield op 上继续等。
fn scan_immediate_expect(
    lua: &Lua,
    buffers: &LineBufferMap,
    key: &str,
    patterns: &Table,
) -> mlua::Result<Option<Value>> {
    let mut map_lock = buffers.lock();
    let Some(buffer) = map_lock.get_mut(key) else {
        return Ok(None);
    };

    // drain 出最多 64 行做立即匹配。未命中行会被消费，避免同一批
    // 噪声被反复检查并挡住后续真正的 ok/ack。
    let mut candidates: Vec<String> = Vec::new();
    while let Some(candidate) = buffer.next_line() {
        candidates.push(candidate);
        if candidates.len() >= 64 {
            break;
        }
    }
    let mut matched: Option<(Table, String)> = None;
    let mut matched_through = None;
    for (i, candidate) in candidates.iter().enumerate() {
        for pair in patterns.pairs::<Value, Table>().flatten() {
            let p: Table = pair.1;
            let pat: String = p.get(EXPECT_PATTERN).unwrap_or_default();
            let action: String = p.get(EXPECT_ACTION).unwrap_or_else(|_| "return".to_owned());
            if !match_pat(candidate, &pat) {
                continue;
            }
            if action == "continue" {
                // 更新 task status 让用户看到设备忙碌
                let tid = current_task_id(lua);
                if !tid.is_empty()
                    && let Some(s) = task_state(lua, &tid)?
                {
                    let pname: String = p.get("name").unwrap_or_default();
                    let _ = s.set("status", format!("设备忙: {pname}: {candidate}"));
                }
                break;
            }
            matched = Some((p, candidate.clone()));
            matched_through = Some(i + 1);
            break;
        }
        if matched.is_some() {
            break;
        }
    }
    buffer.finish_expect_scan(candidates, matched_through);

    let Some((p, candidate)) = matched else {
        return Ok(None);
    };
    let result = lua.create_table()?;
    result.set("name", p.get::<String>("name").unwrap_or_default())?;
    result.set("line", candidate)?;
    result.set("elapsed_ms", 0_u64)?;
    let wrapper = lua.create_table()?;
    wrapper.set("result", result)?;
    wrapper.set("err", Value::Nil)?;
    let ready = lua.create_table()?;
    ready.set("__ready", true)?;
    ready.set("value", wrapper)?;
    Ok(Some(Value::Table(ready)))
}

/// 最后一组注册：用 Lua wrapper 覆盖上面注册的内部方法，对外给出可 yield 的
/// `expect` / `expect_from` / `request` / `read_line` / `write_line_and_expect`。
pub(super) fn install_serial_blocking_wrappers(lua: &Lua, serial: &Table) -> mlua::Result<()> {
    let install: mlua::Function = lua
        .load(
            r#"
return function(serial)
    serial.read_line = function(port, opts)
        local op = serial.__read_line_begin(port, opts or {})
        if op and op.__ready then
            return op.value
        end
        coroutine.yield(op)
        return serial.__read_line_finish()
    end

    serial.write_line_and_expect = function(port, line, opts)
        local op = serial.__write_line_and_expect_begin(port, line, opts or {})
        if op and op.__ready then
            return op.value
        end
        coroutine.yield(op)
        return serial.__write_line_and_expect_finish()
    end

    -- expect / expect_from / request 的任务上下文路径：返回值可能是结果，
    -- 也可能是一个带 __yield 标记的 op。若是 op 则 yield 然后取最终结果。
    local function handle_expect(result)
        if type(result) == "table" and result.__yield then
            coroutine.yield(result)
            return serial.__expect_finish()
        end
        return result
    end

    serial.expect_from = function(port, pattern, timeout_ms)
        return handle_expect(serial.__expect_from_inner(port, pattern, timeout_ms))
    end
    serial.expect = function(pattern, timeout_ms)
        return handle_expect(serial.__expect_inner(pattern, timeout_ms))
    end
    serial.request = function(opts)
        return handle_expect(serial.__request_inner(opts))
    end
end
"#,
        )
        .set_name("serial-blocking-wrappers")
        .eval()?;
    install.call::<()>(serial.clone())
}
