//! `ctx.bus.*` — 总线 API（publish / history / wait / subscribe / on / off）。
//!
//! 本文件按能力拆注册函数：发布（保留前缀拦截）、历史快照、等待（阻塞轮询）、回调注册。
//! 所有子入口都只是往同一张 `ctx.bus` 表里挂方法，`create_bus_api` 负责装配顺序与返回。

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use mlua::{Function, Lua, Table, Value};
use serde_json::json;

use tool_core::{Direction, Event};
use tool_databus::{DataBus, TopicFilter};

use crate::convert::{
    direction_to_lua_str, event_to_lua_table, json_to_lua_value, lua_value_to_payload,
    payload_to_json,
};

pub(crate) fn create_bus_api(
    lua: &Lua,
    bus: DataBus,
    source: String,
    stop_flag: Option<Arc<AtomicBool>>,
) -> mlua::Result<Table> {
    let table = lua.create_table()?;

    register_publish_api(lua, &table, &bus, &source)?;
    register_history_api(lua, &table, &bus)?;
    register_wait_apis(lua, &table, &bus, &stop_flag)?;
    register_callback_apis(lua, &table)?;

    Ok(table)
}

/// `publish`：阻止插件通过裸 bus 发布保留前缀，应使用 `ctx.ui.*` / `ctx.serial.*`。
fn register_publish_api(lua: &Lua, table: &Table, bus: &DataBus, source: &str) -> mlua::Result<()> {
    let publish_bus = bus.clone();
    let source = source.to_owned();

    table.set(
        "publish",
        lua.create_function(move |_lua, (topic, payload): (String, Value)| {
            // 阻止插件通过裸 bus 发布保留前缀，应使用 ctx.ui.* / ctx.serial.*
            if topic.starts_with("ui.")
                || topic.starts_with("transport.")
                || topic.starts_with("log.")
                || topic.starts_with("plugin.")
            {
                return Err(mlua::Error::RuntimeError(format!(
                    "bus.publish: topic '{topic}' 是保留前缀，请使用 ctx.ui.* / ctx.serial.* 等专用 API"
                )));
            }
            let payload = lua_value_to_payload(payload)?;

            publish_bus.publish(Event::new(
                topic,
                source.clone(),
                Direction::Internal,
                payload,
            ));

            Ok(())
        })?,
    )?;

    Ok(())
}

/// `history`：最近 100 条事件的可选 topic 前缀过滤快照。
fn register_history_api(lua: &Lua, table: &Table, bus: &DataBus) -> mlua::Result<()> {
    let history_bus = bus.clone();

    table.set(
        "history",
        lua.create_function(move |lua, topic_prefix: Option<String>| {
            let events = history_bus
                .history()
                .into_iter()
                .filter(|event| {
                    topic_prefix
                        .as_ref()
                        .is_none_or(|prefix| event.topic.starts_with(prefix))
                })
                .rev()
                .take(100)
                .map(|event| {
                    json!({
                        "id": event.id,
                        "timestamp_ms": event.timestamp_ms,
                        "topic": event.topic,
                        "source": event.source,
                        "direction": direction_to_lua_str(event.direction),
                        "payload": payload_to_json(event.payload),
                    })
                })
                .collect::<Vec<_>>();

            json_to_lua_value(lua, &serde_json::Value::Array(events))
        })?,
    )?;

    Ok(())
}

/// `wait` / `subscribe`：都是阻塞轮询，只是 topic 过滤一个是精确、一个是前缀。
fn register_wait_apis(
    lua: &Lua,
    table: &Table,
    bus: &DataBus,
    stop_flag: &Option<Arc<AtomicBool>>,
) -> mlua::Result<()> {
    let wait_bus = bus.clone();
    let wait_stop = stop_flag.clone();

    table.set(
        "wait",
        lua.create_function(move |lua, (topic, timeout_ms): (String, Option<u64>)| {
            wait_for_event(
                lua,
                wait_bus.clone(),
                TopicFilter::exact(topic),
                timeout_ms,
                wait_stop.clone(),
            )
        })?,
    )?;

    let subscribe_bus = bus.clone();
    let sub_stop = stop_flag.clone();

    table.set(
        "subscribe",
        lua.create_function(
            move |lua, (topic_prefix, timeout_ms): (String, Option<u64>)| {
                wait_for_event(
                    lua,
                    subscribe_bus.clone(),
                    TopicFilter::prefix(topic_prefix),
                    timeout_ms,
                    sub_stop.clone(),
                )
            },
        )?,
    )?;

    Ok(())
}

/// `on` / `off`：写入/清除 `__plugin_callbacks`，实际分发在事件循环。
fn register_callback_apis(lua: &Lua, table: &Table) -> mlua::Result<()> {
    table.set(
        "on",
        lua.create_function(move |lua, (topic, callback): (String, Function)| {
            let callbacks: Table = lua.globals().get(crate::globals::PLUGIN_CALLBACKS)?;
            callbacks.set(topic, callback)?;
            Ok(())
        })?,
    )?;

    table.set(
        "off",
        lua.create_function(move |lua, topic: String| {
            let callbacks: Table = lua.globals().get(crate::globals::PLUGIN_CALLBACKS)?;
            callbacks.set(topic, Value::Nil)?;
            Ok(())
        })?,
    )?;

    Ok(())
}

pub(crate) fn wait_for_event(
    lua: &Lua,
    bus: DataBus,
    filter: TopicFilter,
    timeout_ms: Option<u64>,
    stop_flag: Option<Arc<AtomicBool>>,
) -> mlua::Result<Value> {
    let subscription = bus.subscribe(filter);
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.unwrap_or(1_000));

    loop {
        if let Some(stop) = &stop_flag
            && stop.load(Ordering::Relaxed)
        {
            return Ok(Value::Nil);
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(Value::Nil);
        }
        let remaining = deadline
            .saturating_duration_since(now)
            .min(Duration::from_millis(50));
        match subscription.recv_timeout(remaining) {
            Ok(event) => {
                let table = lua.create_table()?;
                event_to_lua_table(lua, &table, &event)?;
                return Ok(Value::Table(table));
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return Ok(Value::Nil),
        }
    }
}
