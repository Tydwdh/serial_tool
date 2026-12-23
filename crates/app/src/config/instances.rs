//! GPUI 多实例配置会话：共享偏好（`gpui-workspace.json`）+ 每实例状态（`gpui-workspace.instance.<slot>.json`）。
//!
//! 每个运行实例通过 OS 文件锁在 `gpui-workspace.instance.<slot>.lock` 上占用唯一槽位
//! （单实例总是回到槽位 1）。窗口几何、Dock 布局、选中端口、串口参数与发送历史写入
//! 各自槽位文件；共享偏好在写回 `gpui-workspace.json` 时与磁盘最新值做字段级合并，
//! 避免多端口多开时不同窗口互盖配置。

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tool_core::LineEnding;
use tool_platform::NetworkSerialConfig;

use crate::config::layout::{
    DEFAULT_MAIN_RATIO, LayoutState, SCHEMA_VERSION, WindowGeometry, default_layout_path,
    layout_override_path, load_layout_with_legacy_at, save_layout,
};
use crate::config::{AppSettings, ConnectionMode, SerialProfile, UiDensity, WindowMaterial};
use crate::dock::DockTree;

const INSTANCE_SCHEMA_VERSION: u32 = 1;
const MAX_INSTANCE_SLOTS: u32 = 64;

#[derive(Debug, Clone, PartialEq)]
struct SharedPreferences {
    enabled_plugins: Vec<String>,
    network_ports: Vec<NetworkSerialConfig>,
    ssh_ports: Vec<tool_core::SshSerialConfig>,
    auto_reconnect: bool,
    monospace_font_size: f32,
    ui_font_size: f32,
    ui_density: UiDensity,
    reduce_motion: bool,
    window_material: WindowMaterial,
    theme_path: Option<String>,
    network_proxy_url: String,
    auto_check_updates: bool,
    port_aliases: BTreeMap<String, String>,
    port_groups: BTreeMap<String, String>,
}

impl Default for SharedPreferences {
    fn default() -> Self {
        Self::from_settings(&AppSettings::default())
    }
}

impl SharedPreferences {
    fn from_settings(settings: &AppSettings) -> Self {
        Self {
            enabled_plugins: settings.enabled_plugins.clone(),
            network_ports: settings.network_ports.clone(),
            ssh_ports: settings.ssh_ports.clone(),
            auto_reconnect: settings.auto_reconnect,
            monospace_font_size: settings.monospace_font_size,
            ui_font_size: settings.ui_font_size,
            ui_density: settings.ui_density,
            reduce_motion: settings.reduce_motion,
            window_material: settings.window_material,
            theme_path: settings.theme_path.clone(),
            network_proxy_url: settings.network_proxy_url.clone(),
            auto_check_updates: settings.auto_check_updates,
            port_aliases: settings.port_aliases.clone(),
            port_groups: settings.port_groups.clone(),
        }
    }

