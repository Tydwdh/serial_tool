//! 性能切片：10 万行环形日志存储、后台生产线程与速率统计。
//!
//! 纯逻辑与线程层在这里，UI 只消费 `PerfStore` 与 `RateMeter`：
//! - `PerfStore` 固定容量环形缓冲，越界丢弃最旧行；
//! - 后台线程按目标速率批量生产日志，经有界通道交给前台；
//! - `RateMeter` 计算实际摄入速率；
//! - 预设 10 万行种子用于虚拟化列表（`uniform_list` 只渲染可见行）。
//!
//! 发送侧用 `try_send`：缓冲区满时整批丢弃并计入 `dropped`，
//! 与现有 DataBus `lossy_bounded` 语义一致，不阻塞采集线程。

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::thread;
use std::time::{Duration, Instant};

pub const RING_CAPACITY: usize = 100_000;
pub const SEED_LINES: usize = 100_000;
pub const DEFAULT_RATE: u32 = 10_000;
pub const CHANNEL_BATCHES: usize = 64;
/// 后台生产批次间隔。
const PRODUCER_INTERVAL: Duration = Duration::from_millis(10);

pub const SOURCES: [&str; 4] = ["serial.rx", "plugin:sensor", "lua", "transport"];

#[derive(Debug, Clone)]
pub struct PerfLog {
    pub seq: u64,
    /// 0 = RSP/普通，1 = INFO，2 = WARN，3 = ERROR。
    pub level: u8,
    pub source: &'static str,
    pub message: Box<str>,
    pub bytes: u32,
}

impl PerfLog {
    pub fn level_name(&self) -> &'static str {
        match self.level {
            3 => "ERROR",
            2 => "WARN",
            1 => "INFO",
            _ => "RX",
        }
    }
}

pub fn timestamp(seq: u64) -> String {
    // 从 14:32:00.000 起每条前进 3ms，便于肉眼跟踪顺序。
    let total_ms = 14 * 3_600_000 + 32 * 60_000 + (seq as u64 * 3);
    let ms = total_ms % 1000;
    let secs = (total_ms / 1000) % 60;
    let mins = (total_ms / 60_000) % 60;
    let hours = (total_ms / 3_600_000) % 24;
    format!("{hours:02}:{mins:02}:{secs:02}.{ms:03}")
}

pub fn generate_records(start_seq: u64, count: usize) -> Vec<PerfLog> {
    let mut out = Vec::with_capacity(count);
    for offset in 0..count {
        let seq = start_seq.wrapping_add(offset as u64);
        let slot = (seq % 8) as usize;
        let (level, template): (u8, &str) = match slot {
            0 => (0, "AA 55 01 0C 3A 7F 00 1E 校验通过 温度 24.6 °C"),
            1 => (1, "帧计数 {seq} · 周期上报 200 ms · 通道稳定"),
            2 => (0, "echo: busy processing command"),
            3 => (2, "接收队列水位 72% · 已启用批量摄入"),
            4 => (0, "T:210.4 /210.0 B:60.1 /60.0"),
            5 => (3, "校验重试 1 次，已自动恢复"),
            6 => (1, "plugin:sensor publish topic=sensor.data bytes=64"),
            _ => (0, "{\"temp\":24.6,\"humidity\":51.2,\"device\":\"COM4\"}"),
        };
        let message = template.replace("{seq}", &seq.to_string());
        let bytes = (24 + message.len()) as u32;
        out.push(PerfLog {
            seq,
            level,
            source: SOURCES[slot % SOURCES.len()],
            message: message.into_boxed_str(),
            bytes,
        });
    }
    out
}

fn entry_size(record: &PerfLog) -> u64 {
    record.message.len() as u64 + std::mem::size_of::<PerfLog>() as u64 + 16
}

/// 固定容量环形日志缓冲。
pub struct PerfStore {
    capacity: usize,
    lines: VecDeque<PerfLog>,
    pub next_seq: u64,
    pub ingested: u64,
    pub evicted: u64,
    pub bytes_ingested: u64,
    bytes_in_ring: u64,
}

