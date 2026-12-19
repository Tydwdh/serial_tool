//! 端口关闭路径与关闭原因。
//!
//! 关闭有三条入口（异步 `close_port`、同步 `close_port_blocking`、设备失效
//! `reap_dead_ports`），它们共用一个 `ClosingHandle` 队列；`close_reason` 决定
//! UI 是否需要把这条 `transport.serial.closed` 当成失联报警。

use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering;
use std::thread::JoinHandle;
use std::time::Duration;
use tool_core::{Direction, Event, LogLevel, Payload};

use crate::error::{TransportError, TransportResult};
#[cfg(test)]
use crate::manager::PortHandle;
use crate::manager::{TransportManager, port_is_dead};

/// 端口关闭的**原因**：这条 `transport.serial.closed` 是用户自己关的、设备被拔/链路
/// 失效带走的，还是首次连接就失败了。
///
/// 为什么要分开：UI 只该为设备失联报警并触发自动重连；首次连接失败不能进入重连循环。
/// 从前这条事件没有 `reason` 字段（payload 只有 `port`/`baud_rate`），`reap_dead_ports`
/// 又只发一条纯文本日志，于是"设备消失"在事件层根本区分不出来 —— 全仓也没有订阅者。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CloseReason {
    /// 用户点了关闭 / 程序退出。
    UserClose,
    /// 设备或链路失效（读失败、句柄失效、worker 意外退出）。
    DeviceLost,
    /// 网络模拟串口在首次握手完成前就连接失败（worker 退出，连接从未建立）。
    ConnectFailed,
}

impl CloseReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UserClose => "user_close",
            Self::DeviceLost => "device_lost",
            Self::ConnectFailed => "connect_failed",
        }
    }
}

/// `transport.serial.closed` 的结构化负载。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerialClosed {
    pub port: String,
    pub baud_rate: u32,
    pub reason: CloseReason,
}

/// 解析 `transport.serial.closed`；不是这条事件或负载不成形时给 `None`。
/// 形状只在这里定义一次，消费方（UI 事件订阅）不自己读 JSON 字段名。
pub fn serial_closed_from_event(event: &Event) -> Option<SerialClosed> {
    if event.topic != tool_core::topics::SERIAL_CLOSED {
        return None;
    }
    let Payload::Json(value) = &event.payload else {
        return None;
    };
    let port = value.get("port")?.as_str()?.to_owned();
    let baud_rate = value.get("baud_rate").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    let reason = match value.get("reason").and_then(|v| v.as_str()) {
        // 缺字段（老生产者）按用户关闭处理：不报警、不自动重连是更保守的一侧。
        Some("device_lost") => CloseReason::DeviceLost,
        Some("connect_failed") => CloseReason::ConnectFailed,
        _ => CloseReason::UserClose,
    };
    Some(SerialClosed {
        port,
        baud_rate,
        reason,
    })
}

pub(crate) struct ClosingHandle {
    pub(crate) port_name: String,
    baud_rate: u32,
    join: JoinHandle<()>,
    /// `Some` 表示这条句柄的 `closed` 事件还没发（由 `reap_closing` 发）；
    /// `None` 表示调用方已经自己发过了（`reap_dead_ports` 那条设备失效路径）。
    notify: Option<CloseReason>,
}

