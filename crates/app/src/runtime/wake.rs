//! 线程安全的事件唤醒原语与自适应截止时间计算。
//!
//! 用单调 `epoch` + `Condvar` 消除固定 16ms 轮询：任何后台线程或 UI 交互触发
//! `notify()` 都会递增 `epoch`，即使唤醒发生在 `wait_from()` 进入之前也不会丢失。

use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub(crate) struct WakeSignal {
    inner: Arc<(Mutex<u64>, Condvar)>,
}

impl WakeSignal {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn hook(&self) -> Arc<dyn Fn() + Send + Sync> {
        let signal = self.clone();
        Arc::new(move || signal.notify())
    }

    pub(crate) fn snapshot(&self) -> u64 {
        self.inner
            .0
            .lock()
            .map(|guard| *guard)
            .unwrap_or_else(|poisoned| *poisoned.into_inner())
    }

    pub(crate) fn notify(&self) {
        let mut guard = match self.inner.0.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        *guard = guard.wrapping_add(1);
        self.inner.1.notify_all();
    }

    pub(crate) fn wait_from(&self, seen_epoch: u64, timeout: Option<Duration>) {
        let deadline = timeout.map(|duration| Instant::now() + duration);
        let mut guard = match self.inner.0.lock() {
            Ok(guard) => guard,
            Err(poisoned) => poisoned.into_inner(),
        };
        while *guard == seen_epoch {
            match deadline {
                None => {
                    guard = match self.inner.1.wait(guard) {
                        Ok(guard) => guard,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                }
                Some(until) => {
                    let remaining = until.saturating_duration_since(Instant::now());
                    if remaining.is_zero() {
                        break;
                    }
                    let result = match self.inner.1.wait_timeout(guard, remaining) {
                        Ok(result) => result,
                        Err(poisoned) => poisoned.into_inner(),
                    };
                    guard = result.0;
                    if result.1.timed_out() && Instant::now() >= until {
                        break;
                    }
                }
            }
        }
    }
}

pub(crate) fn min_deadline(
    current: Option<Instant>,
    candidate: Option<Instant>,
) -> Option<Instant> {
    match (current, candidate) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    }
}

impl crate::WorkbenchApp {
    pub(crate) fn register_input_observers(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) {
        use gpui::Focusable as _;
        let sender_focus = self.sender.input.focus_handle(cx);
        let sender_input = self.sender.input.clone();
        let history_search = self.sender_history_search.clone();
        self._subscriptions = vec![
            cx.on_focus(&sender_focus, window, |_, _, cx| cx.notify()),
            cx.on_blur(&sender_focus, window, |_, _, cx| cx.notify()),
            cx.observe(&history_search, |this, _, cx| {
                this.sender_history_scroll = 0;
                this.wake.notify();
                cx.notify();
            }),
            cx.observe(&sender_input, |this, _, cx| {
                this.wake.notify();
                if this.sender_error.take().is_some() {
                    cx.notify();
                }
            }),
        ];
        for input in [
            &self.term_search,
            &self.log_search,
            &self.proxy_input,
            &self.periodic_input,
            &self.device_forms.net_host,
            &self.device_forms.net_port,
            &self.device_forms.net_key,
        ] {
            self._subscriptions.push(cx.observe(input, |this, _, cx| {
                this.wake.notify();
                cx.notify();
            }));
        }
        self.window_state.geometry =
            crate::config::layout::WindowGeometry::from_window_bounds(window.window_bounds());
        self._subscriptions
            .push(cx.observe_window_bounds(window, |this, window, _| {
                if let Some(geometry) = crate::config::layout::WindowGeometry::from_window_bounds(
                    window.window_bounds(),
                ) && this.window_state.geometry.as_ref() != Some(&geometry)
                {
                    this.window_state.geometry = Some(geometry);
                    this.window_state.dirty = true;
                    this.wake.notify();
                }
            }));
    }

