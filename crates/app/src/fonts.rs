//! 启动时注册随包分发的字体，确保 UI 与终端在缺少系统字体的 Linux 环境也能显示中文和等宽字符。
//!
//! 查找顺序：可执行文件旁的 `assets/`（安装后的真实布局）→ 当前工作目录 `assets/`（开发运行）
//! → `CARGO_MANIFEST_DIR/../../assets/`（测试/非常规启动路径）。任一字体缺失只记警告，不阻断启动。

use std::borrow::Cow;
use std::io;
use std::path::{Path, PathBuf};

use gpui::App;

pub(crate) const BUNDLED_FONTS: [&str; 2] =
    ["NotoSansSC-VF.ttf", "JetBrainsMonoNerdFontMono-Regular.ttf"];

pub(crate) fn install(cx: &App) {
    let mut fonts = Vec::with_capacity(BUNDLED_FONTS.len());
    for file in BUNDLED_FONTS {
        match read_bundled_font(file) {
            Ok(bytes) => {
                log::info!("bundled font loaded: {file}");
                fonts.push(Cow::Owned(bytes));
            }
            Err(error) => log::warn!("bundled font unavailable ({file}): {error}"),
        }
    }
    if fonts.is_empty() {
        return;
    }
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        log::warn!("failed to register bundled fonts: {error:#}");
    }
}

fn read_bundled_font(file: &str) -> io::Result<Vec<u8>> {
    let path = resolve_bundled_font(file).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            format!("font file not found in any resource directory: {file}"),
        )
    })?;
    std::fs::read(path)
}

pub(crate) fn resolve_bundled_font(file: &str) -> Option<PathBuf> {
    if !BUNDLED_FONTS.contains(&file) {
        return None;
    }
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        candidates.push(dir.join("assets").join(file));
        candidates.push(dir.join(file));
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("assets").join(file));
    }
    candidates.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../assets")
            .join(file),
    );
    candidates.into_iter().find(|path| path.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_fonts_are_present_and_non_empty() {
        for file in BUNDLED_FONTS {
            let path = resolve_bundled_font(file).unwrap_or_else(|| {
                panic!("bundled font missing: {file}");
            });
            let bytes = std::fs::read(&path).unwrap();
            assert!(bytes.len() > 64, "font {file} is unexpectedly small");
            assert!(
                bytes.starts_with(&[0, 1, 0, 0]) || bytes.starts_with(b"OTTO"),
                "font {file} is not a TrueType/OpenType payload"
            );
        }
    }

    #[test]
    fn unknown_font_names_are_rejected() {
        assert!(resolve_bundled_font("missing.ttf").is_none());
    }
}
