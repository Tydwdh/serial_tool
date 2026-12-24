use std::time::{Duration, Instant};

use gpui::{Context, FontWeight, IntoElement, ParentElement, Styled, div, px};
use tool_ui::theme::{ACCENT_SOFT, CYAN, TEXT_FAINT, TEXT_MUTED};

use crate::WorkbenchApp;
use crate::app::helpers::{format_bytes, pulse_dot};

const BUCKET_MS: u64 = 125;
const BUCKET_COUNT: usize = 16;
const WINDOW_SECS: f64 = (BUCKET_MS as f64 * BUCKET_COUNT as f64) / 1000.0;
const ACTIVITY_HOLD_MS: u64 = 350;
const RATE_DECAY_TICK_MS: u64 = 250;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TelemetrySnapshot {
    pub(crate) rx_bps: u64,
    pub(crate) tx_bps: u64,
    pub(crate) rx_active: bool,
    pub(crate) tx_active: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct ThroughputTracker {
    epoch: Instant,
    buckets: [(u64, u64, u64); BUCKET_COUNT],
    last_rx_at: Option<Instant>,
    last_tx_at: Option<Instant>,
    last_snapshot: TelemetrySnapshot,
}

impl ThroughputTracker {
    pub(crate) fn new() -> Self {
        Self::at(Instant::now())
    }

    pub(crate) fn at(now: Instant) -> Self {
        Self {
            epoch: now,
            buckets: [(0, 0, 0); BUCKET_COUNT],
            last_rx_at: None,
            last_tx_at: None,
            last_snapshot: TelemetrySnapshot::default(),
        }
    }

    pub(crate) fn record_rx(&mut self, bytes: u64, now: Instant) {
        if bytes == 0 {
            return;
        }
        let slot = self.slot_mut(now);
        slot.1 = slot.1.saturating_add(bytes);
        self.last_rx_at = Some(now);
    }

    pub(crate) fn record_tx(&mut self, bytes: u64, now: Instant) {
        if bytes == 0 {
            return;
        }
        let slot = self.slot_mut(now);
        slot.2 = slot.2.saturating_add(bytes);
        self.last_tx_at = Some(now);
    }

    fn bucket_index(&self, now: Instant) -> u64 {
        let elapsed_ms = now.saturating_duration_since(self.epoch).as_millis() as u64;
        elapsed_ms / BUCKET_MS
    }

    fn slot_mut(&mut self, now: Instant) -> &mut (u64, u64, u64) {
        let index = self.bucket_index(now);
        let slot_idx = (index as usize) % BUCKET_COUNT;
        let slot = &mut self.buckets[slot_idx];
        if slot.0 != index {
            *slot = (index, 0, 0);
        }
        slot
    }

    pub(crate) fn snapshot(&self, now: Instant) -> TelemetrySnapshot {
        let current = self.bucket_index(now);
        let oldest_kept = current.saturating_sub(BUCKET_COUNT as u64 - 1);
        let (mut rx_sum, mut tx_sum) = (0u64, 0u64);
        for &(index, rx, tx) in &self.buckets {
            if index >= oldest_kept && index <= current {
                rx_sum = rx_sum.saturating_add(rx);
                tx_sum = tx_sum.saturating_add(tx);
            }
        }
        let hold = Duration::from_millis(ACTIVITY_HOLD_MS);
        TelemetrySnapshot {
            rx_bps: ((rx_sum as f64) / WINDOW_SECS).round() as u64,
            tx_bps: ((tx_sum as f64) / WINDOW_SECS).round() as u64,
            rx_active: self
                .last_rx_at
                .is_some_and(|at| now.saturating_duration_since(at) < hold),
            tx_active: self
                .last_tx_at
                .is_some_and(|at| now.saturating_duration_since(at) < hold),
        }
    }

    pub(crate) fn next_expiry(&self, now: Instant) -> Option<Instant> {
        let snap = self.snapshot(now);
        let hold = Duration::from_millis(ACTIVITY_HOLD_MS);
        let mut earliest: Option<Instant> = None;
        if snap.rx_active
            && let Some(at) = self.last_rx_at
        {
            let off = at + hold;
            earliest = Some(earliest.map_or(off, |cur| cur.min(off)));
        }
        if snap.tx_active
            && let Some(at) = self.last_tx_at
        {
            let off = at + hold;
            earliest = Some(earliest.map_or(off, |cur| cur.min(off)));
        }
        if snap.rx_bps > 0 || snap.tx_bps > 0 {
            let decay = now + Duration::from_millis(RATE_DECAY_TICK_MS);
            earliest = Some(earliest.map_or(decay, |cur| cur.min(decay)));
        }
        earliest
    }

    pub(crate) fn tick(&mut self, now: Instant) -> bool {
        let next = self.snapshot(now);
        if next != self.last_snapshot {
            self.last_snapshot = next;
            true
        } else {
            false
        }
    }
}

pub(crate) fn format_rate(bytes_per_sec: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let value = bytes_per_sec as f64;
    if value >= MB {
        format!("{:.1} MB/s", value / MB)
    } else if value >= KB {
        format!("{:.1} KB/s", value / KB)
    } else {
        format!("{bytes_per_sec} B/s")
    }
}

pub(crate) fn telemetry_status_row(
    rx_bytes: u64,
    tx_bytes: u64,
    telemetry: TelemetrySnapshot,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(14.))
        .child(telemetry_indicator(
            "RX",
            rx_bytes,
            telemetry.rx_bps,
            telemetry.rx_active,
            CYAN,
        ))
        .child(telemetry_indicator(
            "TX",
            tx_bytes,
            telemetry.tx_bps,
            telemetry.tx_active,
            ACCENT_SOFT,
        ))
}