    fn apply_diff(&self, baseline: &Self, target: &mut AppSettings) {
        if self.enabled_plugins != baseline.enabled_plugins {
            target.enabled_plugins = self.enabled_plugins.clone();
        }
        if self.network_ports != baseline.network_ports {
            target.network_ports = self.network_ports.clone();
        }
        if self.ssh_ports != baseline.ssh_ports {
            target.ssh_ports = self.ssh_ports.clone();
        }
        if self.auto_reconnect != baseline.auto_reconnect {
            target.auto_reconnect = self.auto_reconnect;
        }
        if self.monospace_font_size.to_bits() != baseline.monospace_font_size.to_bits() {
            target.monospace_font_size = self.monospace_font_size;
        }
        if self.ui_font_size.to_bits() != baseline.ui_font_size.to_bits() {
            target.ui_font_size = self.ui_font_size;
        }
        if self.ui_density != baseline.ui_density {
            target.ui_density = self.ui_density;
        }
        if self.reduce_motion != baseline.reduce_motion {
            target.reduce_motion = self.reduce_motion;
        }
        if self.window_material != baseline.window_material {
            target.window_material = self.window_material;
        }
        if self.theme_path != baseline.theme_path {
            target.theme_path = self.theme_path.clone();
        }
        if self.network_proxy_url != baseline.network_proxy_url {
            target.network_proxy_url = self.network_proxy_url.clone();
        }
        if self.auto_check_updates != baseline.auto_check_updates {
            target.auto_check_updates = self.auto_check_updates;
        }
        if self.port_aliases != baseline.port_aliases {
            target.port_aliases = self.port_aliases.clone();
        }
        if self.port_groups != baseline.port_groups {
            target.port_groups = self.port_groups.clone();
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
struct InstanceConfig {
    schema_version: u32,
    main_ratio: f32,
    sender_visible: bool,
    dock: DockTree,
    window: Option<WindowGeometry>,
    selected_port: Option<String>,
    connection_mode: ConnectionMode,
    selected_ssh_profile: Option<String>,
    baud_rate: String,
    data_bits: String,
    stop_bits: String,
    parity: String,
    send_history: Vec<String>,
    line_ending: LineEnding,
    sender_hex: bool,
    periodic_interval_ms: String,
    port_profiles: BTreeMap<String, SerialProfile>,
    terminal_merge_window_ms: u64,
    terminal_max_entries: usize,
    log_max_entries: usize,
}

impl Default for InstanceConfig {
    fn default() -> Self {
        Self::from_layout(&LayoutState::default())
    }
}

impl InstanceConfig {
    fn from_layout(layout: &LayoutState) -> Self {
        let s = &layout.settings;
        Self {
            schema_version: INSTANCE_SCHEMA_VERSION,
            main_ratio: layout.main_ratio,
            sender_visible: layout.sender_visible,
            dock: layout.dock.clone(),
            window: layout.window.clone(),
            selected_port: s.selected_port.clone(),
            connection_mode: s.connection_mode,
            selected_ssh_profile: s.selected_ssh_profile.clone(),
            baud_rate: s.baud_rate.clone(),
            data_bits: s.data_bits.clone(),
            stop_bits: s.stop_bits.clone(),
            parity: s.parity.clone(),
            send_history: s.send_history.clone(),
            line_ending: s.line_ending,
            sender_hex: s.sender_hex,
            periodic_interval_ms: s.periodic_interval_ms.clone(),
            port_profiles: s.port_profiles.clone(),
            terminal_merge_window_ms: s.terminal_merge_window_ms,
            terminal_max_entries: s.terminal_max_entries,
            log_max_entries: s.log_max_entries,
        }
    }

    fn apply_to(self, shared: LayoutState) -> LayoutState {
        let mut settings = shared.settings;
        settings.selected_port = self.selected_port;
        settings.connection_mode = self.connection_mode;
        settings.selected_ssh_profile = self.selected_ssh_profile;
        settings.baud_rate = self.baud_rate;
        settings.data_bits = self.data_bits;
        settings.stop_bits = self.stop_bits;
        settings.parity = self.parity;
        settings.send_history = self.send_history;
        settings.line_ending = self.line_ending;
        settings.sender_hex = self.sender_hex;
        settings.periodic_interval_ms = self.periodic_interval_ms;
        settings.port_profiles = self.port_profiles;
        settings.terminal_merge_window_ms = self.terminal_merge_window_ms;
        settings.terminal_max_entries = self.terminal_max_entries;
        settings.log_max_entries = self.log_max_entries;
        LayoutState {
            schema_version: shared.schema_version,
            main_ratio: self.main_ratio,
            sender_visible: self.sender_visible,
            dock: self.dock,
            settings,
            window: self.window,
            read_only: shared.read_only,
        }
    }
}

struct InstanceSlot {
    slot: u32,
    instance_path: PathBuf,
    shared_lock_path: PathBuf,
    _lock_file: File,
}

enum SessionMode {
    SingleFile(PathBuf),
    MultiInstance(InstanceSlot),
}

pub(crate) struct ConfigSession {
    shared_path: PathBuf,
    legacy_path: Option<PathBuf>,
    mode: SessionMode,
    last_shared: SharedPreferences,
    read_only: bool,
}

impl ConfigSession {
    pub(crate) fn acquire() -> Self {
        if let Some(override_path) = layout_override_path() {
            return Self::single_file(override_path, crate::config::legacy_workspace_path());
        }
        Self::acquire_in(
            default_layout_path(),
            crate::config::legacy_workspace_path(),
        )
    }

    pub(crate) fn single_file(path: PathBuf, legacy_path: Option<PathBuf>) -> Self {
        Self {
            shared_path: path.clone(),
            legacy_path,
            mode: SessionMode::SingleFile(path),
            last_shared: SharedPreferences::default(),
            read_only: false,
        }
    }

    pub(crate) fn acquire_in(shared_path: PathBuf, legacy_path: Option<PathBuf>) -> Self {
        match acquire_slot(&shared_path) {
            Ok(slot) => Self {
                shared_path,
                legacy_path,
                mode: SessionMode::MultiInstance(slot),
                last_shared: SharedPreferences::default(),
                read_only: false,
            },
            Err(error) => {
                log::warn!("获取配置实例槽位失败，回退单文件模式：{error}");
                Self::single_file(shared_path, legacy_path)
            }
        }
    }

    pub(crate) fn shared_path(&self) -> &Path {
        &self.shared_path
    }

    pub(crate) fn instance_info(&self) -> Option<(u32, &Path)> {
        match &self.mode {
            SessionMode::SingleFile(_) => None,
            SessionMode::MultiInstance(slot) => Some((slot.slot, &slot.instance_path)),
        }
    }

    #[cfg(test)]
    pub(crate) fn slot(&self) -> Option<u32> {
        match &self.mode {
            SessionMode::SingleFile(_) => None,
            SessionMode::MultiInstance(slot) => Some(slot.slot),
        }
    }

    pub(crate) fn load(&mut self) -> LayoutState {
        let shared = load_layout_with_legacy_at(&self.shared_path, self.legacy_path.as_deref());
        self.last_shared = SharedPreferences::from_settings(&shared.settings);
        if shared.read_only {
            self.read_only = true;
            return shared;
        }
        let instance_path = match &self.mode {
            SessionMode::SingleFile(_) => return shared,
            SessionMode::MultiInstance(slot) => &slot.instance_path,
        };
        if !instance_path.exists() {
            return shared;
        }
        match load_instance_config(instance_path) {
            InstanceLoad::Ok(instance) => instance.apply_to(shared).sanitized(),
            InstanceLoad::FutureVersion => {
                self.read_only = true;
                LayoutState {
                    read_only: true,
                    ..shared
                }
            }
            InstanceLoad::Fallback => shared,
        }
    }

    pub(crate) fn save(&mut self, state: &LayoutState) -> io::Result<()> {
        if state.read_only || self.read_only {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "更高版本的配置文件为只读，拒绝覆盖",
            ));
        }
        let clean = state.clone().sanitized();
        match &self.mode {
            SessionMode::SingleFile(path) => save_layout(path, &clean),
            SessionMode::MultiInstance(slot) => {
                save_instance_config(&slot.instance_path, &InstanceConfig::from_layout(&clean))?;
                let shared_lock = lock_shared_file(&slot.shared_lock_path)?;
                let current_shared = SharedPreferences::from_settings(&clean.settings);
                let result = merge_and_save_shared(
                    &self.shared_path,
                    slot.slot,
                    &clean,
                    &self.last_shared,
                    &current_shared,
                );
                drop(shared_lock);
                result?;
                self.last_shared = current_shared;
                Ok(())
            }
        }
    }
}

enum InstanceLoad {
    Ok(Box<InstanceConfig>),
    FutureVersion,
    Fallback,
}

fn load_instance_config(path: &Path) -> InstanceLoad {
    let Ok(text) = fs::read_to_string(path) else {
        return InstanceLoad::Fallback;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
        quarantine_instance(path, "JSON 解析失败");
        return InstanceLoad::Fallback;
    };
    let Some(object) = value.as_object() else {
        quarantine_instance(path, "根节点不是 JSON 对象");
        return InstanceLoad::Fallback;
    };
    let version = tool_core::config::declared_schema_version(object).unwrap_or(0);
    if version > INSTANCE_SCHEMA_VERSION {
        log::warn!(
            "实例配置版本 {version} 高于当前支持的 {INSTANCE_SCHEMA_VERSION}，以只读模式运行：{}",
            path.display()
        );
        return InstanceLoad::FutureVersion;
    }
    match serde_json::from_value::<InstanceConfig>(value) {
        Ok(instance) => InstanceLoad::Ok(Box::new(instance)),
        Err(error) => {
            quarantine_instance(path, &format!("字段无效：{error}"));
            InstanceLoad::Fallback
        }
    }
}

fn quarantine_instance(path: &Path, reason: &str) {
    match tool_core::config::quarantine_corrupt_file(path) {
        Ok(Some(backup)) => log::warn!("实例配置损坏（{reason}），已隔离到 {}", backup.display()),
        Ok(None) => {}
        Err(error) => log::warn!("隔离损坏的实例配置失败：{error}"),
    }
}

fn save_instance_config(path: &Path, config: &InstanceConfig) -> io::Result<()> {
    let text = serde_json::to_string_pretty(config)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    tool_core::config::atomic_write_text(path, &text).map_err(io::Error::other)
}

fn merge_and_save_shared(
    shared_path: &Path,
    slot: u32,
    clean: &LayoutState,
    baseline: &SharedPreferences,
    current: &SharedPreferences,
) -> io::Result<()> {
    let disk_state = if shared_path.exists() {
        crate::config::layout::load_layout(shared_path)
    } else {
        clean.clone()
    };
    if disk_state.read_only {
        return Ok(());
    }
    let mut merged = if slot == 1 || !shared_path.exists() {
        let mut next = clean.clone();
        next.settings = disk_state.settings;
        next
    } else {
        disk_state
    };
    current.apply_diff(baseline, &mut merged.settings);
    merged.schema_version = SCHEMA_VERSION;
    if merged.main_ratio <= 0.0 {
        merged.main_ratio = DEFAULT_MAIN_RATIO;
    }
    save_layout(shared_path, &merged)
}

fn slot_paths(shared_path: &Path, slot: u32) -> (PathBuf, PathBuf, PathBuf) {
    let dir = shared_path.parent().unwrap_or_else(|| Path::new("."));
    let stem = shared_path
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("gpui-workspace");
    (
        dir.join(format!("{stem}.instance.{slot}.lock")),
        dir.join(format!("{stem}.instance.{slot}.json")),
        dir.join(format!("{stem}.shared.lock")),
    )
}

fn acquire_slot(shared_path: &Path) -> io::Result<InstanceSlot> {
    if let Some(dir) = shared_path.parent()
        && !dir.as_os_str().is_empty()
    {
        fs::create_dir_all(dir)?;
    }
    for slot in 1..=MAX_INSTANCE_SLOTS {
        let (lock_path, instance_path, shared_lock_path) = slot_paths(shared_path, slot);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)?;
        match file.try_lock() {
            Ok(()) => {
                return Ok(InstanceSlot {
                    slot,
                    instance_path,
                    shared_lock_path,
                    _lock_file: file,
                });
            }
            Err(fs::TryLockError::WouldBlock) => continue,
            Err(fs::TryLockError::Error(error)) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::ResourceBusy,
        "所有实例配置槽位均已占用",
    ))
}

