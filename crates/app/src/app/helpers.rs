use std::path::Path;
use std::time::Duration;

use chrono::{DateTime, Local, Utc};
use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Context, Div, ElementId, FontWeight,
    IntoElement, ParentElement, Pixels, Point, Render, Stateful, Styled, Window, div, prelude::*,
    px,
};
use tool_core::LogLevel;
use tool_platform::{SerialParity, SerialSettings};
use tool_ui::components::mini_button;
use tool_ui::theme::{
    ACCENT, AMBER, BG_ELEVATED, BORDER_SUBTLE, CYAN, GREEN, RED, TEXT_FAINT, TEXT_MUTED,
    TEXT_PRIMARY,
};

use crate::WorkbenchApp;
#[cfg(not(target_os = "linux"))]
use crate::update::state::UpdateCheckResult;

pub(crate) const NAV_HIGHLIGHT_DURATION: f32 = 1.5;
pub(crate) const NAV_HIGHLIGHT_FADE: f32 = 0.35;

pub(crate) fn ease_out_cubic(delta: f32) -> f32 {
    let clamped = delta.clamp(0.0, 1.0);
    1.0 - (1.0 - clamped).powi(3)
}

pub(crate) fn fade_in_element(
    id: impl Into<ElementId>,
    element: impl Styled + IntoElement + 'static,
    duration_ms: u64,
) -> impl IntoElement {
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(duration_ms)).with_easing(ease_out_cubic),
        |element, delta| element.opacity(delta.clamp(0.0, 1.0)),
    )
}

pub(crate) fn pulse_dot_opacity(delta: f32) -> f32 {
    let phase = 0.5 + 0.5 * (delta.clamp(0.0, 1.0) * std::f32::consts::TAU).cos();
    0.38 + 0.62 * phase
}

pub(crate) fn pulse_halo_metrics(delta: f32, size: f32) -> (f32, f32) {
    let progress = delta.clamp(0.0, 1.0);
    let eased = ease_out_cubic(progress);
    let diameter = size * (1.0 + 1.5 * eased);
    let alpha = if progress <= 0.0 {
        0.0
    } else {
        0.55 * (1.0 - eased)
    };
    (diameter, alpha)
}

pub(crate) fn pulse_dot(
    id: impl Into<ElementId>,
    pulsing: bool,
    color: u32,
    size: f32,
) -> AnyElement {
    if !pulsing {
        return div()
            .size(px(size))
            .rounded_full()
            .bg(tool_ui::theme::c(color))
            .into_any_element();
    }
    div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .size(px(size))
        .child(div().absolute().rounded_full().with_animation(
            "pulse-halo",
            Animation::new(Duration::from_millis(1200)).repeat(),
            move |element, delta| {
                let (diameter, alpha) = pulse_halo_metrics(delta, size);
                element
                    .size(px(diameter))
                    .bg(tool_ui::theme::color_with_alpha(color, alpha))
            },
        ))
        .child(
            div()
                .size(px(size))
                .rounded_full()
                .bg(tool_ui::theme::c(color))
                .with_animation(
                    "pulse-core",
                    Animation::new(Duration::from_millis(1200)).repeat(),
                    |element, delta| element.opacity(pulse_dot_opacity(delta)),
                ),
        )
        .into_any_element()
}

pub(crate) fn nav_highlight_alpha(
    elapsed: f32,
    duration: f32,
    fade: f32,
    reduce_motion: bool,
) -> Option<f32> {
    if elapsed < 0.0 || elapsed >= duration {
        return None;
    }
    if reduce_motion || fade <= 0.0 {
        return Some(70.0 / 255.0);
    }
    let alpha = if elapsed > duration - fade {
        let t = ((duration - elapsed) / fade).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    } else {
        1.0
    };
    Some((70.0 * alpha) / 255.0)
}

pub(crate) fn rise_in_element(
    id: impl Into<ElementId>,
    element: impl Styled + IntoElement + 'static,
    duration_ms: u64,
    rise: f32,
) -> impl IntoElement {
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(duration_ms)).with_easing(ease_out_cubic),
        move |element, delta| {
            let progress = delta.clamp(0.0, 1.0);
            element.opacity(progress).top(px(rise * (1.0 - progress)))
        },
    )
}