impl PerfStore {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            lines: VecDeque::with_capacity(capacity.min(1024)),
            next_seq: 0,
            ingested: 0,
            evicted: 0,
            bytes_ingested: 0,
            bytes_in_ring: 0,
        }
    }

    pub fn seeded(count: usize) -> Self {
        let count = count.min(RING_CAPACITY);
        let mut store = Self::new(RING_CAPACITY);
        let batch = generate_records(0, count);
        store.next_seq = count as u64;
        store.ingest(batch);
        store
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn byte_size_estimate(&self) -> u64 {
        self.bytes_in_ring
    }

    pub fn get(&self, index: usize) -> Option<&PerfLog> {
        self.lines.get(index)
    }

    pub fn ingest(&mut self, batch: Vec<PerfLog>) {
        self.lines.reserve(batch.len().min(self.capacity));
        for record in batch {
            if self.lines.len() == self.capacity
                && let Some(evicted) = self.lines.pop_front()
            {
                self.bytes_in_ring = self.bytes_in_ring.saturating_sub(entry_size(&evicted));
                self.evicted += 1;
            }
            self.next_seq = self.next_seq.max(record.seq.saturating_add(1));
            self.ingested += 1;
            self.bytes_ingested += record.bytes as u64;
            self.bytes_in_ring += entry_size(&record);
            self.lines.push_back(record);
        }
    }

    pub fn clear(&mut self) {
        self.lines.clear();
        self.bytes_in_ring = 0;
    }

    /// 清空并重置所有统计（性能面板的「重置」）。
    #[allow(dead_code)]
    pub fn reset(&mut self) {
        self.lines.clear();
        self.ingested = 0;
        self.evicted = 0;
        self.bytes_ingested = 0;
        self.bytes_in_ring = 0;
        self.next_seq = 0;
    }
}

/// 实际摄入速率计量：约每 0.5 秒刷新一次平滑值。
pub struct RateMeter {
    window_start: Instant,
    window_lines: u64,
    rate: f32,
}

impl RateMeter {
    pub fn new(now: Instant) -> Self {
        Self {
            window_start: now,
            window_lines: 0,
            rate: 0.0,
        }
    }

    pub fn record(&mut self, lines: u64, now: Instant) {
        self.window_lines += lines;
        let elapsed = now.duration_since(self.window_start).as_secs_f32();
        if elapsed >= 0.5 {
            self.rate = self.window_lines as f32 / elapsed;
            self.window_lines = 0;
            self.window_start = now;
        }
    }

    pub fn rate(&self) -> f32 {
        self.rate
    }
}

/// 后台生产线程的共享控制句柄。
#[derive(Clone)]
pub struct ProducerControl {
    pub rate: Arc<AtomicU32>,
    pub paused: Arc<AtomicBool>,
    pub dropped: Arc<AtomicU64>,
}

impl ProducerControl {
    pub fn new(rate: u32) -> Self {
        Self {
            rate: Arc::new(AtomicU32::new(rate)),
            paused: Arc::new(AtomicBool::new(false)),
            dropped: Arc::new(AtomicU64::new(0)),
        }
    }

    pub fn set_rate(&self, rate: u32) {
        self.rate.store(rate, Ordering::Relaxed);
    }

    pub fn rate(&self) -> u32 {
        self.rate.load(Ordering::Relaxed)
    }

    pub fn set_paused(&self, paused: bool) {
        self.paused.store(paused, Ordering::Relaxed);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }
}

