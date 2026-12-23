//! GPUI 桌面配置：读取旧 `workspace.json` 的可迁移字段，并随 GPUI 布局一起
//! 保存到独立的 `gpui-workspace.json`，双轨期间不覆盖 egui 配置。

pub(crate) mod instances;
pub(crate) mod layout;
pub(crate) mod layout_menu;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tool_core::LineEnding;
use tool_platform::NetworkSerialConfig;

pub const DEFAULT_BAUD: &str = "115200";
pub const DEFAULT_FONT_SIZE: f32 = 13.0;
pub const DEFAULT_UI_FONT_SIZE: f32 = 12.0;
pub const DEFAULT_MERGE_WINDOW_MS: u64 = 5;
pub const DEFAULT_MAX_ENTRIES: usize = 50_000;
pub const MIN_FONT_SIZE: f32 = 10.0;
pub const MAX_FONT_SIZE: f32 = 24.0;
pub const MIN_UI_FONT_SIZE: f32 = 11.0;
pub const MAX_UI_FONT_SIZE: f32 = 16.0;
pub const MIN_ENTRIES: usize = 500;
pub const MAX_ENTRIES: usize = 200_000;
pub const MAX_SEND_HISTORY: usize = 200;
pub const MIN_MERGE_WINDOW_MS: u64 = 0;
pub const MAX_MERGE_WINDOW_MS: u64 = 100;
pub const MAX_PORT_ALIAS_CHARS: usize = 14;
pub const MAX_PORT_GROUP_CHARS: usize = 24;

pub(crate) fn clean_port_alias(value: &str) -> String {
    value.trim().chars().take(MAX_PORT_ALIAS_CHARS).collect()
}

pub(crate) fn clean_port_group(value: &str) -> String {
    value.trim().chars().take(MAX_PORT_GROUP_CHARS).collect()
}

fn default_baud() -> String {
    DEFAULT_BAUD.to_owned()
}
fn default_data_bits() -> String {
    "8".to_owned()
}
fn default_stop_bits() -> String {
    "1".to_owned()
}
fn default_parity() -> String {
    "none".to_owned()
}
fn default_true() -> bool {
    true
}
fn default_font_size() -> f32 {
    DEFAULT_FONT_SIZE
}
fn default_ui_font_size() -> f32 {
    DEFAULT_UI_FONT_SIZE
}
fn sanitize_font_size(value: f32, fallback: f32, min: f32, max: f32) -> f32 {
    if value.is_finite() {
        value.clamp(min, max)
    } else {
        fallback
    }
}
fn default_merge_window_ms() -> u64 {
    DEFAULT_MERGE_WINDOW_MS
}
fn default_max_entries() -> usize {
    DEFAULT_MAX_ENTRIES
}
fn default_periodic_interval() -> String {
    "1000".to_owned()
}

/// 单个串口端口的串口线路参数档案，切换端口时保存/恢复。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct SerialProfile {
    pub baud_rate: String,
    pub data_bits: String,
    pub stop_bits: String,
    pub parity: String,
}

impl Default for SerialProfile {
    fn default() -> Self {
        Self {
            baud_rate: default_baud(),
            data_bits: default_data_bits(),
            stop_bits: default_stop_bits(),
            parity: default_parity(),
        }
    }
}

impl SerialProfile {
    pub fn from_settings(settings: &AppSettings) -> Self {
        Self {
            baud_rate: settings.baud_rate.clone(),
            data_bits: settings.data_bits.clone(),
            stop_bits: settings.stop_bits.clone(),
            parity: settings.parity.clone(),
        }
    }