fn lock_shared_file(path: &Path) -> io::Result<File> {
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
    {
        fs::create_dir_all(dir)?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    file.lock()?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct TestDir(PathBuf);

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn temp_shared_path(name: &str) -> (TestDir, PathBuf) {
        static NEXT_ID: AtomicU64 = AtomicU64::new(1);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("hw-config-instances-{}-{id}", std::process::id()));
        fs::create_dir_all(&dir).expect("create test temp dir");
        let path = dir.join(format!("{name}.json"));
        (TestDir(dir), path)
    }

    #[test]
    fn concurrent_sessions_receive_distinct_slots_and_release_on_drop() {
        let (_dir, shared) = temp_shared_path("gpui-workspace");
        let mut s1 = ConfigSession::acquire_in(shared.clone(), None);
        let mut s2 = ConfigSession::acquire_in(shared.clone(), None);
        assert_eq!(s1.slot(), Some(1));
        assert_eq!(s2.slot(), Some(2));
        let _ = s1.load();
        let _ = s2.load();
        drop(s1);

        let s3 = ConfigSession::acquire_in(shared, None);
        assert_eq!(s3.slot(), Some(1), "释放槽位 1 后新实例应回到槽位 1");
    }

    #[test]
    fn instances_keep_private_state_separate_and_merge_shared_fields() {
        let (_dir, shared) = temp_shared_path("gpui-workspace");
        let mut s1 = ConfigSession::acquire_in(shared.clone(), None);
        let mut s2 = ConfigSession::acquire_in(shared.clone(), None);

        let mut state1 = s1.load();
        let mut state2 = s2.load();

        state1.settings.selected_port = Some("COM1".to_owned());
        state1.settings.monospace_font_size = 16.0;
        s1.save(&state1).expect("s1 save");

        state2.settings.selected_port = Some("COM2".to_owned());
        state2.settings.theme_path = Some("catppuccin-latte".to_owned());
        s2.save(&state2).expect("s2 save");

        drop((s1, s2));

        let mut r1 = ConfigSession::acquire_in(shared.clone(), None);
        let mut r2 = ConfigSession::acquire_in(shared, None);
        let loaded1 = r1.load();
        let loaded2 = r2.load();

        assert_eq!(loaded1.settings.selected_port.as_deref(), Some("COM1"));
        assert_eq!(loaded2.settings.selected_port.as_deref(), Some("COM2"));
        assert_eq!(loaded1.settings.monospace_font_size, 16.0);
        assert_eq!(loaded2.settings.monospace_font_size, 16.0);
        assert_eq!(
            loaded1.settings.theme_path.as_deref(),
            Some("catppuccin-latte")
        );
        assert_eq!(
            loaded2.settings.theme_path.as_deref(),
            Some("catppuccin-latte")
        );
    }

    #[test]
    fn corrupt_and_future_instance_files_are_handled_safely() {
        let (_dir, shared) = temp_shared_path("gpui-workspace");
        let mut s1 = ConfigSession::acquire_in(shared.clone(), None);
        let (_, instance_path, _) = slot_paths(&shared, 1);
        fs::write(&instance_path, "{ bad json").expect("write corrupt");
        let loaded = s1.load();
        assert_eq!(loaded.settings.baud_rate, "115200");
        drop(s1);

        fs::write(&instance_path, r#"{"schema_version": 999}"#).expect("write future");
        let mut s2 = ConfigSession::acquire_in(shared, None);
        let future = s2.load();
        assert!(future.read_only);
        assert!(s2.save(&future).is_err());
    }
}
