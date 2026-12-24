//! Nebula 设计令牌：颜色、字体与基础度量。
//!
//! 默认深色体系参考 Apple 深色系统层级：纯黑画布、分组纸面、系统蓝强调、
//! 低对比灰阶文字与细描边；其余内置主题通过同一套语义令牌覆盖。
//! 所有界面代码只引用这里的语义令牌，禁止在面板里硬编码色值或字号。

use gpui::{BoxShadow, Font, FontFallbacks, FontWeight, Pixels, Rgba, px, rgb, rgba};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::{LazyLock, RwLock};

/// 内置主题资源（与 egui 版共用同一批 JSON）。
const BUNDLED_THEMES: [(&str, &str, &str); 10] = [
    (
        "linear-dark",
        "Linear Dark",
        include_str!("../../../assets/themes/linear-dark.json"),
    ),
    (
        "one-dark-pro",
        "One Dark Pro",
        include_str!("../../../assets/themes/one-dark-pro.json"),
    ),
    (
        "one-dark-pro-flat",
        "One Dark Pro Flat",
        include_str!("../../../assets/themes/one-dark-pro-flat.json"),
    ),
    (
        "one-dark-pro-darker",
        "One Dark Pro Darker",
        include_str!("../../../assets/themes/one-dark-pro-darker.json"),
    ),
    (
        "one-dark-pro-mix",
        "One Dark Pro Mix",
        include_str!("../../../assets/themes/one-dark-pro-mix.json"),
    ),
    (
        "one-dark-pro-night-flat",
        "One Dark Pro Night Flat",
        include_str!("../../../assets/themes/one-dark-pro-night-flat.json"),
    ),
    (
        "catppuccin-latte",
        "Catppuccin Latte",
        include_str!("../../../assets/themes/catppuccin-latte.json"),
    ),
    (
        "catppuccin-frappe",
        "Catppuccin Frappé",
        include_str!("../../../assets/themes/catppuccin-frappe.json"),
    ),
    (
        "catppuccin-macchiato",
        "Catppuccin Macchiato",
        include_str!("../../../assets/themes/catppuccin-macchiato.json"),
    ),
    (
        "catppuccin-mocha",
        "Catppuccin Mocha",
        include_str!("../../../assets/themes/catppuccin-mocha.json"),
    ),
];

#[derive(Debug, Clone, Deserialize)]
struct ThemeFile {
    name: String,
    #[serde(default)]
    dark_mode: Option<bool>,
    #[serde(default)]
    base: Option<String>,
    #[serde(default)]
    colors: BTreeMap<String, String>,
    #[serde(default)]
    ui: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default)]
struct ActiveTheme {
    name: String,
    dark_mode: bool,
    overrides: HashMap<u32, Rgba>,
}

static ACTIVE_PALETTE: LazyLock<RwLock<Option<ActiveTheme>>> = LazyLock::new(|| RwLock::new(None));

#[derive(Debug, Clone, Copy)]
struct UiMetrics {
    font_size: f32,
    compact: bool,
}

impl Default for UiMetrics {
    fn default() -> Self {
        Self {
            font_size: 12.0,
            compact: false,
        }
    }
}

static UI_METRICS: LazyLock<RwLock<UiMetrics>> =
    LazyLock::new(|| RwLock::new(UiMetrics::default()));

/// 主题视觉缩略预览色板。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ThemePreview {
    pub dark_mode: bool,
    pub bg_app: Rgba,
    pub bg_panel: Rgba,
    pub bg_elevated: Rgba,
    pub border: Rgba,
    pub text_primary: Rgba,
    pub accent: Rgba,
    pub green: Rgba,
    pub amber: Rgba,
    pub red: Rgba,
}

/// 可选主题条目（用于设置页色卡网格）。
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeChoice {
    pub id: String,
    pub name: String,
    pub path: Option<std::path::PathBuf>,
    pub builtin: bool,
    pub preview: ThemePreview,
}