pub(crate) fn slide_x_element(
    id: impl Into<ElementId>,
    element: impl Styled + IntoElement + 'static,
    duration_ms: u64,
    offset_x: f32,
) -> impl IntoElement {
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(duration_ms)).with_easing(ease_out_cubic),
        move |element, delta| {
            let progress = delta.clamp(0.0, 1.0);
            element
                .opacity(progress)
                .left(px(offset_x * (1.0 - progress)))
        },
    )
}

struct TextTooltip {
    text: String,
}

impl Render for TextTooltip {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        fade_in_element(
            "tooltip-fade-in",
            div()
                .px(px(8.))
                .py(px(5.))
                .rounded(px(6.))
                .bg(tool_ui::theme::c(tool_ui::theme::BG_ELEVATED))
                .border_1()
                .border_color(tool_ui::theme::c(tool_ui::theme::BORDER))
                .text_size(px(11.))
                .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_PRIMARY))
                .child(self.text.clone()),
            90,
        )
    }
}

pub(crate) fn tooltip_view(
    text: String,
) -> impl Fn(&mut Window, &mut App) -> gpui::AnyView + 'static {
    move |_, cx| cx.new(|_| TextTooltip { text: text.clone() }).into()
}

pub(crate) fn port_row(
    name: &str,
    kind_detail: &str,
    open: bool,
    connecting: bool,
    meta_button: Option<Stateful<Div>>,
    cx: &mut Context<WorkbenchApp>,
    on_action: impl Fn(&mut WorkbenchApp, &mut Context<WorkbenchApp>) + 'static,
) -> Div {
    let action_id = format!("port-connect-{name}");
    let action_aria = format!("连接 {name}");
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(9.))
        .rounded(px(8.))
        .bg(if open {
            tool_ui::theme::accent_with_alpha(0.08)
        } else {
            tool_ui::theme::a(0xFFFFFF05)
        })
        .border_1()
        .border_color(if open {
            tool_ui::theme::accent_with_alpha(0.23)
        } else {
            tool_ui::theme::c(BORDER_SUBTLE)
        })
        .child(port_dot(open, connecting))
        .child(port_labels(name, kind_detail))
        .child(port_state_label(open, connecting))
        .when_some(meta_button, |el, button| el.child(button))
        .when(!open && !connecting, |el| {
            el.child(
                mini_button(
                    action_id,
                    "连接",
                    false,
                    cx.listener(move |this, _, _, cx| {
                        on_action(this, cx);
                        cx.notify();
                    }),
                )
                .aria_label(action_aria),
            )
        })
}

fn port_dot(open: bool, connecting: bool) -> Div {
    div()
        .size(px(7.))
        .rounded_full()
        .bg(tool_ui::theme::c(if open {
            GREEN
        } else if connecting {
            AMBER
        } else {
            TEXT_FAINT
        }))
}

fn port_labels(name: &str, kind_detail: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .flex_1()
        .min_w(px(0.))
        .child(
            div()
                .w_full()
                .truncate()
                .font(tool_ui::theme::mono_font(FontWeight::SEMIBOLD))
                .text_size(px(12.))
                .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                .child(name.to_owned()),
        )
        .child(
            div()
                .w_full()
                .truncate()
                .text_size(px(10.5))
                .text_color(tool_ui::theme::c(TEXT_MUTED))
                .child(kind_detail.to_owned()),
        )
}

fn port_state_label(open: bool, connecting: bool) -> Div {
    div()
        .text_size(px(10.5))
        .text_color(tool_ui::theme::c(if open {
            GREEN
        } else if connecting {
            AMBER
        } else {
            TEXT_MUTED
        }))
        .child(if open {
            "已连接"
        } else if connecting {
            "连接中…"
        } else {
            "未连接"
        })
}

pub(crate) struct TabDragGhost {
    pub(crate) label: String,
    pub(crate) position: Point<Pixels>,
}