    fn sanitized(self) -> Self {
        let settings = AppSettings {
            baud_rate: self.baud_rate,
            data_bits: self.data_bits,
            stop_bits: self.stop_bits,
            parity: self.parity,
            ..Default::default()
        }
        .sanitized();
        Self {
            baud_rate: settings.baud_rate,
            data_bits: settings.data_bits,
            stop_bits: settings.stop_bits,
            parity: settings.parity,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiDensity {
    #[default]
    Comfortable,
    Compact,
}

impl UiDensity {
    pub const fn is_compact(self) -> bool {
        matches!(self, Self::Compact)
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Comfortable => "宽松",
            Self::Compact => "紧凑",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowMaterial {
    #[default]
    Solid,
    Mica,
}

impl WindowMaterial {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Solid => "实体表面",
            Self::Mica => "云母透光",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ConnectionMode {
    #[default]
    Serial,
    Ssh,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AppSettings {
    pub selected_port: Option<String>,
    pub connection_mode: ConnectionMode,
    pub selected_ssh_profile: Option<String>,
    pub enabled_plugins: Vec<String>,
    pub network_ports: Vec<NetworkSerialConfig>,
    pub ssh_ports: Vec<tool_core::SshSerialConfig>,
    pub baud_rate: String,
    pub data_bits: String,
    pub stop_bits: String,
    pub parity: String,
    pub send_history: Vec<String>,
    pub line_ending: LineEnding,
    pub sender_hex: bool,
    pub periodic_interval_ms: String,
    #[serde(default = "default_true")]
    pub auto_reconnect: bool,
    #[serde(default = "default_font_size")]
    pub monospace_font_size: f32,
    #[serde(default = "default_ui_font_size")]
    pub ui_font_size: f32,
    #[serde(default)]
    pub ui_density: UiDensity,
    #[serde(default)]
    pub reduce_motion: bool,
    #[serde(default)]
    pub window_material: WindowMaterial,
    pub theme_path: Option<String>,
    pub network_proxy_url: String,
    #[serde(default = "default_true")]
    pub auto_check_updates: bool,
    #[serde(default = "default_merge_window_ms")]
    pub terminal_merge_window_ms: u64,
    #[serde(default = "default_max_entries")]
    pub terminal_max_entries: usize,
    #[serde(default = "default_max_entries")]
    pub log_max_entries: usize,
    pub port_aliases: BTreeMap<String, String>,
    pub port_groups: BTreeMap<String, String>,
    pub port_profiles: BTreeMap<String, SerialProfile>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            selected_port: None,
            connection_mode: ConnectionMode::Serial,
            selected_ssh_profile: None,
            enabled_plugins: Vec::new(),
            network_ports: Vec::new(),
            ssh_ports: Vec::new(),
            baud_rate: default_baud(),
            data_bits: default_data_bits(),
            stop_bits: default_stop_bits(),
            parity: default_parity(),
            send_history: Vec::new(),
            line_ending: LineEnding::None,
            sender_hex: false,
            periodic_interval_ms: default_periodic_interval(),
            auto_reconnect: true,
            monospace_font_size: DEFAULT_FONT_SIZE,
            ui_font_size: DEFAULT_UI_FONT_SIZE,
            ui_density: UiDensity::Comfortable,
            reduce_motion: false,
            window_material: WindowMaterial::Solid,
            theme_path: None,
            network_proxy_url: String::new(),
            auto_check_updates: true,
            terminal_merge_window_ms: DEFAULT_MERGE_WINDOW_MS,
            terminal_max_entries: DEFAULT_MAX_ENTRIES,
            log_max_entries: DEFAULT_MAX_ENTRIES,
            port_aliases: BTreeMap::new(),
            port_groups: BTreeMap::new(),
            port_profiles: BTreeMap::new(),
        }
    }
}

impl AppSettings {
    pub fn sanitized(mut self) -> Self {
        self.sanitize_serial_fields();
        self.monospace_font_size = sanitize_font_size(
            self.monospace_font_size,
            DEFAULT_FONT_SIZE,
            MIN_FONT_SIZE,
            MAX_FONT_SIZE,
        );
        self.ui_font_size = sanitize_font_size(
            self.ui_font_size,
            DEFAULT_UI_FONT_SIZE,
            MIN_UI_FONT_SIZE,
            MAX_UI_FONT_SIZE,
        );
        self.terminal_max_entries = self.terminal_max_entries.clamp(MIN_ENTRIES, MAX_ENTRIES);
        self.log_max_entries = self.log_max_entries.clamp(MIN_ENTRIES, MAX_ENTRIES);
        self.terminal_merge_window_ms = self
            .terminal_merge_window_ms
            .clamp(MIN_MERGE_WINDOW_MS, MAX_MERGE_WINDOW_MS);
        if self.periodic_interval_ms.trim().is_empty() {
            self.periodic_interval_ms = default_periodic_interval();
        }
        self.network_proxy_url = self.network_proxy_url.trim().to_owned();
        if self.send_history.len() > MAX_SEND_HISTORY {
            let excess = self.send_history.len() - MAX_SEND_HISTORY;
            self.send_history.drain(0..excess);
        }
        self.port_profiles = std::mem::take(&mut self.port_profiles)
            .into_iter()
            .filter(|(port, _)| !port.trim().is_empty())
            .map(|(port, profile)| (port, profile.sanitized()))
            .collect();
        self.port_aliases = std::mem::take(&mut self.port_aliases)
            .into_iter()
            .filter_map(|(port, alias)| {
                let port = port.trim();
                let alias = clean_port_alias(&alias);
                (!port.is_empty() && !alias.is_empty()).then(|| (port.to_owned(), alias))
            })
            .collect();
        self.ssh_ports = sanitize_ssh_ports(std::mem::take(&mut self.ssh_ports));
        self.port_groups = std::mem::take(&mut self.port_groups)
            .into_iter()
            .filter_map(|(port, group)| {
                let port = port.trim();
                let group = clean_port_group(&group);
                (!port.is_empty() && !group.is_empty()).then(|| (port.to_owned(), group))
            })
            .collect();
        self
    }

    fn sanitize_serial_fields(&mut self) {
        if self
            .baud_rate
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|baud| *baud > 0)
            .is_none()
        {
            self.baud_rate = default_baud();
        }
        if self
            .data_bits
            .parse::<u8>()
            .ok()
            .filter(|bits| (5..=8).contains(bits))
            .is_none()
        {
            self.data_bits = default_data_bits();
        }
        if self
            .stop_bits
            .parse::<u8>()
            .ok()
            .filter(|bits| matches!(bits, 1 | 2))
            .is_none()
        {
            self.stop_bits = default_stop_bits();
        }
        if !matches!(
            self.parity.to_ascii_lowercase().as_str(),
            "none" | "odd" | "even"
        ) {
            self.parity = default_parity();
        } else {
            self.parity = self.parity.to_ascii_lowercase();
        }
    }

    /// 切换端口时保存旧端口的线路参数，并恢复新端口的档案（存在时）。
    pub fn switch_port_profile(&mut self, old: Option<&str>, new: &str) -> Option<SerialProfile> {
        if let Some(old) = old.filter(|old| *old != new) {
            self.port_profiles
                .insert(old.to_owned(), SerialProfile::from_settings(self));
        }
        let restored = self.port_profiles.get(new).cloned();
        if let Some(profile) = &restored {
            self.baud_rate = profile.baud_rate.clone();
            self.data_bits = profile.data_bits.clone();
            self.stop_bits = profile.stop_bits.clone();
            self.parity = profile.parity.clone();
        }
        restored
    }

    fn apply_legacy_connection(settings: &mut Self, value: &serde_json::Value) {
        settings.selected_port = value
            .get("selected_port")
            .and_then(|v| v.as_str())
            .map(str::to_owned);
        settings.connection_mode = match value.get("connection_mode").and_then(|v| v.as_str()) {
            Some("ssh") => ConnectionMode::Ssh,
            _ => ConnectionMode::Serial,
        };
        settings.selected_ssh_profile = value
            .get("selected_ssh_profile")
            .and_then(|v| v.as_str())
            .map(str::to_owned);
    }

    /// 从旧 `workspace.json` 读取可迁移字段（缺失字段保留当前默认值）。
    pub fn from_legacy_workspace(value: &serde_json::Value) -> Self {
        let mut settings = Self::default();
        Self::apply_legacy_connection(&mut settings, value);
        if let Ok(plugins) = serde_json::from_value::<Vec<String>>(
            value.get("enabled_plugins").cloned().unwrap_or_default(),
        ) {
            settings.enabled_plugins = plugins;
        }
        if let Ok(ports) = serde_json::from_value::<Vec<NetworkSerialConfig>>(
            value.get("network_ports").cloned().unwrap_or_default(),
        ) {
            settings.network_ports = ports;
        }
        if let Ok(ports) = serde_json::from_value::<Vec<tool_core::SshSerialConfig>>(
            value.get("ssh_ports").cloned().unwrap_or_default(),
        ) {
            settings.ssh_ports = ports;
        }
        if let Some(v) = value.get("baud_rate").and_then(|v| v.as_str()) {
            settings.baud_rate = v.to_owned();
        }
        if let Some(v) = value.get("data_bits").and_then(|v| v.as_str()) {
            settings.data_bits = v.to_owned();
        }
        if let Some(v) = value.get("stop_bits").and_then(|v| v.as_str()) {
            settings.stop_bits = v.to_owned();
        }
        if let Some(v) = value.get("parity").and_then(|v| v.as_str()) {
            settings.parity = v.to_owned();
        }
        if let Ok(history) = serde_json::from_value::<Vec<String>>(
            value.get("send_history").cloned().unwrap_or_default(),
        ) {
            settings.send_history = history;
        }
        if let Ok(ending) = serde_json::from_value::<LineEnding>(
            value.get("line_ending").cloned().unwrap_or_default(),
        ) {
            settings.line_ending = ending;
        }
        if let Some(v) = value.get("auto_reconnect").and_then(|v| v.as_bool()) {
            settings.auto_reconnect = v;
        }
        settings.apply_legacy_preferences(value);
        settings.port_aliases = legacy_field(value, "port_aliases");
        settings.port_groups = legacy_field(value, "port_groups");
        settings.port_profiles = legacy_field(value, "port_profiles");
        settings.sanitized()
    }

    fn apply_legacy_preferences(&mut self, value: &serde_json::Value) {
        if let Some(v) = value.get("monospace_font_size").and_then(|v| v.as_f64()) {
            self.monospace_font_size = v as f32;
        }
        if let Some(v) = value.get("ui_font_size").and_then(|v| v.as_f64()) {
            self.ui_font_size = v as f32;
        }
        if let Ok(density) = serde_json::from_value::<UiDensity>(
            value.get("ui_density").cloned().unwrap_or_default(),
        ) {
            self.ui_density = density;
        }
        if let Some(v) = value.get("reduce_motion").and_then(|v| v.as_bool()) {
            self.reduce_motion = v;
        }
        if let Ok(material) = serde_json::from_value::<WindowMaterial>(
            value.get("window_material").cloned().unwrap_or_default(),
        ) {
            self.window_material = material;
        }
        if let Some(v) = value
            .get("theme_path")
            .or_else(|| value.get("custom_theme_path"))
            .and_then(|v| v.as_str())
        {
            self.theme_path = Some(v.to_owned());
        } else if let Some(theme) = value.get("ui_theme").and_then(|v| v.as_str()) {
            self.theme_path = legacy_theme_id(theme).map(str::to_owned);
        }
        if let Some(v) = value.get("network_proxy_url").and_then(|v| v.as_str()) {
            self.network_proxy_url = v.to_owned();
        }
        if let Some(v) = value.get("auto_check_updates").and_then(|v| v.as_bool()) {
            self.auto_check_updates = v;
        }
        if let Some(v) = value
            .get("terminal_merge_window_ms")
            .and_then(|v| v.as_u64())
        {
            self.terminal_merge_window_ms = v;
        }
        if let Some(v) = value.get("terminal_max_entries").and_then(|v| v.as_u64()) {
            self.terminal_max_entries = v as usize;
        }
        if let Some(v) = value.get("log_max_entries").and_then(|v| v.as_u64()) {
            self.log_max_entries = v as usize;
        }
    }
}

fn sanitize_ssh_ports(ports: Vec<tool_core::SshSerialConfig>) -> Vec<tool_core::SshSerialConfig> {
    let mut sanitized: Vec<tool_core::SshSerialConfig> = Vec::new();
    for config in ports {
        let config = config.normalized();
        if config.validate().is_err() {
            continue;
        }
        let name = config.display_name();
        if let Some(existing) = sanitized
            .iter_mut()
            .find(|existing| existing.display_name() == name)
        {
            *existing = config;
        } else {
            sanitized.push(config);
        }
    }
    sanitized
}

fn legacy_field<T: serde::de::DeserializeOwned + Default>(
    value: &serde_json::Value,
    key: &str,
) -> T {
    serde_json::from_value(value.get(key).cloned().unwrap_or_default()).unwrap_or_default()
}

pub fn app_data_dir() -> PathBuf {
    #[cfg(target_os = "linux")]
    {
        dirs_next::data_dir()
            .map(|dir| dir.join("HardwareWorkbench"))
            .unwrap_or_else(app_dir)
    }
    #[cfg(not(target_os = "linux"))]
    {
        app_dir()
    }
}

pub fn app_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn legacy_theme_id(theme: &str) -> Option<&'static str> {
    match theme {
        "linear_dark" => Some("linear-dark"),
        "one_dark_pro" => Some("one-dark-pro"),
        "one_dark_pro_flat" => Some("one-dark-pro-flat"),
        "one_dark_pro_darker" => Some("one-dark-pro-darker"),
        "one_dark_pro_mix" => Some("one-dark-pro-mix"),
        "one_dark_pro_night_flat" => Some("one-dark-pro-night-flat"),
        "latte" => Some("catppuccin-latte"),
        "frappe" => Some("catppuccin-frappe"),
        "macchiato" => Some("catppuccin-macchiato"),
        "mocha" => Some("catppuccin-mocha"),
        _ => None,
    }
}

pub(crate) fn user_plugins_dir() -> PathBuf {
    app_data_dir().join("plugins")
}

pub fn user_themes_dir() -> PathBuf {
    app_data_dir().join("themes")
}

pub fn legacy_workspace_path() -> Option<PathBuf> {
    dirs_next::config_dir().map(|dir| dir.join("HardwareWorkbench").join("workspace.json"))
}

pub fn plugin_config_dir() -> PathBuf {
    dirs_next::config_dir()
        .map(|dir| dir.join("HardwareWorkbench").join("plugin-config"))
        .unwrap_or_else(|| PathBuf::from("plugin-config"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_line_ending_matches_legacy_none() {
        assert_eq!(AppSettings::default().line_ending, LineEnding::None);
    }

    #[test]
    fn connection_context_round_trips_and_migrates_from_legacy() {
        let settings = AppSettings {
            connection_mode: ConnectionMode::Ssh,
            selected_ssh_profile: Some("root@172.18.30.90".into()),
            ..Default::default()
        };
        let restored: AppSettings =
            serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(restored.connection_mode, ConnectionMode::Ssh);
        assert_eq!(
            restored.selected_ssh_profile.as_deref(),
            Some("root@172.18.30.90")
        );

        let legacy = serde_json::json!({
            "connection_mode": "ssh",
            "selected_ssh_profile": "root@172.18.30.90"
        });
        let migrated = AppSettings::from_legacy_workspace(&legacy);
        assert_eq!(migrated.connection_mode, ConnectionMode::Ssh);
        assert_eq!(
            migrated.selected_ssh_profile.as_deref(),
            Some("root@172.18.30.90")
        );

        let missing: AppSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(missing.connection_mode, ConnectionMode::Serial);
        assert_eq!(missing.selected_ssh_profile, None);
    }

    #[test]
    fn legacy_workspace_fields_are_migrated_and_sanitized() {
        let value = serde_json::json!({
            "baud_rate": "230400",
            "data_bits": "7",
            "stop_bits": "2",
            "parity": "even",
            "line_ending": "Lf",
            "monospace_font_size": 99.0,
            "terminal_max_entries": 1,
            "send_history": ["a", "b"],
            "port_aliases": {"COM2": "主控板"},
            "port_groups": {"COM2": "主板"},
            "port_profiles": {
                "COM2": {"baud_rate": "921600", "data_bits": "7", "stop_bits": "2", "parity": "odd"},
                "COM9": {"baud_rate": "bad", "data_bits": "9", "stop_bits": "3", "parity": "mark"}
            },
            "theme_path": "themes/linear.json"
        });
        let settings = AppSettings::from_legacy_workspace(&value);
        assert_eq!(settings.selected_port.as_deref(), None);
        assert_eq!(settings.baud_rate, "230400");
        assert_eq!(settings.data_bits, "7");
        assert_eq!(settings.stop_bits, "2");
        assert_eq!(settings.parity, "even");
        assert_eq!(settings.line_ending, LineEnding::Lf);
        assert_eq!(settings.monospace_font_size, MAX_FONT_SIZE);
        assert_eq!(settings.terminal_max_entries, MIN_ENTRIES);
        assert_eq!(settings.send_history, vec!["a", "b"]);
        assert_eq!(
            settings.port_aliases.get("COM2").map(String::as_str),
            Some("主控板")
        );
        assert_eq!(
            settings.port_groups.get("COM2").map(String::as_str),
            Some("主板")
        );
        let profile = settings.port_profiles.get("COM2").expect("legacy profile");
        assert_eq!(profile.baud_rate, "921600");
        assert_eq!(profile.data_bits, "7");
        assert_eq!(profile.stop_bits, "2");
        assert_eq!(profile.parity, "odd");
        let invalid = settings
            .port_profiles
            .get("COM9")
            .expect("sanitized profile");
        assert_eq!(invalid.baud_rate, DEFAULT_BAUD);
        assert_eq!(invalid.data_bits, "8");
        assert_eq!(invalid.stop_bits, "1");
        assert_eq!(invalid.parity, "none");
        assert_eq!(settings.theme_path.as_deref(), Some("themes/linear.json"));
    }

    #[test]
    fn ssh_ports_are_sanitized_deduplicated_and_round_trip() {
        let settings = AppSettings {
            ssh_ports: vec![
                tool_core::SshSerialConfig {
                    name: " 板端串口 ".into(),
                    host: " lab.local ".into(),
                    port: 2222,
                    username: " pi ".into(),
                    key_path: "  ~/.ssh/id_ed25519 ".into(),
                    remote_command: "  picocom -b 115200 /dev/ttyUSB0 ".into(),
                    password: None,
                    ..tool_core::SshSerialConfig::default()
                },
                tool_core::SshSerialConfig {
                    host: "-oProxyCommand=bad".into(),
                    ..tool_core::SshSerialConfig::default()
                },
                // 同名覆盖保留最后一份配置
                tool_core::SshSerialConfig {
                    name: "板端串口".into(),
                    host: "new.lab".into(),
                    port: 22,
                    username: "admin".into(),
                    ..tool_core::SshSerialConfig::default()
                },
                tool_core::SshSerialConfig {
                    host: "fallback.local".into(),
                    ..tool_core::SshSerialConfig::default()
                },
            ],
            ..AppSettings::default()
        };
        let settings = settings.sanitized();
        assert_eq!(settings.ssh_ports.len(), 2);
        assert_eq!(settings.ssh_ports[0].name, "板端串口");
        assert_eq!(settings.ssh_ports[0].host, "new.lab");
        assert_eq!(settings.ssh_ports[0].username, "admin");
        assert_eq!(settings.ssh_ports[1].display_name(), "fallback.local");
        let mut secret = settings.ssh_ports[0].clone();
        secret.password = Some("topsecret".into());
        assert!(!format!("{secret:?}").contains("topsecret"));
        let wire = serde_json::to_string(&secret).unwrap();
        assert!(wire.contains("topsecret"));
        let restored: tool_core::SshSerialConfig = serde_json::from_str(&wire).unwrap();
        assert_eq!(restored.password.as_deref(), Some("topsecret"));
        let mut in_memory = settings.clone();
        in_memory.ssh_ports[0] = secret.clone();
        let resanitized = in_memory.sanitized();
        assert_eq!(
            resanitized.ssh_ports[0].password.as_deref(),
            Some("topsecret")
        );
        let json = serde_json::to_value(&settings).unwrap();
        let restored: AppSettings = serde_json::from_value(json).unwrap();
        assert_eq!(restored.ssh_ports, settings.ssh_ports);
    }

    #[test]
    fn port_metadata_is_trimmed_clamped_and_pruned() {
        let long_alias = "温".repeat(MAX_PORT_ALIAS_CHARS + 10);
        let long_group = "组".repeat(MAX_PORT_GROUP_CHARS + 10);
        let settings = AppSettings {
            port_aliases: BTreeMap::from([
                (" COM2 ".into(), " 主控板 ".into()),
                ("COM3".into(), "   ".into()),
                ("COM4".into(), long_alias),
                ("  ".into(), "忽略".into()),
            ]),
            port_groups: BTreeMap::from([
                ("COM2".into(), " 主板 ".into()),
                ("COM3".into(), " ".into()),
                ("COM4".into(), long_group),
            ]),
            ..Default::default()
        }
        .sanitized();
        assert_eq!(
            settings.port_aliases.get("COM2").map(String::as_str),
            Some("主控板")
        );
        assert!(!settings.port_aliases.contains_key("COM3"));
        assert_eq!(
            settings
                .port_aliases
                .get("COM4")
                .map(|value| value.chars().count()),
            Some(MAX_PORT_ALIAS_CHARS)
        );
        assert!(!settings.port_aliases.contains_key(""));
        assert_eq!(
            settings.port_groups.get("COM2").map(String::as_str),
            Some("主板")
        );
        assert!(!settings.port_groups.contains_key("COM3"));
        assert_eq!(
            settings
                .port_groups
                .get("COM4")
                .map(|value| value.chars().count()),
            Some(MAX_PORT_GROUP_CHARS)
        );
    }

    #[test]
    fn switching_ports_saves_old_profile_and_restores_new_one() {
        let mut settings = AppSettings {
            baud_rate: "230400".into(),
            data_bits: "7".into(),
            stop_bits: "2".into(),
            parity: "even".into(),
            ..Default::default()
        };
        assert!(settings.switch_port_profile(Some("COM2"), "COM1").is_none());
        let saved = settings
            .port_profiles
            .get("COM2")
            .expect("old profile saved");
        assert_eq!(saved.baud_rate, "230400");
        assert_eq!(saved.parity, "even");

        settings.baud_rate = "9600".into();
        settings.data_bits = "8".into();
        settings.stop_bits = "1".into();
        settings.parity = "none".into();
        let restored = settings
            .switch_port_profile(Some("COM1"), "COM2")
            .expect("COM2 profile restored");
        assert_eq!(restored.baud_rate, "230400");
        assert_eq!(settings.baud_rate, "230400");
        assert_eq!(settings.data_bits, "7");
        assert_eq!(settings.stop_bits, "2");
        assert_eq!(settings.parity, "even");
    }

    #[test]
    fn invalid_settings_fall_back_to_defaults() {
        let settings = AppSettings {
            baud_rate: "abc".into(),
            parity: "mark".into(),
            monospace_font_size: 0.0,
            terminal_max_entries: 0,
            log_max_entries: usize::MAX,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(settings.baud_rate, DEFAULT_BAUD);
        assert_eq!(settings.parity, "none");
        assert_eq!(settings.monospace_font_size, MIN_FONT_SIZE);
        assert_eq!(settings.terminal_max_entries, MIN_ENTRIES);
        assert_eq!(settings.log_max_entries, MAX_ENTRIES);
        let invalid_serial = AppSettings {
            baud_rate: "0".into(),
            data_bits: "9".into(),
            stop_bits: "3".into(),
            ..Default::default()
        }
        .sanitized();
        assert_eq!(invalid_serial.baud_rate, default_baud());
        assert_eq!(invalid_serial.data_bits, default_data_bits());
        assert_eq!(invalid_serial.stop_bits, default_stop_bits());
    }

    #[test]
    fn network_proxy_url_is_trimmed_during_sanitization() {
        let settings = AppSettings {
            network_proxy_url: "  http://127.0.0.1:7890 \n".into(),
            ..Default::default()
        }
        .sanitized();
        assert_eq!(settings.network_proxy_url, "http://127.0.0.1:7890");
    }

    #[test]
    fn legacy_ui_theme_maps_to_builtin_theme_id() {
        let value = serde_json::json!({ "ui_theme": "latte" });
        let settings = AppSettings::from_legacy_workspace(&value);
        assert_eq!(settings.theme_path.as_deref(), Some("catppuccin-latte"));
    }

    #[test]
    fn ui_font_size_and_density_round_trip_and_sanitize() {
        let missing: AppSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(missing.ui_font_size, DEFAULT_UI_FONT_SIZE);
        assert_eq!(missing.ui_density, UiDensity::Comfortable);
        assert!(!missing.reduce_motion);
        assert_eq!(missing.window_material, WindowMaterial::Solid);

        let custom = AppSettings {
            ui_font_size: 14.5,
            ui_density: UiDensity::Compact,
            reduce_motion: true,
            window_material: WindowMaterial::Mica,
            ..Default::default()
        };
        let restored: AppSettings =
            serde_json::from_str(&serde_json::to_string(&custom).unwrap()).unwrap();
        assert_eq!(restored.ui_font_size, 14.5);
        assert_eq!(restored.ui_density, UiDensity::Compact);
        assert!(restored.reduce_motion);
        assert_eq!(restored.window_material, WindowMaterial::Mica);

        let clamped = AppSettings {
            ui_font_size: f32::NAN,
            monospace_font_size: 99.0,
            ..Default::default()
        }
        .sanitized();
        assert_eq!(clamped.ui_font_size, DEFAULT_UI_FONT_SIZE);
        assert_eq!(clamped.monospace_font_size, MAX_FONT_SIZE);
    }
}