/// 解析 `#RRGGBB` / `#RRGGBBAA`。
pub fn parse_hex_color(value: &str) -> Result<Rgba, String> {
    let hex = value.trim().trim_start_matches('#');
    if !hex.is_ascii() || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(format!("无效颜色值：{value}"));
    }
    let parse = |range: std::ops::Range<usize>| -> Result<u32, String> {
        u32::from_str_radix(&hex[range], 16).map_err(|_| format!("无效颜色值：{value}"))
    };
    match hex.len() {
        6 => Ok(rgb((parse(0..2)? << 16)
            | (parse(2..4)? << 8)
            | parse(4..6)?)),
        8 => Ok(rgba(
            (parse(0..2)? << 24) | (parse(2..4)? << 16) | (parse(4..6)? << 8) | parse(6..8)?,
        )),
        _ => Err(format!("颜色必须是 #RRGGBB 或 #RRGGBBAA：{value}")),
    }
}

fn find_bundled(id: &str) -> Option<&'static str> {
    let normalized = id.replace('_', "-").to_ascii_lowercase();
    BUNDLED_THEMES
        .iter()
        .find(|(key, name, _)| {
            *key == id
                || *name == id
                || key.eq_ignore_ascii_case(&normalized)
                || name.eq_ignore_ascii_case(id)
        })
        .map(|(_, _, source)| *source)
}

/// 解析主题（支持 `base` 继承内置主题或已加载的父主题源码）。
fn parse_theme(source: &str, source_name: &str, depth: usize) -> Result<ThemeFile, String> {
    if depth > 4 {
        return Err(format!("主题继承层级过深：{source_name}"));
    }
    let theme: ThemeFile = serde_json::from_str(source)
        .map_err(|error| format!("解析主题 {source_name} 失败：{error}"))?;
    let Some(base) = theme.base.as_deref() else {
        return Ok(theme);
    };
    let Some(base_source) = find_bundled(base) else {
        return Err(format!(
            "主题 {source_name} 的 base `{base}` 不存在（仅支持继承内置主题名）"
        ));
    };
    let mut parent = parse_theme(base_source, base, depth + 1)?;
    parent.name = theme.name;
    parent.dark_mode = theme.dark_mode.or(parent.dark_mode);
    parent.colors.extend(theme.colors);
    parent.ui.extend(theme.ui);
    Ok(parent)
}

fn color_of(colors: &BTreeMap<String, String>, key: &str, fallback: u32) -> Rgba {
    colors
        .get(key)
        .and_then(|value| parse_hex_color(value).ok())
        .unwrap_or_else(|| rgb(fallback))
}

struct RawColors {
    bg_primary: Rgba,
    bg_deep: Rgba,
    bg_secondary: Rgba,
    bg_tertiary: Rgba,
    bg_card: Rgba,
    bg_input: Rgba,
    bg_hover: Rgba,
    text_primary: Rgba,
    text_white: Rgba,
    text_secondary: Rgba,
    text_dimmed: Rgba,
    border: Rgba,
    border_light: Rgba,
    separator_strong: Rgba,
    red: Rgba,
    green: Rgba,
    yellow: Rgba,
    blue: Rgba,
    purple: Rgba,
    cyan: Rgba,
    orange: Rgba,
    selection: Rgba,
}

fn validate_theme(theme: &ThemeFile) -> Result<(), String> {
    for (key, value) in &theme.colors {
        parse_hex_color(value).map_err(|error| format!("主题颜色 {key} {error}"))?;
    }
    for (key, value) in &theme.ui {
        parse_hex_color(value).map_err(|error| format!("主题界面颜色 {key} {error}"))?;
    }
    Ok(())
}