impl Render for TabDragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .pl(self.position.x - px(42.))
            .pt(self.position.y - px(17.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .px(px(11.))
                    .py(px(7.))
                    .rounded(px(9.))
                    .bg(tool_ui::theme::c(BG_ELEVATED))
                    .border_1()
                    .border_color(tool_ui::theme::accent_with_alpha(0.55))
                    .shadow(vec![tool_ui::theme::popover_shadow()])
                    .text_size(px(12.))
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    .child(
                        div()
                            .size(px(6.))
                            .rounded_full()
                            .bg(tool_ui::theme::c(ACCENT)),
                    )
                    .child(self.label.clone()),
            )
    }
}

pub(crate) fn format_timestamp_ms(ms: u64) -> String {
    DateTime::<Utc>::from_timestamp_millis(ms as i64)
        .map(|dt| dt.with_timezone(&Local).format("%H:%M:%S%.3f").to_string())
        .unwrap_or_else(|| "--:--:--.---".to_owned())
}

pub(crate) fn format_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

pub(crate) fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    let value = bytes as f64;
    if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

pub(crate) fn parity_label(parity: SerialParity) -> &'static str {
    match parity {
        SerialParity::None => "N",
        SerialParity::Odd => "O",
        SerialParity::Even => "E",
    }
}

pub(crate) fn parity_label_text(parity: &str) -> &'static str {
    match parity {
        "odd" => "奇校验",
        "even" => "偶校验",
        _ => "无校验",
    }
}

pub(crate) fn parse_serial_settings(
    baud: &str,
    data_bits: &str,
    stop_bits: &str,
    parity: &str,
) -> SerialSettings {
    let defaults = SerialSettings::default();
    SerialSettings {
        baud_rate: baud
            .trim()
            .parse::<u32>()
            .ok()
            .filter(|value| *value > 0)
            .unwrap_or(defaults.baud_rate),
        data_bits: data_bits
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|value| matches!(*value, 5..=8))
            .unwrap_or(defaults.data_bits),
        stop_bits: stop_bits
            .trim()
            .parse::<u8>()
            .ok()
            .filter(|value| matches!(*value, 1 | 2))
            .unwrap_or(defaults.stop_bits),
        parity: match parity.trim().to_ascii_lowercase().as_str() {
            "odd" => SerialParity::Odd,
            "even" => SerialParity::Even,
            _ => SerialParity::None,
        },
    }
}

pub(crate) fn port_display_name(
    port: &tool_application::PortView,
    aliases: &std::collections::BTreeMap<String, String>,
) -> String {
    let id = port.id.as_str();
    if let Some(alias) = aliases
        .get(id)
        .map(|alias| alias.trim())
        .filter(|alias| !alias.is_empty())
    {
        return format!("{alias} ({id})");
    }
    let label = port.label.trim();
    if label.is_empty() || label == id {
        id.to_owned()
    } else {
        format!("{label} ({id})")
    }
}

pub(crate) fn short_port_display(
    port: &str,
    aliases: &std::collections::BTreeMap<String, String>,
) -> String {
    if port.is_empty() {
        return "—".to_owned();
    }
    if let Some(alias) = aliases
        .get(port)
        .map(|alias| alias.trim())
        .filter(|alias| !alias.is_empty())
    {
        return alias.to_owned();
    }
    let host = port.rsplit_once(':').map_or(port, |(host, _)| host);
    if host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost") {
        return port
            .rsplit_once(':')
            .map_or_else(|| "本机".to_owned(), |(_, port)| format!("本机:{port}"));
    }
    let segments: Vec<&str> = host.split('.').collect();
    if segments.len() == 4
        && segments
            .iter()
            .all(|segment| !segment.is_empty() && segment.chars().all(|c| c.is_ascii_digit()))
    {
        format!("{}.{}", segments[2], segments[3])
    } else {
        port.to_owned()
    }
}

pub(crate) fn level_label(level: LogLevel) -> &'static str {
    match level {
        LogLevel::Trace => "TRACE",
        LogLevel::Debug => "DEBUG",
        LogLevel::Info => "INFO",
        LogLevel::Warn => "WARN",
        LogLevel::Error => "ERROR",
    }
}

pub(crate) fn level_style(level: LogLevel) -> (u32, u32) {
    match level {
        LogLevel::Error => (RED, 0xF871711A),
        LogLevel::Warn => (AMBER, 0xF6C4531A),
        LogLevel::Info => (CYAN, 0x5EEAD41A),
        LogLevel::Debug | LogLevel::Trace => (TEXT_MUTED, 0xFFFFFF0A),
    }
}