impl TransportManager {
    /// 清理已完成关闭的 worker 线程（join 并移除）。
    /// 节流：两次 reap 之间至少间隔 100ms，避免高频调用时反复加锁。
    pub(crate) fn reap_closing(&self) {
        const REAP_INTERVAL_MS: u64 = 100;
        let now_ms = tool_core::now_timestamp_ms();
        let last = self.last_reap_time.load(Ordering::Relaxed);
        if now_ms < last + REAP_INTERVAL_MS {
            return;
        }
        // CAS 更新 last_reap_time，失败说明其他线程已执行
        if self
            .last_reap_time
            .compare_exchange(last, now_ms, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
        {
            return;
        }

        let mut closing = self.closing.lock();
        let mut i = 0;
        while i < closing.len() {
            if closing[i].join.is_finished() {
                let h = closing.swap_remove(i);
                let _ = h.join.join();
                if let Some(reason) = h.notify {
                    self.publish_closed(&h.port_name, h.baud_rate, reason);
                }
                // swap_remove 把最后一个元素移到了 i，不递增 i
            } else {
                i += 1;
            }
        }
    }

    fn publish_closed(&self, port_name: &str, baud_rate: u32, reason: CloseReason) {
        let (level, text) = match reason {
            CloseReason::UserClose => (
                LogLevel::Info,
                format!("已关闭 {} @ {}", port_name, baud_rate),
            ),
            CloseReason::DeviceLost => (
                LogLevel::Error,
                format!("{port_name} @ {baud_rate} 已断开：设备或链路失效"),
            ),
            CloseReason::ConnectFailed => (
                LogLevel::Info,
                format!("{port_name} @ {baud_rate} 连接失败"),
            ),
        };
        self.bus
            .publish(Event::system_log(level, "transport.serial", text));
        self.bus.publish(Event::new(
            tool_core::topics::SERIAL_CLOSED,
            format!("serial:{port_name}"),
            Direction::Internal,
            Payload::Json(serde_json::json!({
                "port": port_name,
                "baud_rate": baud_rate,
                "reason": reason.as_str(),
            })),
        ));
    }

    // ── 关闭所有端口（同步，供 shutdown 使用）──
    pub fn close_serial(&self) {
        self.reap_closing();
        // 取出所有端口，设置 stop，移入 closing
        let names: Vec<String> = self.ports.lock().keys().cloned().collect();
        for name in names {
            self.close_port(&name);
        }
        // shutdown 路径：取出所有 closing handle，释放锁后再 join
        let handles = {
            let mut remaining = self.closing.lock();
            std::mem::take(&mut *remaining)
        };
        for h in handles {
            let _ = h.join.join();
            if let Some(reason) = h.notify {
                self.publish_closed(&h.port_name, h.baud_rate, reason);
            }
        }
    }

    // ── 关闭指定端口（异步：设 stop 并移入 closing，不 join）──
    pub fn close_port(&self, port_name: &str) {
        // 先从 ports 中取出 worker，释放锁后再操作 closing
        let closing_info = {
            let mut guard = self.ports.lock();
            let key = Self::resolve_open_port_name_locked(&guard, port_name)
                .unwrap_or_else(|| port_name.to_owned());
            guard.remove(&key).map(|mut worker| {
                let join = worker.request_stop();
                let port_name = worker.config.port_name.clone();
                let baud_rate = worker.config.baud_rate;
                (port_name, baud_rate, join)
            })
        };
        if let Some((port_name, baud_rate, Some(join))) = closing_info {
            // 不发 closing 中间态日志：紧接着会有 closed 日志（reap_closing 时），
            // 且状态栏已显示"已断开"，避免冗余。
            self.closing.lock().push(ClosingHandle {
                port_name,
                baud_rate,
                join,
                notify: Some(CloseReason::UserClose),
            });
        }
    }

    /// 同步关闭端口，等待 worker 线程完全退出。仅在重连等场景使用。
    /// 超时时将 JoinHandle 放入 closing 队列回收，避免线程泄漏。
    pub fn close_port_blocking(&self, port_name: &str, timeout: Duration) -> TransportResult<()> {
        let key = self
            .canonical_open_port_name(port_name)
            .unwrap_or_else(|| port_name.to_owned());
        let (old_name, old_baud, join) = {
            let mut guard = self.ports.lock();
            let Some(mut worker) = guard.remove(&key) else {
                return Ok(());
            };
            let join = worker.request_stop();
            (
                worker.config.port_name.clone(),
                worker.config.baud_rate,
                join,
            )
        };
        let Some(join) = join else {
            return Ok(());
        };
        let deadline = std::time::Instant::now() + timeout;
        while !join.is_finished() {
            if std::time::Instant::now() > deadline {
                self.closing.lock().push(ClosingHandle {
                    port_name: old_name,
                    baud_rate: old_baud,
                    join,
                    // 事件由 `reap_closing` 在 worker 真正退出后发；原因此刻已知。
                    notify: Some(CloseReason::UserClose),
                });
                return Err(TransportError::Io(std::io::Error::new(
                    std::io::ErrorKind::TimedOut,
                    format!("{port_name} 正在关闭中"),
                )));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = join.join();
        self.publish_closed(&old_name, old_baud, CloseReason::UserClose);
        Ok(())
    }

    /// 清理已退出 worker 的 stale port handle（`port_is_dead` 的两个信号任一成立）。
    /// 可在 status 查询、list/open/close 或定时刷新时调用。
    ///
    /// 在 ports 锁内完成 dead handle 的 remove + stop + 取 join，仅把 push(closing)
    /// 移到锁外。这样消除原实现"释放锁后逐个 close_port"的 TOCTOU 窗口——若另一
    /// 线程在窗口内以同名+新配置重新打开，旧 close_port 会误关全新且 alive 的 handle。
    pub fn reap_dead_ports(&self) {
        // 收集 dead handle 的完整信息（含 join），在锁内移除，避免与并发 reopen 竞态。
        let dead: Vec<(String, u32, CloseReason, Option<JoinHandle<()>>)> = {
            let mut guard = self.ports.lock();
            let dead_names: Vec<String> = guard
                .iter()
                .filter(|(_, h)| port_is_dead(h))
                .map(|(name, _)| name.clone())
                .collect();
            dead_names
                .into_iter()
                .filter_map(|name| {
                    let mut handle = guard.remove(&name)?;
                    // `connecting` 只在网络握手成功后清零；仍为 true 说明连接从未建立。
                    let reason = if handle.connecting.load(Ordering::Acquire) {
                        CloseReason::ConnectFailed
                    } else {
                        CloseReason::DeviceLost
                    };
                    // request_stop 里的 stop 已无意义（worker 已死），但保持三条关闭
                    // 路径对称并防御性置位。
                    let join = handle.request_stop();
                    Some((
                        handle.config.port_name.clone(),
                        handle.config.baud_rate,
                        reason,
                        join,
                    ))
                })
                .collect()
        };
        for (name, baud, reason, join) in dead {
            // 用户关闭的句柄早已被移出 `ports` 表（`close_port*`），所以留在表里的
            // 死句柄要么是连接从未建立的失败，要么是连接后设备/链路失效。
            self.publish_closed(&name, baud, reason);
            if let Some(join) = join {
                self.closing.lock().push(ClosingHandle {
                    port_name: name,
                    baud_rate: baud,
                    join,
                    notify: None,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossbeam_channel::bounded;
    use std::sync::{Arc, atomic::AtomicBool};
    use tool_databus::{DataBus, TopicFilter};

    use crate::config::SerialConfig;
    use crate::worker::SerialCommand;

    /// 构造测试用 PortHandle（无真实 worker 线程，join=None）。
    fn make_test_handle(alive: bool) -> PortHandle {
        PortHandle {
            config: SerialConfig::default(),
            connecting: Arc::new(AtomicBool::new(false)),
            writer: bounded::<SerialCommand>(1).0,
            #[cfg(windows)]
            wake: None,
            stop: Arc::new(AtomicBool::new(false)),
            alive: Arc::new(AtomicBool::new(alive)),
            join: None,
        }
    }

    #[test]
    fn reaping_a_dead_handle_reports_a_device_loss_with_reason() {
        let bus = DataBus::new();
        let closed = bus.subscribe(TopicFilter::exact(tool_core::topics::SERIAL_CLOSED));
        let logs = bus.subscribe(TopicFilter::prefix("log."));
        let tm = TransportManager::new(bus.clone());
        let mut dead = make_test_handle(false);
        dead.config.port_name = "COM3".to_owned();
        tm.ports.lock().insert("COM3".to_owned(), dead);

        tm.reap_dead_ports();

        let events: Vec<SerialClosed> = closed
            .drain()
            .iter()
            .filter_map(serial_closed_from_event)
            .collect();
        assert_eq!(events.len(), 1, "一次意外死亡只该发一条 closed 事件");
        assert_eq!(events[0].port, "COM3");
        assert_eq!(
            events[0].reason,
            CloseReason::DeviceLost,
            "留在 ports 表里的死句柄必然是设备/链路失效，不是用户关闭"
        );
        let text = logs
            .drain()
            .iter()
            .filter_map(|event| match &event.payload {
                Payload::Text(message) => Some(message.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            text.contains("COM3") && text.contains("已断开"),
            "用户要在日志里看到是哪条链路断了，实际 {text:?}"
        );
    }

    #[test]
    fn reaping_a_dead_network_handle_before_connect_reports_connect_failed() {
        let bus = DataBus::new();
        let closed = bus.subscribe(TopicFilter::exact(tool_core::topics::SERIAL_CLOSED));
        let logs = bus.subscribe(TopicFilter::prefix("log."));
        let tm = TransportManager::new(bus.clone());
        let mut dead = make_test_handle(false);
        dead.config.port_name = "127.0.0.1:9".to_owned();
        dead.connecting = Arc::new(AtomicBool::new(true));
        tm.ports.lock().insert("127.0.0.1:9".to_owned(), dead);

        tm.reap_dead_ports();

        let events: Vec<SerialClosed> = closed
            .drain()
            .iter()
            .filter_map(serial_closed_from_event)
            .collect();
        assert_eq!(events.len(), 1);
        assert_eq!(
            events[0].reason,
            CloseReason::ConnectFailed,
            "握手前 worker 退出必须报 connect_failed，UI 才不会进入自动重连循环"
        );
        let text = logs
            .drain()
            .iter()
            .filter_map(|event| match &event.payload {
                Payload::Text(message) => Some(message.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            text.contains("127.0.0.1:9") && text.contains("连接失败"),
            "日志应明确写首次连接失败而不是已断开，实际 {text:?}"
        );
    }

    #[test]
    fn user_close_and_device_loss_are_told_apart_in_the_event() {
        let bus = DataBus::new();
        let closed = bus.subscribe(TopicFilter::exact(tool_core::topics::SERIAL_CLOSED));
        let tm = TransportManager::new(bus.clone());

        // 用户关闭：worker 已被要求退出，句柄不在 ports 表里（close_port 移走了它）。
        let mut handle = make_test_handle(true);
        handle.config.port_name = "COM4".to_owned();
        handle.join = Some(std::thread::spawn(|| {}));
        tm.ports.lock().insert("COM4".to_owned(), handle);
        tm.close_port("COM4");

        // reap_closing 有 100ms 节流：轮询到事件出现为止。
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        let mut events: Vec<SerialClosed> = Vec::new();
        while std::time::Instant::now() < deadline && events.is_empty() {
            tm.reap_closing();
            events = closed
                .drain()
                .iter()
                .filter_map(serial_closed_from_event)
                .collect();
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert_eq!(events.len(), 1, "用户关闭同样要发 closed 事件");
        assert_eq!(events[0].port, "COM4");
        assert_eq!(
            events[0].reason,
            CloseReason::UserClose,
            "用户自己关的端口不该被当成失联（否则 UI 会报警并自动重连回去）"
        );
    }

    #[test]
    fn a_closed_event_without_a_reason_field_is_treated_as_user_close() {
        let event = Event::new(
            tool_core::topics::SERIAL_CLOSED,
            "serial:COM9",
            Direction::Internal,
            Payload::Json(serde_json::json!({ "port": "COM9", "baud_rate": 115200 })),
        );
        let closed = serial_closed_from_event(&event).expect("负载成形");
        assert_eq!(
            closed.reason,
            CloseReason::UserClose,
            "缺 reason 的旧生产者按保守一侧处理：不报警、不自动重连"
        );
    }
}
