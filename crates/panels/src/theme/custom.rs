//! 用户主题文件的加载、继承、迁移与目录枚举。
//!
//! 内置主题资源与用户主题共用同一套解析路径；本模块只负责产生
//! `CustomTheme`，调色板取值仍由父模块的 `colors()`/`ui()` 提供。

use super::*;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, RwLock};
pub(super) use tool_core::config::CURRENT_SCHEMA_VERSION;
use tool_core::config::quarantine_corrupt_file;
use tool_core::config::{atomic_write_json, atomic_write_text, declared_schema_version};

/// 用户主题文件。`base` 可继承任一内置主题，`colors` 只需填写要覆盖的颜色。
#[derive(Debug, Clone, Deserialize)]
pub struct ThemeFile {
    /// 主题 JSON 格式版本。缺失的旧主题按 v0 兼容读取。
    #[serde(default, alias = "version")]
    pub schema_version: u32,
    pub name: String,
    #[serde(default)]
    pub dark_mode: Option<bool>,
    #[serde(default)]
    pub base: Option<AppTheme>,
    #[serde(default)]
    pub colors: BTreeMap<String, String>,
    /// 可选的组件状态颜色，例如当前标签页的背景、边框和前景色。
    #[serde(default)]
    pub ui: BTreeMap<String, String>,
}

#[derive(Clone)]
pub(super) struct CustomTheme {
    pub(super) name: String,
    pub(super) dark_mode: bool,
    pub(super) colors: ThemeColors,
    pub(super) ui: ThemeUi,
}

pub(super) const BUNDLED_THEME_FILES: [(&str, &str); 10] = [
    (
        "linear-dark.json",
        include_str!("../../../../assets/themes/linear-dark.json"),
    ),
    (
        "one-dark-pro.json",
        include_str!("../../../../assets/themes/one-dark-pro.json"),
    ),
    (
        "one-dark-pro-flat.json",
        include_str!("../../../../assets/themes/one-dark-pro-flat.json"),
    ),
    (
        "one-dark-pro-darker.json",
        include_str!("../../../../assets/themes/one-dark-pro-darker.json"),
    ),
    (
        "one-dark-pro-mix.json",
        include_str!("../../../../assets/themes/one-dark-pro-mix.json"),
    ),
    (
        "one-dark-pro-night-flat.json",
        include_str!("../../../../assets/themes/one-dark-pro-night-flat.json"),
    ),
    (
        "catppuccin-latte.json",
        include_str!("../../../../assets/themes/catppuccin-latte.json"),
    ),
    (
        "catppuccin-frappe.json",
        include_str!("../../../../assets/themes/catppuccin-frappe.json"),
    ),
    (
        "catppuccin-macchiato.json",
        include_str!("../../../../assets/themes/catppuccin-macchiato.json"),
    ),
    (
        "catppuccin-mocha.json",
        include_str!("../../../../assets/themes/catppuccin-mocha.json"),
    ),
];

static CUSTOM_THEME: LazyLock<RwLock<Option<CustomTheme>>> = LazyLock::new(|| RwLock::new(None));

pub(super) fn custom_theme_store() -> &'static RwLock<Option<CustomTheme>> {
    &CUSTOM_THEME
}

pub fn current_theme_name() -> Option<String> {
    custom_theme_store()
        .read()
        .ok()
        .and_then(|theme| theme.as_ref().map(|theme| theme.name.clone()))
}

pub fn custom_theme_is_dark() -> bool {
    custom_theme_store()
        .read()
        .ok()
        .and_then(|theme| theme.as_ref().map(|theme| theme.dark_mode))
        .unwrap_or(true)
}

pub fn load_theme_file(path: &Path) -> Result<String, String> {
    migrate_theme_file(path)?;
    let source = std::fs::read_to_string(path)
        .map_err(|error| format!("读取主题 {} 失败：{error}", path.display()))?;
    load_theme_text(&source, &path.display().to_string())
}

/// 从已经由宿主读取的文本加载自定义主题。
///
/// Native 通过 `load_theme_file` 调用此入口，Web 则通过浏览器文件选择器
/// 提供文本。这样主题格式、继承和颜色校验不会因为平台而分叉。
pub fn load_theme_text(source: &str, source_name: &str) -> Result<String, String> {
    install_theme(parse_theme_source(source, source_name, 0)?)
}