pub(crate) fn telemetry_indicator(
    label: &'static str,
    total_bytes: u64,
    bps: u64,
    active: bool,
    active_color: u32,
) -> impl IntoElement {
    let dot_color = if active { active_color } else { TEXT_FAINT };
    let rate_color = if bps > 0 { TEXT_MUTED } else { TEXT_FAINT };
    let dot_id = if label == "RX" {
        "telemetry-rx-dot"
    } else {
        "telemetry-tx-dot"
    };
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .child(pulse_dot(dot_id, active, dot_color, 5.5))
        .child(
            div()
                .font(tool_ui::theme::mono_font(if active {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                }))
                .text_color(tool_ui::theme::c(if active {
                    active_color
                } else {
                    TEXT_MUTED
                }))
                .child(format!("{label} {}", format_bytes(total_bytes))),
        )
        .child(
            div()
                .text_color(tool_ui::theme::c(rate_color))
                .child(format_rate(bps)),
        )
}

impl WorkbenchApp {
    pub(crate) fn apply_ssh_byte_totals(&mut self, rx_total: u64, tx_total: u64) -> bool {
        let now = Instant::now();
        let mut activity = false;
        if rx_total < self.ssh_telemetry_seen.0 {
            self.ssh_telemetry_seen.0 = rx_total;
        } else if rx_total > self.ssh_telemetry_seen.0 {
            self.telemetry
                .record_rx(rx_total - self.ssh_telemetry_seen.0, now);
            self.ssh_telemetry_seen.0 = rx_total;
            activity = true;
        }
        if tx_total < self.ssh_telemetry_seen.1 {
            self.ssh_telemetry_seen.1 = tx_total;
        } else if tx_total > self.ssh_telemetry_seen.1 {
            self.telemetry
                .record_tx(tx_total - self.ssh_telemetry_seen.1, now);
            self.ssh_telemetry_seen.1 = tx_total;
            activity = true;
        }
        activity
    }

    pub(crate) fn sync_ssh_telemetry(&mut self, cx: &gpui::App) {
        let (rx_total, tx_total) = {
            let ssh = self.ssh_panel.read(cx).connection_summary();
            (ssh.rx_bytes, ssh.tx_bytes)
        };
        let _ = self.apply_ssh_byte_totals(rx_total, tx_total);
    }

    pub(crate) fn on_ssh_byte_totals(
        &mut self,
        rx_total: u64,
        tx_total: u64,
        cx: &mut Context<Self>,
    ) {
        if self.apply_ssh_byte_totals(rx_total, tx_total) {
            self.wake.notify();
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_computes_sliding_rates_and_returns_idle_when_window_elapses() {
        let start = Instant::now();
        let mut tracker = ThroughputTracker::at(start);
        assert_eq!(tracker.next_expiry(start), None);

        tracker.record_rx(2048, start);
        tracker.record_tx(1024, start + Duration::from_millis(100));
        let active = tracker.snapshot(start + Duration::from_millis(150));
        assert_eq!(active.rx_bps, 1024);
        assert_eq!(active.tx_bps, 512);
        assert!(active.rx_active);
        assert!(active.tx_active);
        assert!(
            tracker
                .next_expiry(start + Duration::from_millis(150))
                .is_some()
        );

        let after_hold = tracker.snapshot(start + Duration::from_millis(500));
        assert!(!after_hold.rx_active);
        assert!(!after_hold.tx_active);
        assert_eq!(after_hold.rx_bps, 1024);

        let idle_at = start + Duration::from_millis(2150);
        let idle = tracker.snapshot(idle_at);
        assert_eq!(idle.rx_bps, 0);
        assert_eq!(idle.tx_bps, 0);
        assert!(!idle.rx_active);
        assert!(!idle.tx_active);
        assert_eq!(tracker.next_expiry(idle_at), None);
    }

    #[test]
    fn format_rate_renders_human_units() {
        assert_eq!(format_rate(0), "0 B/s");
        assert_eq!(format_rate(512), "512 B/s");
        assert_eq!(format_rate(1536), "1.5 KB/s");
        assert_eq!(format_rate(2 * 1024 * 1024), "2.0 MB/s");
    }
}