fn extract_colors(theme: &ThemeFile) -> RawColors {
    let colors = &theme.colors;
    let opt = |key: &str| -> Option<Rgba> {
        colors
            .get(key)
            .and_then(|value| parse_hex_color(value).ok())
    };
    let bg_primary = color_of(colors, "bg_primary", 0x0C0D0F);
    let bg_tertiary = color_of(colors, "bg_tertiary", 0x16171A);
    let text_primary = color_of(colors, "text_primary", 0xEEF1F8);
    let text_secondary = opt("text_secondary").unwrap_or(text_primary);
    let border = opt("border").unwrap_or(bg_tertiary);
    let border_light = opt("border_light").unwrap_or(border);
    RawColors {
        bg_primary,
        bg_deep: opt("bg_deep").unwrap_or(bg_primary),
        bg_secondary: color_of(colors, "bg_secondary", 0x111214),
        bg_tertiary,
        bg_card: opt("bg_card").unwrap_or(bg_primary),
        bg_input: opt("bg_input").unwrap_or(bg_primary),
        bg_hover: opt("bg_hover").unwrap_or(bg_tertiary),
        text_primary,
        text_white: opt("text_white").unwrap_or(text_primary),
        text_secondary,
        text_dimmed: opt("text_dimmed").unwrap_or(text_secondary),
        border,
        border_light,
        separator_strong: opt("separator_strong").unwrap_or(border_light),
        red: color_of(colors, "red", 0xF87171),
        green: color_of(colors, "green", 0x3DDC97),
        yellow: color_of(colors, "yellow", 0xF6C453),
        blue: color_of(colors, "blue", 0x7C8CFF),
        purple: color_of(colors, "purple", 0xB18CFF),
        cyan: color_of(colors, "cyan", 0x5EEAD4),
        orange: color_of(colors, "orange", 0xF2994A),
        selection: theme
            .ui
            .get("selection")
            .and_then(|value| parse_hex_color(value).ok())
            .unwrap_or(bg_tertiary),
    }
}

fn with_alpha(color: Rgba, alpha: f32) -> gpui::Hsla {
    let mut hsla: gpui::Hsla = color.into();
    hsla.a = alpha;
    hsla
}

fn insert_soft_overlays(overrides: &mut HashMap<u32, Rgba>, raw: &RawColors) {
    let _ = raw.text_white;
    let overlays = [
        (ACCENT_SOFT_BG, raw.blue, 0.12),
        (CYAN_SOFT_BG, raw.cyan, 0.10),
        (GREEN_SOFT_BG, raw.green, 0.10),
        (AMBER_SOFT_BG, raw.yellow, 0.10),
        (RED_SOFT_BG, raw.red, 0.10),
        (PURPLE_SOFT_BG, raw.purple, 0.10),
    ];
    for (token, color, alpha) in overlays {
        overrides.insert(token, with_alpha(color, alpha).into());
    }
}

fn build_palette(theme: &ThemeFile) -> Result<ActiveTheme, String> {
    validate_theme(theme)?;
    let raw = extract_colors(theme);
    let accent: gpui::Hsla = raw.blue.into();
    let accent_soft = {
        let mut c = accent;
        c.l = (c.l + 0.08).min(0.95);
        c.into()
    };
    let accent_deep = {
        let mut c = accent;
        c.l = (c.l - 0.12).max(0.05);
        c.into()
    };
    let mut faint: gpui::Hsla = raw.text_dimmed.into();
    faint.a *= 0.72;
    let mut overrides = HashMap::new();
    let semantic = [
        (BG_APP, raw.bg_deep),
        (BG_RAIL, raw.bg_primary),
        (BG_SIDEBAR, raw.bg_secondary),
        (BG_PANEL, raw.bg_card),
        (BG_ELEVATED, raw.bg_tertiary),
        (BG_HOVER, raw.bg_hover),
        (BG_SELECTED, raw.selection),
        (BG_INPUT, raw.bg_input),
        (BORDER_SUBTLE, raw.border),
        (BORDER, raw.border_light),
        (BORDER_STRONG, raw.separator_strong),
        (TEXT_PRIMARY, raw.text_primary),
        (TEXT_SECONDARY, raw.text_secondary),
        (TEXT_MUTED, raw.text_dimmed),
        (TEXT_FAINT, faint.into()),
        (ACCENT, raw.blue),
        (ACCENT_SOFT, accent_soft),
        (ACCENT_DEEP, accent_deep),
        (CYAN, raw.cyan),
        (GREEN, raw.green),
        (AMBER, raw.yellow),
        (RED, raw.red),
        (PURPLE, raw.purple),
        (PINK, raw.orange),
    ];
    for (token, color) in semantic {
        overrides.insert(token, color);
    }
    insert_soft_overlays(&mut overrides, &raw);
    Ok(ActiveTheme {
        name: theme.name.clone(),
        dark_mode: theme.dark_mode.unwrap_or(true),
        overrides,
    })
}

