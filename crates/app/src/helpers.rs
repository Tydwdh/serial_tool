use super::*;

pub(crate) fn value_label(text: String) -> Div {
    div()
        .font(tool_ui::theme::mono_font(FontWeight::SEMIBOLD))
        .text_size(px(11.5))
        .text_color(tool_ui::theme::c(TEXT_PRIMARY))
        .child(text)
}

pub(crate) fn port_row(
    name: &str,
    kind_detail: &str,
    open: bool,
    connecting: bool,
    action_id: &'static str,
    cx: &mut Context<Showcase>,
    on_action: impl Fn(&mut Showcase) + 'static,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(9.))
        .rounded(px(8.))
        .bg(if open {
            tool_ui::theme::a(0x7C8CFF14)
        } else {
            tool_ui::theme::a(0xFFFFFF05)
        })
        .border_1()
        .border_color(if open {
            tool_ui::theme::a(0x7C8CFF3A)
        } else {
            tool_ui::theme::c(BORDER_SUBTLE)
        })
        .child(port_dot(open, connecting))
        .child(port_labels(name, kind_detail))
        .child(port_state_label(open, connecting))
        .child(mini_button(
            action_id,
            if open { "断开" } else { "连接" },
            false,
            cx.listener(move |this, _, _, cx| {
                on_action(this);
                cx.notify();
            }),
        ))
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
        .child(
            div()
                .font(tool_ui::theme::mono_font(FontWeight::SEMIBOLD))
                .text_size(px(12.))
                .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                .child(name.to_owned()),
        )
        .child(
            div()
                .text_size(px(10.5))
                .text_color(tool_ui::theme::c(TEXT_MUTED))
                .child(kind_detail.to_owned()),
        )
}

fn port_state_label(open: bool, connecting: bool) -> Div {
    div()
        .text_size(px(10.5))
        .text_color(tool_ui::theme::c(if open { GREEN } else { TEXT_MUTED }))
        .child(if open {
            "已连接"
        } else if connecting {
            "连接中…"
        } else {
            "未连接"
        })
}

pub(crate) fn cycle_field(
    label: &'static str,
    value: &str,
    id: &'static str,
    cx: &mut Context<Showcase>,
    on_click: impl Fn(&mut Showcase) + 'static,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .text_size(px(10.5))
                .text_color(tool_ui::theme::c(TEXT_MUTED))
                .child(label),
        )
        .child(
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(9.))
                .py(px(6.))
                .rounded(px(6.))
                .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
                .border_1()
                .border_color(tool_ui::theme::c(BORDER))
                .cursor_pointer()
                .font(tool_ui::theme::mono_font(FontWeight::MEDIUM))
                .text_size(px(11.5))
                .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                .hover(|style| style.border_color(tool_ui::theme::c(BORDER_STRONG)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    on_click(this);
                    cx.notify();
                }))
                .child(value.to_owned())
                .child(icon(
                    icons::CHEVRON_DOWN,
                    10.0,
                    tool_ui::theme::c(TEXT_MUTED),
                )),
        )
}

pub(crate) struct TabDragGhost {
    pub(crate) label: String,
    pub(crate) position: Point<Pixels>,
}

impl Render for TabDragGhost {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .pl(self.position.x - px(50.))
            .pt(self.position.y - px(16.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(11.))
                    .py(px(7.))
                    .rounded(px(8.))
                    .bg(tool_ui::theme::c(BG_ELEVATED))
                    .border_1()
                    .border_color(tool_ui::theme::c(ACCENT))
                    .shadow(vec![
                        gpui::BoxShadow::new(px(0.), px(6.), tool_ui::theme::a(0x00000066).into())
                            .blur_radius(px(18.)),
                    ])
                    .text_size(px(11.5))
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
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

pub(crate) fn short_port(port: &str) -> String {
    if port.is_empty() {
        "—".to_owned()
    } else if port.len() > 10 {
        format!("{}…", &port[..9])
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

pub(crate) fn apply_theme_choice(choice: &str) -> Result<(), String> {
    let path = Path::new(choice);
    if path.is_file() {
        tool_ui::theme::apply_theme_file(path)?;
        return Ok(());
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
        cached: true,
    })
}