    fn earliest_ui_deadline(&self, now: Instant) -> Instant {
        let mut deadline = self.last_refresh + crate::REFRESH_PORTS_INTERVAL;
        if self.focus_restore != crate::app::render::FocusRestore::None {
            return now;
        }
        let nav_animating = !self.settings.reduce_motion
            && (self.terminal.nav_highlight.is_some() || self.logs.nav_highlight.is_some());
        if nav_animating
            || self.terminal.center_pending.is_some()
            || self.logs.center_pending.is_some()
            || self.notification_ui.center.has_active_toasts()
        {
            deadline = deadline.min(now + crate::POLL_INTERVAL);
        }
        if self.window_state.dirty {
            deadline = deadline.min(self.window_state.last_persist + Duration::from_millis(500));
        }
        let nav_duration = Duration::from_secs_f32(crate::app::helpers::NAV_HIGHLIGHT_DURATION);
        let expiries = [
            self.terminal.nav_highlight.map(|(_, at)| at + nav_duration),
            self.logs.nav_highlight.map(|(_, at)| at + nav_duration),
            self.window_state
                .confirm
                .map(|(_, at)| at + Duration::from_secs(3)),
            self.terminal
                .clear_armed_at
                .map(|at| at + Duration::from_secs(3)),
            self.logs
                .clear_armed_at
                .map(|at| at + Duration::from_secs(3)),
            self.force_close_confirm
                .as_ref()
                .map(|(_, at)| *at + Duration::from_secs(3)),
            self.device_forms
                .net_remove_armed
                .as_ref()
                .map(|(_, at)| *at + Duration::from_secs(3)),
            self.plugin_confirm_uninstall
                .as_ref()
                .map(|(_, at)| *at + Duration::from_secs(3)),
            self.sender_history_clear_armed
                .map(|at| at + Duration::from_secs(3)),
            self.notification_ui.center.next_expiry(),
            self.telemetry.next_expiry(now),
        ];
        for expiry in expiries.into_iter().flatten() {
            deadline = deadline.min(expiry);
        }
        deadline
    }

    fn earliest_runtime_deadline(&self, now: Instant) -> Instant {
        let mut deadline = self.last_refresh + crate::REFRESH_PORTS_INTERVAL;
        if self.sender.periodic_enabled {
            let next = self.sender.periodic_next.unwrap_or(now);
            deadline = deadline.min(next);
        }
        let merge_window = Duration::from_millis(self.settings.terminal_merge_window_ms.max(1));
        for pending in self.serial_lines.values() {
            if !pending.bytes.is_empty() || pending.partial_row_id.is_some() {
                deadline = deadline.min(pending.last_instant + merge_window);
            }
        }
        if let Some(reconnect) = self.reconnect.as_ref() {
            deadline = deadline.min(reconnect.next);
            deadline = deadline.min(now + Duration::from_millis(100));
        }
        if !self.pending_plugin_reloads.is_empty()
            || self.market.install_job.is_some()
            || self.update_is_downloading()
        {
            deadline = deadline.min(now + Duration::from_millis(50));
        } else if self.market.refresh_handle.is_some()
            || self.update_is_busy()
            || self.file_dialog.is_pending()
        {
            deadline = deadline.min(now + Duration::from_millis(250));
        }
        deadline
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn update_is_busy(&self) -> bool {
        false
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn update_is_downloading(&self) -> bool {
        false
    }

    #[cfg(not(target_os = "linux"))]
    pub(crate) fn update_is_busy(&self) -> bool {
        self.update.check_handle.is_some()
            || self.update.download_handle.is_some()
            || self.update.want_restart
    }

    #[cfg(not(target_os = "linux"))]
    pub(crate) fn update_is_downloading(&self) -> bool {
        self.update.download_handle.is_some()
    }

    pub(crate) fn next_poll_delay(&self, now: Instant) -> Duration {
        let deadline = self
            .earliest_ui_deadline(now)
            .min(self.earliest_runtime_deadline(now));
        self.scheduled_wake_deadline.set(Some(deadline));
        deadline.saturating_duration_since(now)
    }

    pub(crate) fn reschedule_wake_if_needed(&self) {
        let now = Instant::now();
        let needed = self
            .earliest_ui_deadline(now)
            .min(self.earliest_runtime_deadline(now));
        if let Some(scheduled) = self.scheduled_wake_deadline.get()
            && needed + Duration::from_millis(2) < scheduled
        {
            self.wake.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wake_signal_returns_immediately_when_notify_happened_before_wait() {
        let wake = WakeSignal::new();
        let epoch = wake.snapshot();
        wake.notify();
        let started = Instant::now();
        wake.wait_from(epoch, Some(Duration::from_secs(5)));
        assert!(started.elapsed() < Duration::from_millis(200));
    }

    #[test]
    fn wake_signal_wakes_concurrent_waiter_before_timeout() {
        let wake = WakeSignal::new();
        let epoch = wake.snapshot();
        let worker_wake = wake.clone();
        let started = Instant::now();
        let handle = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(15));
            worker_wake.notify();
        });
        wake.wait_from(epoch, Some(Duration::from_secs(5)));
        assert!(started.elapsed() < Duration::from_secs(1));
        handle.join().expect("wake thread joins cleanly");
    }

    #[test]
    fn min_deadline_selects_earliest_instant() {
        let base = Instant::now();
        let earlier = base + Duration::from_millis(10);
        let later = base + Duration::from_millis(50);
        assert_eq!(min_deadline(None, Some(later)), Some(later));
        assert_eq!(min_deadline(Some(later), None), Some(later));
        assert_eq!(min_deadline(Some(later), Some(earlier)), Some(earlier));
    }
}