pub fn default_theme_preview() -> ThemePreview {
    ThemePreview {
        dark_mode: true,
        bg_app: rgb(BG_APP),
        bg_panel: rgb(BG_PANEL),
        bg_elevated: rgb(BG_ELEVATED),
        border: rgb(BORDER),
        text_primary: rgb(TEXT_PRIMARY),
        accent: rgb(ACCENT),
        green: rgb(GREEN),
        amber: rgb(AMBER),
        red: rgb(RED),
    }
}

fn preview_from_source(source: &str, name: &str) -> Result<ThemePreview, String> {
    let theme = parse_theme(source, name, 0)?;
    validate_theme(&theme)?;
    let raw = extract_colors(&theme);
    Ok(ThemePreview {
        dark_mode: theme.dark_mode.unwrap_or(true),
        bg_app: raw.bg_deep,
        bg_panel: raw.bg_card,
        bg_elevated: raw.bg_tertiary,
        border: raw.border_light,
        text_primary: raw.text_primary,
        accent: raw.blue,
        green: raw.green,
        amber: raw.yellow,
        red: raw.red,
    })
}

/// 应用一份主题 JSON 文本（支持 `base` 继承内置主题）。
pub fn apply_theme_text(source: &str, source_name: &str) -> Result<String, String> {
    let theme = parse_theme(source, source_name, 0)?;
    let palette = build_palette(&theme)?;
    let name = palette.name.clone();
    if let Ok(mut slot) = ACTIVE_PALETTE.write() {
        *slot = Some(palette);
    }
    Ok(name)
}

/// 从文件加载主题并应用。
pub fn apply_theme_file(path: &Path) -> Result<String, String> {
    let source = std::fs::read_to_string(path)
        .map_err(|error| format!("读取主题 {} 失败：{error}", path.display()))?;
    apply_theme_text(&source, &path.display().to_string())
}

/// 按内置 id 或主题名应用内置主题。
pub fn apply_builtin_theme(id: &str) -> Result<String, String> {
    let source = find_bundled(id).ok_or_else(|| format!("未知内置主题：{id}"))?;
    apply_theme_text(source, id)
}

/// 恢复默认 Nebula 调色板（不映射任何主题覆盖）。
pub fn reset_theme() {
    if let Ok(mut slot) = ACTIVE_PALETTE.write() {
        *slot = None;
    }
}

pub fn current_theme_name() -> Option<String> {
    ACTIVE_PALETTE
        .read()
        .ok()
        .and_then(|slot| slot.as_ref().map(|theme| theme.name.clone()))
}

pub fn active_theme_is_dark() -> bool {
    ACTIVE_PALETTE
        .read()
        .ok()
        .and_then(|slot| slot.as_ref().map(|theme| theme.dark_mode))
        .unwrap_or(true)
}

/// 枚举可选主题：内置主题 + 用户主题目录中的 JSON 文件，附带缩略色卡元数据。
pub fn discover_themes(user_dir: &Path) -> Vec<ThemeChoice> {
    let mut choices: Vec<ThemeChoice> = BUNDLED_THEMES
        .iter()
        .map(|(id, name, source)| ThemeChoice {
            id: (*id).to_owned(),
            name: (*name).to_owned(),
            path: None,
            builtin: true,
            preview: preview_from_source(source, id).unwrap_or_else(|_| default_theme_preview()),
        })
        .collect();
    if let Ok(entries) = std::fs::read_dir(user_dir) {
        let mut files: Vec<_> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("json"))
            })
            .collect();
        files.sort();
        for path in files {
            let source = std::fs::read_to_string(&path).ok();
            let name = source
                .as_deref()
                .and_then(|text| serde_json::from_str::<ThemeFile>(text).ok())
                .map(|theme| theme.name)
                .unwrap_or_else(|| {
                    path.file_stem()
                        .and_then(|stem| stem.to_str())
                        .unwrap_or("自定义主题")
                        .to_owned()
                });
            let preview = source
                .as_deref()
                .and_then(|text| preview_from_source(text, &name).ok())
                .unwrap_or_else(default_theme_preview);
            choices.push(ThemeChoice {
                id: path.display().to_string(),
                name,
                path: Some(path),
                builtin: false,
                preview,
            });
        }
    }
    choices
}