/// 把解析好的主题装进全局槽位，并返回其显示名。
fn install_theme(custom: CustomTheme) -> Result<String, String> {
    let name = custom.name.clone();
    *custom_theme_store()
        .write()
        .map_err(|_| "主题配置锁不可用".to_owned())? = Some(custom);
    Ok(name)
}

/// 隔离损坏的主题文件，并把备份位置追加到错误信息末尾；隔离失败时只报告原始错误。
fn quarantined_theme_error(path: &Path, message: String) -> String {
    let backup_note = quarantine_corrupt_file(path)
        .ok()
        .flatten()
        .map_or_else(String::new, |backup| {
            format!("，已备份为 {}", backup.display())
        });
    format!("{message}{backup_note}")
}

/// 将 v0 主题文件原地升级为带 `schema_version` 的 v1 文档。
///
/// 只修改有效的 JSON 对象；未来版本保持原样并拒绝加载，避免旧程序覆写新配置。
pub(super) fn migrate_theme_file(path: &Path) -> Result<(), String> {
    let source = std::fs::read_to_string(path)
        .map_err(|error| format!("读取主题 {} 失败：{error}", path.display()))?;
    let mut value: serde_json::Value = match serde_json::from_str(&source) {
        Ok(value) => value,
        Err(error) => {
            return Err(quarantined_theme_error(
                path,
                format!("解析主题 {} 失败：{error}", path.display()),
            ));
        }
    };
    let Some(object) = value.as_object_mut() else {
        return Err(quarantined_theme_error(
            path,
            format!("主题 {} 根节点必须是 JSON 对象", path.display()),
        ));
    };
    let version = declared_schema_version(object).unwrap_or(0);
    if version > CURRENT_SCHEMA_VERSION {
        return Err(format!(
            "主题 {} 使用了未来格式 v{version}，当前仅支持到 v{CURRENT_SCHEMA_VERSION}",
            path.display()
        ));
    }
    if version == 0 {
        object.insert(
            "schema_version".to_owned(),
            serde_json::Value::from(CURRENT_SCHEMA_VERSION),
        );
        object.remove("version");
        atomic_write_json(path, &value)
            .map_err(|error| format!("升级主题 {} 失败：{error}", path.display()))?;
    }
    Ok(())
}

pub(super) fn parse_theme_source(
    source: &str,
    source_name: &str,
    depth: u8,
) -> Result<CustomTheme, String> {
    if depth > 8 {
        return Err("主题 base 继承层级过深或存在循环".to_owned());
    }
    let file: ThemeFile = serde_json::from_str(source)
        .map_err(|error| format!("解析主题 {source_name} 失败：{error}"))?;
    if file.schema_version > CURRENT_SCHEMA_VERSION {
        return Err(format!(
            "主题 {source_name} 使用了未来格式 v{}，当前仅支持到 v{CURRENT_SCHEMA_VERSION}",
            file.schema_version
        ));
    }
    let (mut colors, mut ui, inherited_dark) = match file.base {
        Some(AppTheme::Custom) => return Err("自定义主题不能以 custom 作为 base".to_owned()),
        Some(base) => {
            let inherited = parse_builtin_theme(base, depth + 1)?;
            (inherited.colors, inherited.ui, inherited.dark_mode)
        }
        None => (ThemeColors::default(), ThemeUi::default(), true),
    };
    for (key, value) in &file.colors {
        apply_color_override(&mut colors, key, value)?;
    }
    // 未从 base 继承、JSON 里也没写的颜色会保持 ThemeColors 默认的全 0（即 TRANSPARENT），
    // 直接画出会是透明窟窿；这里回落到同族的实色，保证卡片/输入框/正文始终可读。
    if colors.card == Color32::TRANSPARENT {
        colors.card = colors.mantle;
    }
    if colors.input == Color32::TRANSPARENT {
        colors.input = colors.surface0;
    }
    if colors.text_white == Color32::TRANSPARENT {
        colors.text_white = colors.text;
    }
    for (key, value) in &file.ui {
        apply_ui_override(&mut ui, key, value)?;
    }
    Ok(CustomTheme {
        name: file.name,
        dark_mode: file.dark_mode.unwrap_or(inherited_dark),
        colors,
        ui,
    })
}

