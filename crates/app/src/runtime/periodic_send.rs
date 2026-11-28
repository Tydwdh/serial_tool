//! 周期发送后台线程：绝对 deadline、间隔校验、取消与失败回写。

use crate::app::WorkbenchApp;
use crate::runtime::timing::wait_until_deadline;
use crate::state::StatusLevel;
use eframe::egui;
use std::sync::{Arc, Mutex};

/// 周期发送的最大间隔：24 小时，保证 `Duration * 次数` 在可预见期内不溢出。
const MAX_PERIODIC_INTERVAL_MS: f64 = 86_400_000.0;

/// 周期发送后台线程的控制状态。
pub(crate) struct PeriodicSendState {
    /// 取消信号：true 时后台线程应尽快退出。
    pub(crate) cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// 后台线程结束原因（失败/完成），主线程 tick 读取后回写状态栏；线程无 &mut self，只能共享通道回传。
    pub(crate) outcome: Arc<Mutex<Option<(StatusLevel, String)>>>,
}

impl Default for PeriodicSendState {
    fn default() -> Self {
        Self {
            cancel: None,
            outcome: Arc::new(Mutex::new(None)),
        }
    }
}

impl WorkbenchApp {
    pub(super) fn tick_periodic_send(&mut self, _ctx: &egui::Context) {
        let ps = &mut self.periodic_send;
        // 被外部关闭：置位取消标志，交给后台线程自行退出。
        if !self.send.periodic_enabled
            && let Some(cancel) = ps.cancel.take()
        {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            return;
        }
        // 线程已结束（cancel flag 为 true），清理状态并回写用户可见反馈
        if ps
            .cancel
            .as_ref()
            .is_some_and(|cancel| cancel.load(std::sync::atomic::Ordering::Relaxed))
        {
            ps.cancel = None;
            self.send.periodic_enabled = false;
            self.send.periodic_send_count = 0;
            // 读取后台线程写入的结束原因（失败/完成），回写状态栏。
            let outcome_msg = ps.outcome.lock().ok().and_then(|mut slot| slot.take());
            if let Some((level, msg)) = outcome_msg {
                self.set_status_force(level, msg);
            }
            return;
        }
        // 线程已在运行，或本帧未要求周期发送：不再启动新线程
        if ps.cancel.is_some() || !self.send.periodic_enabled {
            return;
        }

        let interval_ms: f64 = match self.send.periodic_interval_ms.trim().parse::<f64>() {
            Ok(v) if v.is_finite() && (1.0..=MAX_PERIODIC_INTERVAL_MS).contains(&v) => v,
            _ => {
                self.send.periodic_enabled = false;
                self.set_status_force(
                    StatusLevel::Warn,
                    "周期发送间隔必须是 1–86400000 之间的数字",
                );
                return;
            }
        };
        if !self.send_target_port_open() {
            self.send.periodic_enabled = false;
            self.set_status_force(StatusLevel::Error, "周期发送已停止：目标串口未打开");
            return;
        }
        if self.send.input.is_empty() {
            self.send.periodic_enabled = false;
            self.set_status_force(StatusLevel::Warn, "周期发送已停止：输入为空");
            return;
        }

        self.spawn_periodic_send(interval_ms);
    }

    /// 克隆本帧发送参数并启动后台周期线程；间隔转换失败时回写状态并退出。
    fn spawn_periodic_send(&mut self, interval_ms: f64) {
        // 先克隆线程所需数据，再写 cancel；所有 self 读取都在此完成。
        let port = self.send.target_port.clone().unwrap_or_default();
        let input = self.send.input.clone();
        let hex_mode = self.send.hex_mode;
        let line_ending = self.send.line_ending;
        let hex_strict = self.send.hex_strict;
        let transport = self.workbench.transport_endpoint();
        let event_sink = self.workbench.event_sink();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let outcome = self.periodic_send.outcome.clone();
        let interval = match std::time::Duration::try_from_secs_f64(interval_ms / 1000.0) {
            Ok(interval) => interval,
            Err(_) => {
                self.send.periodic_enabled = false;
                self.set_status_force(StatusLevel::Warn, "周期发送间隔超出范围");
                return;
            }
        };
        self.periodic_send.cancel = Some(cancel.clone());
        std::thread::spawn(move || {
            let start = std::time::Instant::now();
            let mut count: u64 = 0;
            let stop_with = |message: String| {
                cancel.store(true, std::sync::atomic::Ordering::Release);
                event_sink.publish(tool_core::Event::system_log(
                    tool_core::LogLevel::Error,
                    "periodic",
                    message.clone(),
                ));
                if let Ok(mut slot) = outcome.lock() {
                    *slot = Some((StatusLevel::Error, message));
                }
            };

            loop {
                // 基于 start_time + count * interval 计算 absolute deadline；
                // 用 checked 运算兜住极端输入，失败时停止而不是让 worker panic。
                let factor = count
                    .checked_add(1)
                    .and_then(|next| u32::try_from(next).ok());
                let deadline = factor
                    .and_then(|factor| interval.checked_mul(factor))
                    .and_then(|offset| start.checked_add(offset));
                let Some(deadline) = deadline else {
                    stop_with("周期发送已停止：计时范围溢出".to_owned());
                    return;
                };

                // 等到 deadline 或被 cancel：剩余 >2ms 时 sleep 让出 CPU，最后阶段 spin 保精度
                if wait_until_deadline(deadline, Some(&cancel)) {
                    return;
                }

                // 恰好到期，发送
                let err = transport
                    .send(&port, &input, hex_mode, line_ending.suffix(), hex_strict)
                    .err();

                if let Some(e) = err {
                    stop_with(format!("周期发送已在第 {count} 次后停止：{e}"));
                    return;
                }

                count += 1;
            }
        });
    }
}