// ── 表面层级（Apple 深色系统层级：纯黑画布 + 分组纸面 + 系统蓝） ──
pub const BG_APP: u32 = 0x000000;
pub const BG_RAIL: u32 = 0x1C1C1E;
pub const BG_SIDEBAR: u32 = 0x1C1C1E;
pub const BG_PANEL: u32 = 0x1C1C1E;
pub const BG_ELEVATED: u32 = 0x2C2C2E;
pub const BG_HOVER: u32 = 0x3A3A3C;
pub const BG_SELECTED: u32 = 0x48484A;
pub const BG_INPUT: u32 = 0x2C2C2E;

// ── 描边 ──────────────────────────────────────────────────
pub const BORDER_SUBTLE: u32 = 0x343437;
pub const BORDER: u32 = 0x414145;
pub const BORDER_STRONG: u32 = 0x58585C;

// ── 文字 ──────────────────────────────────────────────────
pub const TEXT_PRIMARY: u32 = 0xF5F5F7;
pub const TEXT_SECONDARY: u32 = 0xA1A1A6;
pub const TEXT_MUTED: u32 = 0x8E8E93;
pub const TEXT_FAINT: u32 = 0x636366;

// ── 语义强调色 ────────────────────────────────────────────
pub const ACCENT: u32 = 0x0A84FF;
pub const ACCENT_SOFT: u32 = 0x1E8FFF;
pub const ACCENT_DEEP: u32 = 0x0071E3;
pub const CYAN: u32 = 0x64D2FF;
pub const GREEN: u32 = 0x30D158;
pub const AMBER: u32 = 0xFF9F0A;
pub const RED: u32 = 0xFF453A;
pub const PURPLE: u32 = 0xBF5AF2;
pub const PINK: u32 = 0xFF375F;

// ── 透明叠加 ──────────────────────────────────────────────
pub const ACCENT_SOFT_BG: u32 = 0x0A84FF26;
pub const CYAN_SOFT_BG: u32 = 0x64D2FF1F;
pub const GREEN_SOFT_BG: u32 = 0x30D1581F;
pub const AMBER_SOFT_BG: u32 = 0xFF9F0A1F;
pub const RED_SOFT_BG: u32 = 0xFF453A1F;
pub const PURPLE_SOFT_BG: u32 = 0xBF5AF21F;

/// 解析语义令牌或固定 hex 颜色：若当前激活了主题，则把已知令牌值映射为主题色。
pub fn c(hex: u32) -> Rgba {
    if let Ok(slot) = ACTIVE_PALETTE.read()
        && let Some(theme) = slot.as_ref()
        && let Some(color) = theme.overrides.get(&hex)
    {
        return *color;
    }
    rgb(hex)
}

/// 半透明叠加色；浅色主题下把中性白色叠加翻转为黑色叠加以保持对比。
pub fn a(rgba_hex: u32) -> Rgba {
    let rgb_part = (rgba_hex >> 8) & 0x00FF_FFFF;
    let alpha = rgba_hex & 0xFF;
    let light = ACTIVE_PALETTE
        .read()
        .ok()
        .and_then(|slot| slot.as_ref().map(|theme| !theme.dark_mode))
        .unwrap_or(false);
    if light && rgb_part == 0x00FF_FFFF && alpha > 0 {
        return rgba(alpha);
    }
    if let Ok(slot) = ACTIVE_PALETTE.read()
        && let Some(theme) = slot.as_ref()
        && let Some(color) = theme.overrides.get(&rgba_hex)
    {
        return *color;
    }
    rgba(rgba_hex)
}

/// 当前强调色的半透明覆盖，供选中、焦点与描边使用。
pub fn color_with_alpha(hex: u32, alpha: f32) -> Rgba {
    let mut color = c(hex);
    color.a = alpha.clamp(0.0, 1.0);
    color
}

pub fn accent_with_alpha(alpha: f32) -> Rgba {
    color_with_alpha(ACCENT, alpha)
}

pub fn window_root_bg(translucent: bool) -> Rgba {
    if translucent && active_theme_is_dark() {
        color_with_alpha(BG_APP, 0.78)
    } else {
        c(BG_APP)
    }
}