/// 取出换行符结尾的完整行；`\r\n` 只算一个分隔符。未结束的尾部保留在缓冲。
pub(crate) fn drain_complete_lines(buffer: &mut Vec<u8>) -> Vec<(Vec<u8>, &'static str)> {
    let Some(last) = buffer.iter().rposition(|byte| *byte == b'\n') else {
        return Vec::new();
    };
    let chunk: Vec<u8> = buffer.drain(..=last).collect();
    split_line_bytes(&chunk)
}

/// 把一段字节按 CR/LF/CRLF 切成行，并保留原始行结束符。
pub(crate) fn split_line_bytes(bytes: &[u8]) -> Vec<(Vec<u8>, &'static str)> {
    let mut lines = Vec::new();
    let mut current = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\r' => {
                let ending = if bytes.get(index + 1) == Some(&b'\n') {
                    index += 2;
                    "\r\n"
                } else {
                    index += 1;
                    "\r"
                };
                lines.push((std::mem::take(&mut current), ending));
            }
            b'\n' => {
                lines.push((std::mem::take(&mut current), "\n"));
                index += 1;
            }
            byte => {
                current.push(byte);
                index += 1;
            }
        }
    }
    if !current.is_empty() {
        lines.push((current, ""));
    }
    lines
}

pub(crate) fn strip_terminal_line_ending(text: &str) -> &str {
    text.strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'))
        .or_else(|| text.strip_suffix('\r'))
        .unwrap_or(text)
}

/// 移除非打印的 ANSI 终端控制序列（CSI/OSC 与两字节 ESC 转义）。
fn strip_terminal_escapes(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\x1b' {
            output.push(ch);
            continue;
        }
        match chars.next() {
            Some('[') => {
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            Some(']') => {
                while let Some(next) = chars.next() {
                    if next == '\x07' {
                        break;
                    }
                    if next == '\x1b' {
                        if chars.peek() == Some(&'\\') {
                            chars.next();
                        }
                        break;
                    }
                }
            }
            Some('(' | ')' | '*' | '+') => {
                let _ = chars.next();
            }
            Some(_) => {}
            None => {}
        }
    }
    output
}

/// 普通显示：剥离 ANSI 转义与独立回车，退格回删光标前字符，其余控制字符显示为中点。
pub(crate) fn format_terminal_text(text: &str) -> String {
    let stripped = strip_terminal_escapes(text);
    let mut output = String::with_capacity(stripped.len());
    for ch in stripped.chars() {
        match ch {
            '\r' => {}
            '\u{0008}' => {
                output.pop();
            }
            '\t' => output.push('\t'),
            ch if ch.is_control() && ch != '\n' => output.push('\u{00B7}'),
            ch => output.push(ch),
        }
    }
    output
}

/// 原始模式：把所有控制字符转义为可见字面。
pub(crate) fn format_raw_visible(text: &str) -> String {
    let mut output = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            '\t' => output.push_str("\\t"),
            '\\' => output.push_str("\\\\"),
            '\0' => output.push_str("\\0"),
            ch if ch.is_control() => output.push_str(&format!("\\x{:02x}", ch as u32)),
            ch => output.push(ch),
        }
    }
    output
}

pub(crate) fn apply_theme_choice(choice: &str) -> Result<(), String> {
    let path = Path::new(choice);
    if path.is_file() {
        tool_ui::theme::apply_theme_file(path)?;
        return Ok(());
    }
    if !path.is_absolute() {
        let user_theme = crate::config::user_themes_dir().join(choice);
        if user_theme.is_file() {
            tool_ui::theme::apply_theme_file(&user_theme)?;
            return Ok(());
        }
    }
    if tool_ui::theme::apply_builtin_theme(choice).is_ok() {
        return Ok(());
    }
    if let Some(stem) = path.file_stem().and_then(|stem| stem.to_str())
        && tool_ui::theme::apply_builtin_theme(stem).is_ok()
    {
        return Ok(());
    }
    Err(format!("主题不存在：{choice}"))
}