/// 启动后台日志生产线程；通道断连或发送失败时自动退出。
pub fn spawn_producer(tx: SyncSender<Vec<PerfLog>>, start_seq: u64, control: ProducerControl) {
    let _ = thread::Builder::new()
        .name("gpui-showcase-perf-producer".to_owned())
        .spawn(move || {
            let mut next_seq = start_seq;
            let mut last = Instant::now();
            loop {
                thread::sleep(PRODUCER_INTERVAL);
                let now = Instant::now();
                let elapsed = now.duration_since(last).as_secs_f32();
                last = now;
                if control.is_paused() {
                    continue;
                }
                let rate = control.rate();
                let count = ((rate as f32) * elapsed).round() as usize;
                if count == 0 {
                    continue;
                }
                let batch = generate_records(next_seq, count);
                next_seq = next_seq.wrapping_add(count as u64);
                match tx.try_send(batch) {
                    Ok(()) => {}
                    Err(TrySendError::Full(batch)) => {
                        control
                            .dropped
                            .fetch_add(batch.len() as u64, Ordering::Relaxed);
                    }
                    Err(TrySendError::Disconnected(batch)) => {
                        control
                            .dropped
                            .fetch_add(batch.len() as u64, Ordering::Relaxed);
                        break;
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn seeded_store_has_exact_capacity_and_monotonic_seq() {
        let store = PerfStore::seeded(SEED_LINES);
        assert_eq!(store.len(), RING_CAPACITY);
        assert_eq!(store.ingested, SEED_LINES as u64);
        assert_eq!(store.evicted, 0);
        assert_eq!(store.get(0).map(|line| line.seq), Some(0));
        assert_eq!(
            store.get(RING_CAPACITY - 1).map(|line| line.seq),
            Some(SEED_LINES as u64 - 1)
        );
        assert!(store.byte_size_estimate() > 1_000_000);
    }

    #[test]
    fn ring_evicts_oldest_and_counts_evictions() {
        let mut store = PerfStore::new(3);
        store.ingest(generate_records(0, 2));
        assert_eq!(store.len(), 2);
        assert_eq!(store.evicted, 0);
        store.ingest(generate_records(2, 5));
        assert_eq!(store.len(), 3);
        assert_eq!(store.evicted, 4);
        assert_eq!(store.get(0).map(|line| line.seq), Some(4));
        assert_eq!(store.get(2).map(|line| line.seq), Some(6));
        assert_eq!(store.next_seq, 7);
        assert_eq!(store.ingested, 7);
        assert!(
            store.byte_size_estimate() > 0 && store.byte_size_estimate() < 4096,
            "ring bytes should shrink after evictions"
        );
    }

    #[test]
    fn clear_keeps_stats_and_reset_clears_all() {
        let mut store = PerfStore::new(4);
        store.ingest(generate_records(0, 3));
        store.clear();
        assert_eq!(store.len(), 0);
        assert_eq!(store.ingested, 3);
        store.reset();
        assert_eq!(store.ingested, 0);
        assert_eq!(store.evicted, 0);
        assert_eq!(store.next_seq, 0);
    }

    #[test]
    fn rate_meter_updates_after_window() {
        let start = Instant::now();
        let mut meter = RateMeter::new(start);
        meter.record(100, start);
        assert_eq!(meter.rate(), 0.0);
        meter.record(100, start + Duration::from_millis(500));
        assert!((meter.rate() - 400.0).abs() < 0.01);
        meter.record(300, start + Duration::from_millis(1000));
        assert!((meter.rate() - 600.0).abs() < 0.01);
        // 暂停时仍按帧调用 record(0)，半秒后速率应回落为 0。
        meter.record(0, start + Duration::from_millis(1500));
        assert_eq!(meter.rate(), 0.0);
    }

    #[test]
    fn timestamp_is_deterministic() {
        assert_eq!(timestamp(0), "14:32:00.000");
        assert_eq!(timestamp(1), "14:32:00.003");
        assert_eq!(timestamp(1000), "14:32:03.000");
    }

    #[test]
    fn producer_sends_batches_and_respects_pause() {
        let (tx, rx) = mpsc::sync_channel(CHANNEL_BATCHES);
        let control = ProducerControl::new(2_000);
        control.set_paused(true);
        spawn_producer(tx, 100, control.clone());
        thread::sleep(Duration::from_millis(60));
        assert!(
            rx.try_recv().is_err(),
            "paused producer must not send batches"
        );
        control.set_paused(false);
        let mut received = 0usize;
        let deadline = Instant::now() + Duration::from_millis(500);
        while Instant::now() < deadline && received < 10 {
            if let Ok(batch) = rx.try_recv() {
                received += batch.len();
            } else {
                thread::sleep(Duration::from_millis(10));
            }
        }
        assert!(received > 0, "producer should emit lines after unpausing");
        assert_eq!(control.dropped(), 0);
    }
}