fn parse_builtin_theme(theme: AppTheme, depth: u8) -> Result<CustomTheme, String> {
    let file = builtin_theme_file(theme).ok_or_else(|| "custom 不是内置主题".to_owned())?;
    let source = bundled_theme_source(file).ok_or_else(|| format!("内置主题资源不存在：{file}"))?;
    parse_theme_source(source, file, depth)
}

pub fn load_builtin_theme(theme: AppTheme, _dir: &Path) -> Result<String, String> {
    install_theme(parse_builtin_theme(theme, 0)?)
}

/// 内置主题对应的 JSON 文件路径。UI 和持久化统一按此路径标识主题。
pub fn builtin_theme_path(theme: AppTheme, dir: &Path) -> Option<PathBuf> {
    builtin_theme_file(theme).map(|file| dir.join(file))
}

/// 若路径是内置主题文件，返回其内部主题标识；其他 JSON 使用 `Custom` 作为运行时回退。
pub fn builtin_theme_for_path(path: &Path) -> Option<AppTheme> {
    let file = path.file_name()?.to_str()?;
    AppTheme::ALL
        .into_iter()
        .find(|theme| builtin_theme_file(*theme) == Some(file))
}

fn builtin_theme_file(theme: AppTheme) -> Option<&'static str> {
    Some(match theme {
        AppTheme::LinearDark => "linear-dark.json",
        AppTheme::OneDarkPro => "one-dark-pro.json",
        AppTheme::OneDarkProFlat => "one-dark-pro-flat.json",
        AppTheme::OneDarkProDarker => "one-dark-pro-darker.json",
        AppTheme::OneDarkProMix => "one-dark-pro-mix.json",
        AppTheme::OneDarkProNightFlat => "one-dark-pro-night-flat.json",
        AppTheme::Latte => "catppuccin-latte.json",
        AppTheme::Frappe => "catppuccin-frappe.json",
        AppTheme::Macchiato => "catppuccin-macchiato.json",
        AppTheme::Mocha => "catppuccin-mocha.json",
        AppTheme::Custom => return None,
    })
}

fn bundled_theme_source(file: &str) -> Option<&'static str> {
    BUNDLED_THEME_FILES
        .iter()
        .find_map(|(name, source)| (*name == file).then_some(*source))
}

/// 枚举主题目录中的所有 JSON 文件；内置和用户新增文件使用同一套选择逻辑。
pub fn discover_theme_files(dir: &Path) -> Vec<(PathBuf, String)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut themes = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
                && !path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.ends_with(".example.json"))
        })
        .filter_map(|path| {
            let source = std::fs::read_to_string(&path).ok()?;
            let file = serde_json::from_str::<ThemeFile>(&source).ok()?;
            Some((path, file.name))
        })
        .collect::<Vec<_>>();
    themes.sort_by(|left, right| left.1.cmp(&right.1));
    themes
}

pub fn ensure_theme_directory(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir)
        .map_err(|error| format!("创建主题目录 {} 失败：{error}", dir.display()))?;
    for (file, source) in BUNDLED_THEME_FILES {
        let path = dir.join(file);
        if !path.exists() {
            atomic_write_text(&path, source)
                .map_err(|error| format!("写入内置主题 {} 失败：{error}", path.display()))?;
        }
    }
    // 模板供用户复制后修改，不作为可选主题出现在下拉列表中。
    let example = dir.join("custom-theme.example.json");
    if !example.exists() {
        atomic_write_text(
            &example,
            r##"{
  "schema_version": 1,
  "name": "My Theme",
  "base": "one_dark_pro",
  "dark_mode": true,
  "colors": {
    "bg_primary": "#282c34",
    "blue": "#61afef"
  },
  "ui": {
    "tab_active_background": "#282c34",
    "tab_active_border": "#00000000",
    "tab_active_foreground": "#dcdcdc",
    "tab_inactive_background": "#21252b",
    "tab_inactive_foreground": "#9da5b4",
    "tab_bar_background": "#21252b",
    "tab_bar_border": "#00000000",
    "toggle_selected_background": "#2c5884",
    "toggle_selected_foreground": "#e8ecf3",
    "toggle_selected_border": "#508cd2"
  }
}"##,
        )
        .map_err(|error| format!("写入主题示例 {} 失败：{error}", example.display()))?;
    }
    Ok(())
}