#[cfg(not(target_os = "linux"))]
pub(crate) fn cached_check_result(
    read_cache: impl FnOnce() -> Option<tool_updater::CheckCache>,
    force: bool,
) -> Option<UpdateCheckResult> {
    if force {
        return None;
    }
    let cache = read_cache().filter(|cache| {
        tool_updater::is_cache_valid(cache)
            && tool_updater::update_info::is_pinned_sha256(&cache.sha256)
    })?;
    Some(UpdateCheckResult {
        version: cache.latest_version,
        download_url: String::new(),
        sha256: cache.sha256,
        changelog: Vec::new(),
        tag: None,
        cached: true,
    })
}

#[cfg(test)]
mod line_tests {
    use super::*;

    #[test]
    fn line_splitting_handles_crlf_split_across_chunks() {
        let mut pending = b"hello\r".to_vec();
        assert!(drain_complete_lines(&mut pending).is_empty());
        pending.extend_from_slice(b"\nworld\r\n");
        let lines = drain_complete_lines(&mut pending);
        assert_eq!(
            lines,
            vec![(b"hello".to_vec(), "\r\n"), (b"world".to_vec(), "\r\n")]
        );
        assert!(pending.is_empty());
    }

    #[test]
    fn terminal_text_strips_ansi_and_applies_backspace() {
        assert_eq!(
            format_terminal_text("\x1b[32muser@host\x1b[0m:\x1b[1m~$"),
            "user@host:~$"
        );
        assert_eq!(format_terminal_text("\x1b]0;窗口标题\x07result"), "result");
        assert_eq!(format_terminal_text("abc\x08\x08d"), "ad");
        assert_eq!(format_terminal_text("中\x08文"), "文");
    }

    #[test]
    fn network_port_display_keeps_loopback_context() {
        let aliases = std::collections::BTreeMap::new();
        assert_eq!(short_port_display("127.0.0.1:9123", &aliases), "本机:9123");
        assert_eq!(short_port_display("localhost:7125", &aliases), "本机:7125");
        assert_eq!(short_port_display("192.168.1.20:7125", &aliases), "1.20");
        assert_eq!(short_port_display("COM2", &aliases), "COM2");
    }

    #[test]
    fn line_splitting_keeps_partial_and_cr_only_lines() {
        let mut pending = b"abc".to_vec();
        assert!(drain_complete_lines(&mut pending).is_empty());
        assert_eq!(pending, b"abc");
        assert_eq!(
            split_line_bytes(b"a\rb\r\nc\n"),
            vec![
                (b"a".to_vec(), "\r"),
                (b"b".to_vec(), "\r\n"),
                (b"c".to_vec(), "\n")
            ]
        );
    }

    #[test]
    fn pulse_dot_opacity_starts_full_and_stays_visible() {
        assert!((pulse_dot_opacity(0.0) - 1.0).abs() < 1e-4);
        assert!((pulse_dot_opacity(0.5) - 0.38).abs() < 1e-4);
        assert!((pulse_dot_opacity(1.0) - 1.0).abs() < 1e-4);
    }

    #[test]
    fn ease_out_cubic_and_pulse_halo_stay_bounded() {
        assert_eq!(ease_out_cubic(-0.5), 0.0);
        assert!((ease_out_cubic(0.5) - 0.875).abs() < 1e-4);
        assert_eq!(ease_out_cubic(1.5), 1.0);
        let (d0, a0) = pulse_halo_metrics(0.0, 6.0);
        assert_eq!((d0, a0), (6.0, 0.0));
        let (d_mid, a_mid) = pulse_halo_metrics(0.4, 6.0);
        assert!(d_mid > 6.0 && a_mid > 0.0 && a_mid < 0.55);
    }

    #[test]
    fn nav_highlight_alpha_fades_smoothly_and_honors_reduce_motion() {
        let base = 70.0 / 255.0;
        assert_eq!(nav_highlight_alpha(1.6, 1.5, 0.35, false), None);
        assert_eq!(nav_highlight_alpha(0.4, 1.5, 0.35, false), Some(base));
        let fading = nav_highlight_alpha(1.325, 1.5, 0.35, false).expect("fading alpha");
        assert!(fading > 0.0 && fading < base);
        assert_eq!(nav_highlight_alpha(1.4, 1.5, 0.35, true), Some(base));
    }
}
