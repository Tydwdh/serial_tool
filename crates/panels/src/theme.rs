//! 主题注册表与全局调色板：内置/用户主题继承、覆盖与损坏隔离。

use egui::Color32;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU8, Ordering};

mod custom;

pub use custom::*;

/// 可选界面配色。Linear Dark 是默认主题；One Dark Pro 系列取自官方 VS Code 主题，
/// Catppuccin 配色取自官方调色板库。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AppTheme {
    #[default]
    LinearDark,
    OneDarkPro,
    OneDarkProFlat,
    OneDarkProDarker,
    OneDarkProMix,
    OneDarkProNightFlat,
    Custom,
    Latte,
    Frappe,
    Macchiato,
    Mocha,
}

impl AppTheme {
    /// 可选中的内置主题。枚举里的 `Custom` 只在加载用户主题文件后才成为当前主题，
    /// 本身不对应任何内置配色，因此不出现在这份列表里。
    pub const ALL: [Self; 10] = [
        Self::LinearDark,
        Self::OneDarkPro,
        Self::OneDarkProFlat,
        Self::OneDarkProDarker,
        Self::OneDarkProMix,
        Self::OneDarkProNightFlat,
        Self::Latte,
        Self::Frappe,
        Self::Macchiato,
        Self::Mocha,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::LinearDark => "Linear Dark（默认）",
            Self::OneDarkPro => "One Dark Pro",
            Self::OneDarkProFlat => "One Dark Pro Flat",
            Self::OneDarkProDarker => "One Dark Pro Darker",
            Self::OneDarkProMix => "One Dark Pro Mix",
            Self::OneDarkProNightFlat => "One Dark Pro Night Flat",
            Self::Custom => "自定义 JSON 主题",
            Self::Latte => "Catppuccin Latte（浅色）",
            Self::Frappe => "Catppuccin Frappé（柔和深色）",
            Self::Macchiato => "Catppuccin Macchiato（深色）",
            Self::Mocha => "Catppuccin Mocha（深色）",
        }
    }

    pub const fn description(self) -> &'static str {
        match self {
            Self::LinearDark => "近黑画布、紫色强调与紧凑控件，Linear 风格",
            Self::OneDarkPro => "经典编辑器深色配色，高对比且适合长时间工作",
            Self::OneDarkProFlat => "扁平层级、减少区域明暗差异",
            Self::OneDarkProDarker => "更深的 #23272e 编辑区背景",
            Self::OneDarkProMix => "默认编辑区搭配更深的工具栏与标签栏",
            Self::OneDarkProNightFlat => "最深的 #16191d 夜间编辑区背景",
            Self::Custom => "从 themes 目录加载的自定义 JSON 配色",
            Self::Latte => "明亮、低疲劳的浅色界面",
            Self::Frappe => "柔和、偏灰蓝的深色界面",
            Self::Macchiato => "对比适中的暖调深色界面",
            Self::Mocha => "对比鲜明的深紫蓝界面",
        }
    }

    pub const fn is_dark(self) -> bool {
        !matches!(self, Self::Latte)
    }

    const fn from_index(index: u8) -> Self {
        match index {
            0 => Self::LinearDark,
            1 => Self::OneDarkPro,
            2 => Self::OneDarkProFlat,
            3 => Self::OneDarkProDarker,
            4 => Self::OneDarkProMix,
            5 => Self::OneDarkProNightFlat,
            6 => Self::Latte,
            7 => Self::Frappe,
            8 => Self::Macchiato,
            9 => Self::Mocha,
            _ => Self::Custom,
        }
    }

    const fn index(self) -> u8 {
        match self {
            Self::LinearDark => 0,
            Self::OneDarkPro => 1,
            Self::OneDarkProFlat => 2,
            Self::OneDarkProDarker => 3,
            Self::OneDarkProMix => 4,
            Self::OneDarkProNightFlat => 5,
            Self::Latte => 6,
            Self::Frappe => 7,
            Self::Macchiato => 8,
            Self::Mocha => 9,
            Self::Custom => 10,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct ThemeColors {
    base: Color32,
    mantle: Color32,
    crust: Color32,
    card: Color32,
    input: Color32,
    surface0: Color32,
    surface1: Color32,
    surface2: Color32,
    overlay0: Color32,
    overlay1: Color32,
    text: Color32,
    text_white: Color32,
    subtext0: Color32,
    subtext1: Color32,
    red: Color32,
    green: Color32,
    yellow: Color32,
    blue: Color32,
    mauve: Color32,
    teal: Color32,
    peach: Color32,
}

#[derive(Clone, Copy, Default)]
struct ThemeUi {
    selection: Option<Color32>,
    active: Option<Color32>,
    tab_bar_background: Option<Color32>,
    tab_bar_border: Option<Color32>,
    tab_active_background: Option<Color32>,
    tab_active_border: Option<Color32>,
    tab_active_foreground: Option<Color32>,
    tab_inactive_background: Option<Color32>,
    tab_inactive_foreground: Option<Color32>,
    toggle_selected_background: Option<Color32>,
    toggle_selected_foreground: Option<Color32>,
    toggle_selected_border: Option<Color32>,
}

static ACTIVE_THEME: AtomicU8 = AtomicU8::new(AppTheme::OneDarkPro.index());

pub fn active_theme() -> AppTheme {
    AppTheme::from_index(ACTIVE_THEME.load(Ordering::Relaxed))
}

pub fn set_active_theme(theme: AppTheme) {
    ACTIVE_THEME.store(theme.index(), Ordering::Relaxed);
}

/// 测试专用：调色板是**进程级全局**（`ACTIVE_THEME` + `CUSTOM_THEME`），而 cargo 在同一个
/// 测试二进制里默认多线程跑用例。于是"先算出颜色、之后再和 `theme::*()` 比对"的用例
/// （gauge 的 `parse_zones_basic`、`value_color`）会和"切换主题"的用例互相踩。
///
/// 这不是理论风险，量过：同一个测试二进制以 `--test-threads=16` 连跑 40 次，
/// 加锁前红 **6** 次（`catppuccin_variants_use_the_official_egui_surface_hierarchy`
/// 断言到 `#21252B`，那是 one_dark_pro 的表面色，不是它自己刚设的 Mocha `#1C2026`），
/// 加锁后 **0** 次。空闲机器上单跑整套很难碰到（15 次里 0 次），所以这条守卫的
/// 依据是上面那组带负载的对照，不是"跑了几遍都绿"。
/// CI 的 `Test & Lint` 在同一批代码上红过一次、七分钟后重跑又绿，就是同一件事。
/// 碰主题状态的用例一律先取这把锁。
#[cfg(test)]
pub(crate) static THEME_GLOBAL_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
pub(crate) fn lock_theme_globals() -> std::sync::MutexGuard<'static, ()> {
    THEME_GLOBAL_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn colors() -> ThemeColors {
    if let Ok(custom) = custom_theme_store().read()
        && let Some(custom) = custom.as_ref()
    {
        return custom.colors;
    }
    ThemeColors::default()
}

fn ui() -> ThemeUi {
    if let Ok(custom) = custom_theme_store().read()
        && let Some(custom) = custom.as_ref()
    {
        return custom.ui;
    }
    ThemeUi::default()
}

pub fn active_theme_is_dark() -> bool {
    if active_theme() == AppTheme::Custom {
        custom_theme_is_dark()
    } else {
        active_theme().is_dark()
    }
}

/// Catppuccin 的四个内置主题使用其官方 egui `Visuals` 映射。
pub fn is_catppuccin() -> bool {
    matches!(
        active_theme(),
        AppTheme::Latte | AppTheme::Frappe | AppTheme::Macchiato | AppTheme::Mocha
    )
}

fn is_one_dark_family() -> bool {
    matches!(
        active_theme(),
        AppTheme::OneDarkPro
            | AppTheme::OneDarkProFlat
            | AppTheme::OneDarkProDarker
            | AppTheme::OneDarkProMix
            | AppTheme::OneDarkProNightFlat
    )
}

fn parse_hex_color(value: &str) -> Result<Color32, String> {
    let hex = value.trim().trim_start_matches('#');
    let parse = |range: std::ops::Range<usize>| {
        u8::from_str_radix(&hex[range], 16).map_err(|_| format!("无效颜色值：{value}"))
    };
    match hex.len() {
        6 => Ok(Color32::from_rgb(parse(0..2)?, parse(2..4)?, parse(4..6)?)),
        8 => Ok(Color32::from_rgba_unmultiplied(
            parse(0..2)?,
            parse(2..4)?,
            parse(4..6)?,
            parse(6..8)?,
        )),
        _ => Err(format!("颜色必须是 #RRGGBB 或 #RRGGBBAA：{value}")),
    }
}

fn apply_color_override(colors: &mut ThemeColors, key: &str, value: &str) -> Result<(), String> {
    let color = parse_hex_color(value)?;
    match key {
        "bg_primary" => colors.base = color,
        "bg_secondary" => colors.mantle = color,
        "bg_deep" => colors.crust = color,
        "bg_tertiary" => colors.surface0 = color,
        "bg_card" => colors.card = color,
        "bg_input" => colors.input = color,
        "bg_hover" => colors.surface1 = color,
        "border" => colors.surface2 = color,
        "border_light" | "separator" => colors.overlay0 = color,
        "separator_strong" => colors.overlay1 = color,
        "text_primary" => colors.text = color,
        "text_white" => colors.text_white = color,
        "text_dimmed" => colors.subtext0 = color,
        "text_secondary" => colors.subtext1 = color,
        "red" => colors.red = color,
        "green" => colors.green = color,
        "yellow" => colors.yellow = color,
        "blue" => colors.blue = color,
        "purple" => colors.mauve = color,
        "cyan" => colors.teal = color,
        "orange" => colors.peach = color,
        unknown => return Err(format!("不支持的主题颜色字段：{unknown}")),
    }
    Ok(())
}

fn apply_ui_override(ui: &mut ThemeUi, key: &str, value: &str) -> Result<(), String> {
    let color = parse_hex_color(value)?;
    match key {
        "selection" => ui.selection = Some(color),
        "active" => ui.active = Some(color),
        "tab_bar_background" => ui.tab_bar_background = Some(color),
        "tab_bar_border" => ui.tab_bar_border = Some(color),
        "tab_active_background" => ui.tab_active_background = Some(color),
        "tab_active_border" => ui.tab_active_border = Some(color),
        "tab_active_foreground" => ui.tab_active_foreground = Some(color),
        "tab_inactive_background" => ui.tab_inactive_background = Some(color),
        "tab_inactive_foreground" => ui.tab_inactive_foreground = Some(color),
        "toggle_selected_background" => ui.toggle_selected_background = Some(color),
        "toggle_selected_foreground" => ui.toggle_selected_foreground = Some(color),
        "toggle_selected_border" => ui.toggle_selected_border = Some(color),
        unknown => return Err(format!("不支持的主题 UI 字段：{unknown}")),
    }
    Ok(())
}

fn translucent(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

fn mix_color(from: Color32, to: Color32, amount: f32) -> Color32 {
    let mix_channel = |a: u8, b: u8| {
        (a as f32 + (b as f32 - a as f32) * amount)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    Color32::from_rgba_unmultiplied(
        mix_channel(from.r(), to.r()),
        mix_channel(from.g(), to.g()),
        mix_channel(from.b(), to.b()),
        mix_channel(from.a(), to.a()),
    )
}

// 背景层级
pub fn bg_deep() -> Color32 {
    colors().crust
}
pub fn bg_primary() -> Color32 {
    colors().base
}
pub fn bg_secondary() -> Color32 {
    colors().mantle
}
pub fn bg_tertiary() -> Color32 {
    colors().surface0
}
pub fn surface1() -> Color32 {
    colors().surface1
}
pub fn surface2() -> Color32 {
    colors().surface2
}
pub fn overlay1() -> Color32 {
    colors().overlay1
}
pub fn bg_card() -> Color32 {
    colors().card
}
pub fn bg_input() -> Color32 {
    colors().input
}
pub fn bg_selection() -> Color32 {
    ui().selection
        .unwrap_or_else(|| translucent(colors().blue, 100))
}
pub fn bg_hover() -> Color32 {
    let colors = colors();
    if active_theme() == AppTheme::Latte {
        colors.surface2
    } else {
        colors.surface1
    }
}

// 文本层级
pub fn text_primary() -> Color32 {
    let colors = colors();
    if is_one_dark_family() {
        mix_color(colors.text, colors.text_white, 0.18)
    } else {
        colors.text
    }
}
pub fn text_secondary() -> Color32 {
    let colors = colors();
    if is_one_dark_family() {
        mix_color(colors.subtext1, colors.text, 0.30)
    } else {
        colors.subtext1
    }
}
pub fn text_dimmed() -> Color32 {
    let colors = colors();
    if is_one_dark_family() {
        mix_color(colors.subtext0, colors.text, 0.24)
    } else {
        colors.subtext0
    }
}
pub fn text_white() -> Color32 {
    colors().text_white
}

// 语义色
pub fn red() -> Color32 {
    colors().red
}
pub fn green() -> Color32 {
    colors().green
}
pub fn yellow() -> Color32 {
    colors().yellow
}
pub fn blue() -> Color32 {
    colors().blue
}
pub fn purple() -> Color32 {
    colors().mauve
}
pub fn cyan() -> Color32 {
    colors().teal
}
pub fn orange() -> Color32 {
    colors().peach
}

// 卡片、控件、边框
pub fn widget_hover() -> Color32 {
    bg_hover()
}
pub fn widget_active_weak() -> Color32 {
    ui().active.unwrap_or_else(|| translucent(blue(), 95))
}
pub fn widget_open() -> Color32 {
    bg_hover()
}
pub fn scrollbar() -> Color32 {
    let colors = colors();
    if active_theme() == AppTheme::Latte {
        colors.surface0
    } else {
        colors.surface1
    }
}
pub fn border() -> Color32 {
    let colors = colors();
    if is_one_dark_family() {
        colors.overlay0
    } else {
        colors.surface2
    }
}
pub fn border_light() -> Color32 {
    let colors = colors();
    if is_one_dark_family() {
        colors.overlay1
    } else {
        colors.overlay0
    }
}
pub fn separator() -> Color32 {
    colors().overlay0
}
pub fn separator_strong() -> Color32 {
    colors().overlay1
}
pub fn nav_highlight() -> Color32 {
    translucent(blue(), 70)
}

/// 编辑器标签遵循 VS Code 的层级：激活标签融入编辑区，未激活标签融入标签栏。
pub fn tab_bar_bg() -> Color32 {
    ui().tab_bar_background.unwrap_or_else(bg_secondary)
}

pub fn tab_bar_outline() -> Color32 {
    ui().tab_bar_border.unwrap_or(Color32::TRANSPARENT)
}

pub fn tab_active_bg() -> Color32 {
    ui().tab_active_background.unwrap_or_else(bg_primary)
}

pub fn tab_active_outline() -> Color32 {
    ui().tab_active_border.unwrap_or(Color32::TRANSPARENT)
}

pub fn tab_active_text() -> Color32 {
    ui().tab_active_foreground.unwrap_or_else(text_white)
}

pub fn tab_inactive_bg() -> Color32 {
    ui().tab_inactive_background.unwrap_or_else(tab_bar_bg)
}

pub fn tab_inactive_text() -> Color32 {
    ui().tab_inactive_foreground.unwrap_or_else(text_secondary)
}

/// 持久开关（例如搜索栏 `Aa`）的启用态，独立于半透明的文本选区色。
pub fn toggle_selected_bg() -> Color32 {
    ui().toggle_selected_background
        .unwrap_or_else(|| translucent(blue(), 180))
}

pub fn toggle_selected_text() -> Color32 {
    ui().toggle_selected_foreground.unwrap_or_else(text_white)
}

pub fn toggle_selected_border() -> Color32 {
    ui().toggle_selected_border.unwrap_or_else(blue)
}

pub fn chart_colors() -> [Color32; 6] {
    [green(), blue(), yellow(), red(), purple(), cyan()]
}
pub fn chart_grid() -> Color32 {
    colors().surface1
}
pub fn chart_crosshair() -> Color32 {
    colors().overlay1
}
pub fn chart_tooltip_bg() -> Color32 {
    colors().mantle
}
pub fn attitude_body() -> Color32 {
    yellow()
}
pub fn attitude_body_edge() -> Color32 {
    orange()
}
pub fn attitude_axis_x() -> Color32 {
    red()
}
pub fn attitude_axis_y() -> Color32 {
    green()
}
pub fn attitude_axis_z() -> Color32 {
    blue()
}
pub fn gauge_arc() -> Color32 {
    colors().surface2
}
pub fn gauge_value() -> Color32 {
    cyan()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn active_theme_selects_the_expected_palette_colors() {
        let _theme = lock_theme_globals();
        let saved = active_theme();

        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/themes");
        load_builtin_theme(AppTheme::OneDarkPro, &root).expect("bundled One Dark Pro loads");
        set_active_theme(AppTheme::OneDarkPro);
        assert_eq!(bg_primary(), Color32::from_rgb(35, 39, 47));
        assert_eq!(bg_card(), Color32::from_rgb(38, 43, 53));
        assert_eq!(bg_input(), Color32::from_rgb(31, 36, 45));
        assert_eq!(tab_active_bg(), Color32::from_rgb(40, 44, 52));
        assert_eq!(tab_inactive_bg(), Color32::from_rgb(33, 37, 43));
        assert_eq!(tab_active_outline(), Color32::TRANSPARENT);
        assert_eq!(tab_active_text(), Color32::from_rgb(220, 220, 220));

        load_builtin_theme(AppTheme::LinearDark, &root).expect("bundled Linear Dark loads");
        set_active_theme(AppTheme::LinearDark);
        assert_eq!(bg_primary(), Color32::from_rgb(12, 13, 15));
        assert_eq!(bg_deep(), Color32::from_rgb(8, 9, 10));
        assert_eq!(blue(), Color32::from_rgb(0x5e, 0x6a, 0xd2));
        assert_eq!(text_primary(), Color32::from_rgb(0xf7, 0xf8, 0xf8));

        load_builtin_theme(AppTheme::Latte, &root).expect("bundled Latte loads");
        set_active_theme(AppTheme::Latte);
        assert_eq!(bg_primary(), Color32::from_rgb(239, 241, 245));
        assert_eq!(blue(), Color32::from_rgb(30, 102, 245));

        set_active_theme(saved);
    }

    #[test]
    fn themes_expose_linear_one_dark_and_all_catppuccin_choices() {
        assert_eq!(AppTheme::ALL.len(), 10);
        assert_eq!(AppTheme::default(), AppTheme::LinearDark);
        assert!(!AppTheme::Latte.is_dark());
        assert!(AppTheme::LinearDark.is_dark());
        assert!(AppTheme::OneDarkPro.is_dark());
    }

    #[test]
    fn color_mix_moves_each_channel_towards_target() {
        let mixed = mix_color(
            Color32::from_rgb(80, 100, 120),
            Color32::from_rgb(180, 200, 220),
            0.25,
        );
        assert_eq!(mixed, Color32::from_rgb(105, 125, 145));
    }

    #[test]
    fn every_bundled_theme_file_loads() {
        let _theme = lock_theme_globals();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/themes");
        for theme in AppTheme::ALL {
            load_builtin_theme(theme, &root).expect("bundled theme should parse");
            assert_ne!(bg_primary(), Color32::TRANSPARENT);
        }
        for (_, source) in BUNDLED_THEME_FILES {
            let document: ThemeFile = serde_json::from_str(source).expect("versioned theme JSON");
            assert_eq!(document.schema_version, CURRENT_SCHEMA_VERSION);
        }
    }

    #[test]
    fn catppuccin_variants_use_the_official_egui_surface_hierarchy() {
        let _theme = lock_theme_globals();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/themes");
        for theme in [
            AppTheme::Latte,
            AppTheme::Frappe,
            AppTheme::Macchiato,
            AppTheme::Mocha,
        ] {
            load_builtin_theme(theme, &root).expect("bundled Catppuccin theme loads");
            set_active_theme(theme);
            assert!(is_catppuccin());
            assert_eq!(tab_active_bg(), bg_primary());
            assert_eq!(tab_inactive_bg(), bg_secondary());
            assert_eq!(tab_active_outline(), Color32::TRANSPARENT);
        }
    }

    #[test]
    fn custom_theme_colors_override_the_selected_base() {
        let file: ThemeFile = serde_json::from_str(
            r##"{
                "name": "Custom",
                "base": "one_dark_pro_darker",
                "colors": { "bg_primary": "#010203", "bg_secondary": "#1E2227", "blue": "#040506" }
            }"##,
        )
        .expect("valid custom theme JSON");
        let mut colors = ThemeColors::default();
        for (key, value) in &file.colors {
            apply_color_override(&mut colors, key, value).expect("valid color override");
        }
        assert_eq!(colors.base, Color32::from_rgb(1, 2, 3));
        assert_eq!(colors.blue, Color32::from_rgb(4, 5, 6));
        assert_eq!(colors.mantle, Color32::from_rgb(30, 34, 39));
    }

    #[test]
    fn legacy_theme_is_accepted_but_future_schema_is_rejected() {
        let legacy = r##"{
            "name": "Legacy",
            "dark_mode": false,
            "colors": { "bg_primary": "#101112" }
        }"##;
        let legacy_theme = parse_theme_source(legacy, "legacy.json", 0)
            .expect("legacy（无 schema_version）主题必须被接受");
        // 原来这里只有 `is_ok()`：回归成"解析通过但一个颜色都没落"照样绿，而用户看到的就是
        // 换了个主题结果全是默认色。`custom_theme_colors_override_the_selected_base` 钉的是
        // 映射表本身（直接调 `apply_color_override`），**不覆盖**"没有 base 的 legacy 文档
        // 能不能走到这张表"，所以这里补的是 `parse_theme_source` 整条路径。
        assert_eq!(
            legacy_theme.colors.base,
            Color32::from_rgb(0x10, 0x11, 0x12),
            "legacy 的 bg_primary 没有落进 colors.base"
        );
        assert!(
            !legacy_theme.dark_mode,
            "legacy 的 dark_mode: false 没被读出来（夹具刻意用 false：无 base 时 \
             inherited_dark 本身就是 true，写 true 就看不出这个字段有没有被忽略）"
        );

        let future = r##"{
            "schema_version": 99,
            "name": "Future",
            "colors": {}
        }"##;
        assert!(parse_theme_source(future, "future.json", 0).is_err());
    }

    #[test]
    fn missing_card_input_and_text_white_fall_back_to_family_solids() {
        // 无 base 时所有颜色从 `ThemeColors::default()` 起步（`derive(Default)` → 全 0，
        // 即 `Color32::TRANSPARENT`）；JSON 没写到的 card/input/text_white 会保持透明，
        // 直接渲染就是卡片/输入框透明的窟窿。这条钉的是 `parse_theme_source` 末尾那三行
        // 「回落到同族实色」——`custom_theme_colors_override_the_selected_base` 钉的是映射表
        // 本身（直接调 `apply_color_override`），覆盖不到这段回落。
        let unsupplied = r##"{
            "name": "Fallback",
            "colors": {
                "bg_secondary": "#111213",
                "bg_tertiary": "#212223",
                "text_primary": "#313233"
            }
        }"##;
        let theme =
            parse_theme_source(unsupplied, "fallback.json", 0).expect("legacy 主题必须被接受");
        assert_eq!(
            theme.colors.card,
            Color32::from_rgb(0x11, 0x12, 0x13),
            "没写 bg_card 时应回落到同族的 bg_secondary（mantle），而不是透明窟窿"
        );
        assert_eq!(
            theme.colors.input,
            Color32::from_rgb(0x21, 0x22, 0x23),
            "没写 bg_input 时应回落到同族的 bg_tertiary（surface0）"
        );
        assert_eq!(
            theme.colors.text_white,
            Color32::from_rgb(0x31, 0x32, 0x33),
            "没写 text_white 时应回落到同族的 text_primary（text）"
        );

        // 反向：显式写了的键不许被回落覆盖（回落条件必须是「仍为 TRANSPARENT」）。
        let explicit = r##"{
            "name": "Explicit",
            "colors": { "bg_card": "#414243" }
        }"##;
        let theme =
            parse_theme_source(explicit, "explicit.json", 0).expect("legacy 主题必须被接受");
        assert_eq!(
            theme.colors.card,
            Color32::from_rgb(0x41, 0x42, 0x43),
            "显式写了 bg_card 时必须保留用户值"
        );
    }

    #[test]
    fn legacy_theme_file_is_migrated_and_corrupt_file_is_quarantined() {
        let dir = std::env::temp_dir().join(format!(
            "hw-theme-migration-test-{}-{}",
            tool_core::now_timestamp_ms(),
            line!()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let legacy = dir.join("legacy.json");
        std::fs::write(&legacy, r#"{"name":"Legacy","colors":{}}"#).unwrap();

        migrate_theme_file(&legacy).expect("legacy theme should migrate");
        let migrated: ThemeFile =
            serde_json::from_str(&std::fs::read_to_string(&legacy).unwrap()).unwrap();
        assert_eq!(migrated.schema_version, CURRENT_SCHEMA_VERSION);

        let corrupt = dir.join("corrupt.json");
        std::fs::write(&corrupt, "not json").unwrap();
        assert!(migrate_theme_file(&corrupt).is_err());
        assert!(!corrupt.exists());
        assert!(std::fs::read_dir(&dir).unwrap().flatten().any(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .contains("corrupt.json.corrupt-")
        }));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn theme_directory_never_overwrites_existing_user_theme_files() {
        let dir = std::env::temp_dir().join(format!(
            "hw-theme-directory-test-{}-{}",
            tool_core::now_timestamp_ms(),
            line!()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("one-dark-pro.json");
        let user_theme = r#"{"name":"User-adjusted","colors":{}}"#;
        std::fs::write(&path, user_theme).unwrap();

        ensure_theme_directory(&dir).expect("theme directory should initialize");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), user_theme);
        let _ = std::fs::remove_dir_all(dir);
    }
}