pub fn titlebar_bg(translucent: bool) -> Rgba {
    if translucent && active_theme_is_dark() {
        color_with_alpha(BG_PANEL, 0.86)
    } else {
        c(BG_PANEL)
    }
}

/// 明暗主题自适应的浮层投影。
pub fn popover_shadow() -> BoxShadow {
    let color = if active_theme_is_dark() {
        rgba(0x0000_00B0)
    } else {
        rgba(0x0F17_2A2E)
    };
    BoxShadow::new(px(0.), px(10.), color.into()).blur_radius(px(28.))
}

/// 明暗主题自适应的卡片轻投影。
pub fn card_shadow() -> BoxShadow {
    let color = if active_theme_is_dark() {
        rgba(0x0000_003A)
    } else {
        rgba(0x0F17_2A10)
    };
    BoxShadow::new(px(0.), px(2.), color.into()).blur_radius(px(10.))
}

/// 更新界面字号基准与紧凑排版偏好。
pub fn set_ui_metrics(font_size: f32, compact: bool) {
    if let Ok(mut metrics) = UI_METRICS.write() {
        metrics.font_size = font_size.clamp(11.0, 16.0);
        metrics.compact = compact;
    }
}

pub fn scale_ui_size(base: f32, font_size: f32) -> f32 {
    (base * (font_size.clamp(11.0, 16.0) / 12.0)).clamp(9.0, 32.0)
}

pub fn scale_density_space(base: f32, compact: bool) -> f32 {
    if compact {
        (base * 0.78).max(1.0)
    } else {
        base
    }
}

/// 按当前 UI 字号缩放字体大小（基准 `12px` = `1.0x`）。
pub fn ui_text_px(base: f32) -> Pixels {
    let size = UI_METRICS
        .read()
        .map(|metrics| metrics.font_size)
        .unwrap_or(12.0);
    px(scale_ui_size(base, size))
}

/// 按当前排版密度缩放内边距与间距。
pub fn density_px(base: f32) -> Pixels {
    let compact = UI_METRICS
        .read()
        .map(|metrics| metrics.compact)
        .unwrap_or(false);
    px(scale_density_space(base, compact))
}

/// 界面字体：Windows 使用系统 Segoe UI，其它平台使用随包分发的 Noto Sans SC；
/// 中文与常见 Linux 字体均列入回退，缺字时不会退回到不可控的默认字形。
pub fn ui_font(weight: FontWeight) -> Font {
    let (family, fallbacks): (&str, Vec<&str>) = if cfg!(windows) {
        (
            "Segoe UI",
            vec![
                "Microsoft YaHei UI",
                "Microsoft YaHei",
                "Noto Sans SC",
                "PingFang SC",
                "Noto Sans CJK SC",
            ],
        )
    } else {
        (
            "Noto Sans SC",
            vec![
                "Noto Sans CJK SC",
                "Segoe UI",
                "PingFang SC",
                "DejaVu Sans",
                "Liberation Sans",
            ],
        )
    };
    Font {
        family: family.into(),
        fallbacks: Some(FontFallbacks::from_fonts(
            fallbacks.into_iter().map(Into::into).collect(),
        )),
        weight,
        ..Default::default()
    }
}

/// 等宽字体：Windows 使用 Cascadia Mono，其它平台使用随包 JetBrains Mono；
/// 中文回退统一指向随包 Noto Sans SC，避免 Linux 上出现方框。
pub fn mono_font(weight: FontWeight) -> Font {
    let (family, fallbacks): (&str, Vec<&str>) = if cfg!(windows) {
        (
            "Cascadia Mono",
            vec![
                "Consolas",
                "JetBrainsMono NFM",
                "JetBrains Mono",
                "Noto Sans SC",
                "Microsoft YaHei UI",
            ],
        )
    } else {
        (
            "JetBrainsMono NFM",
            vec![
                "JetBrains Mono",
                "Noto Sans SC",
                "Noto Sans CJK SC",
                "DejaVu Sans Mono",
                "Liberation Mono",
            ],
        )
    };
    Font {
        family: family.into(),
        fallbacks: Some(FontFallbacks::from_fonts(
            fallbacks.into_iter().map(Into::into).collect(),
        )),
        weight,
        ..Default::default()
    }
}

pub const RADIUS_SM: f32 = 6.0;
pub const RADIUS_MD: f32 = 10.0;
pub const RADIUS_LG: f32 = 14.0;

pub fn lerp_rgba(from: Rgba, to: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: from.r + (to.r - from.r) * t,
        g: from.g + (to.g - from.g) * t,
        b: from.b + (to.b - from.b) * t,
        a: from.a + (to.a - from.a) * t,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_base_inheritance_resolves_bundled_overrides() {
        let theme = parse_theme(
            r##"{"name":"Test","base":"one_dark_pro","colors":{"bg_deep":"#112233"}}"##,
            "test",
            0,
        )
        .expect("theme should parse");
        let palette = build_palette(&theme).expect("palette should build");
        assert_eq!(palette.name, "Test");
        assert!(palette.dark_mode);
        let mapped = palette.overrides.get(&BG_APP).copied().expect("mapped bg");
        assert_eq!(mapped, rgb(0x112233));
        // 未覆盖的 base 颜色仍需来自 One Dark Pro。
        assert_eq!(
            palette.overrides.get(&TEXT_PRIMARY),
            Some(&color_of(&theme.colors, "text_primary", 0))
        );
    }

    #[test]
    fn applying_builtin_theme_maps_tokens() {
        reset_theme();
        let before = c(BG_APP);
        apply_builtin_theme("catppuccin-latte").expect("latte should load");
        let after = c(BG_APP);
        assert_ne!(after, before);
        assert_eq!(after, parse_hex_color("#DCE0E8").unwrap());
        assert!(!active_theme_is_dark());
        reset_theme();
        assert_eq!(c(BG_APP), before);
    }

    #[test]
    fn invalid_theme_color_is_rejected() {
        let theme = ThemeFile {
            name: "Bad".into(),
            dark_mode: Some(true),
            base: None,
            colors: [("bg_deep".into(), "not-a-color".into())]
                .into_iter()
                .collect(),
            ui: BTreeMap::new(),
        };
        assert!(build_palette(&theme).is_err());
        assert!(parse_hex_color("#GG0000").is_err());
        assert!(parse_hex_color("#112233").is_ok());
        assert!(parse_hex_color("#11223344").is_ok());
    }

    #[test]
    fn non_ascii_hex_color_is_rejected_without_panicking() {
        assert!(parse_hex_color("红色").is_err());
        assert!(parse_hex_color("#红色ab").is_err());
        assert!(parse_hex_color("红色ab").is_err());
        assert!(parse_hex_color("#1122３3").is_err());
    }

    #[test]
    fn theme_discovery_populates_dark_and_light_previews() {
        let choices = discover_themes(Path::new("."));
        assert!(choices.len() >= 10);
        let latte = choices
            .iter()
            .find(|choice| choice.id == "catppuccin-latte")
            .expect("latte bundled");
        assert!(!latte.preview.dark_mode);
        let linear = choices
            .iter()
            .find(|choice| choice.id == "linear-dark")
            .expect("linear-dark bundled");
        assert!(linear.preview.dark_mode);
        assert_ne!(latte.preview.bg_app, linear.preview.bg_app);
    }

    #[test]
    fn ui_size_and_density_helpers_scale_cleanly() {
        assert_eq!(scale_ui_size(12.0, 12.0), 12.0);
        assert!((scale_ui_size(12.0, 15.0) - 15.0).abs() < 0.001);
        assert_eq!(scale_density_space(10.0, false), 10.0);
        assert!((scale_density_space(10.0, true) - 7.8).abs() < 0.01);
    }

    #[test]
    fn lerp_rgba_interpolates_channels_and_clamps() {
        let a = rgba(0x0000_0000);
        let b = rgba(0xFFFF_FFFF);
        assert_eq!(lerp_rgba(a, b, -0.5), a);
        assert_eq!(lerp_rgba(a, b, 1.5), b);
        let mid = lerp_rgba(a, b, 0.5);
        assert!((mid.r - 0.5).abs() < 1e-4);
        assert!((mid.a - 0.5).abs() < 1e-4);
    }
}
