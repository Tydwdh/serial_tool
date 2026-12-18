//! 硬件调试工作台 · GPUI 视觉原型。
//!
//! 布局对齐原工程（`crates/app/src/shared_shell.rs` / `docs/design/ui-review-v2.html`）：
//! 顶栏 → 中央 Dock（接收/日志 + 底部发送器）→ 右侧「设备与连接」抽屉 → 状态栏。
//! 验证「裸 GPUI + 自研设计系统」能否达到前端级视觉质量。

mod components;
mod icons;
mod layout;
mod theme;

use gpui::{
    App, Bounds, Context, Div, FontWeight, MouseButton, MouseMoveEvent, Render, SharedString,
    TitlebarOptions, Window, WindowBounds, WindowOptions, div, linear_color_stop, linear_gradient,
    prelude::*, px, size,
};
use gpui_platform::application;

use components::{
    badge, card, checkbox, chip, field, ghost_button, icon_button, link_button, mini_button,
    primary_button, section_title, tab_button,
};
use icons::icon;
use theme::{
    ACCENT, ACCENT_SOFT, AMBER, BG_APP, BG_ELEVATED, BG_SIDEBAR, BORDER, BORDER_STRONG,
    BORDER_SUBTLE, CYAN, GREEN, RED, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

struct TermLine {
    time: &'static str,
    dir: &'static str,
    msg: &'static str,
    tone: u8,
}

const TERM_LINES: &[TermLine] = &[
    TermLine { time: "14:32:08.412", dir: "RX", msg: "$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*47", tone: 0 },
    TermLine { time: "14:32:08.415", dir: "RX", msg: "[Klipper] MCU 'mcu' config loaded", tone: 0 },
    TermLine { time: "14:32:08.420", dir: "TX", msg: "M105", tone: 1 },
    TermLine { time: "14:32:08.512", dir: "RX", msg: "T:210.4 /210.0 B:60.1 /60.0", tone: 0 },
    TermLine { time: "14:32:08.530", dir: "RX", msg: "!! ADC out of range", tone: 2 },
    TermLine { time: "14:32:08.534", dir: "RX", msg: "ok", tone: 0 },
    TermLine { time: "14:32:08.701", dir: "RX", msg: "// probe: triggered @ 1.234", tone: 0 },
    TermLine { time: "14:32:08.720", dir: "RX", msg: "echo: cold extrusion prevented", tone: 3 },
    TermLine { time: "14:32:08.905", dir: "TX", msg: "M104 S215", tone: 1 },
    TermLine { time: "14:32:09.010", dir: "RX", msg: "ok T:210.4 /210.0 B:60.1 /60.0", tone: 0 },
    TermLine { time: "14:32:09.112", dir: "RX", msg: "echo: busy processing command", tone: 3 },
    TermLine { time: "14:32:09.208", dir: "RX", msg: "{\"temp\":210.4,\"target\":210.0,\"bed\":60.1}", tone: 0 },
    TermLine { time: "14:32:09.310", dir: "TX", msg: "M114", tone: 1 },
    TermLine { time: "14:32:09.402", dir: "RX", msg: "X:120.00 Y:80.00 Z:10.00 E:0.00", tone: 0 },
    TermLine { time: "14:32:09.480", dir: "RX", msg: "ok P15 B3", tone: 0 },
    TermLine { time: "14:32:09.512", dir: "TX", msg: "M155 S30", tone: 1 },
    TermLine { time: "14:32:09.603", dir: "RX", msg: "T:210.6 /210.0 B:60.2 /60.0", tone: 0 },
    TermLine { time: "14:32:09.720", dir: "RX", msg: "echo: unknown command \"M999\"", tone: 3 },
];

struct LogEntry {
    time: &'static str,
    level: &'static str,
    source: &'static str,
    msg: &'static str,
}

const LOG_LINES: &[LogEntry] = &[
    LogEntry { time: "14:32:01.120", level: "INFO", source: "transport", msg: "端口 COM4 已打开，波特率 115200" },
    LogEntry { time: "14:32:01.182", level: "INFO", source: "databus", msg: "订阅主题 sensor/# 成功" },
    LogEntry { time: "14:32:02.006", level: "INFO", source: "plugin:klipper", msg: "插件已加载，注册 2 个面板" },
    LogEntry { time: "14:32:03.342", level: "WARN", source: "transport", msg: "接收队列水位 72%，已启用批量摄入" },
    LogEntry { time: "14:32:04.118", level: "INFO", source: "lua", msg: "serial-shell 初始化完成" },
    LogEntry { time: "14:32:05.580", level: "ERROR", source: "transport", msg: "帧校验失败，已丢弃 1 帧（0x0A 0x55）" },
    LogEntry { time: "14:32:06.004", level: "INFO", source: "app", msg: "布局已保存到 workspace.json" },
    LogEntry { time: "14:32:07.221", level: "WARN", source: "databus", msg: "lossy_bounded 订阅者丢弃 12 条旧事件" },
    LogEntry { time: "14:32:08.412", level: "INFO", source: "transport", msg: "RX 1,024 字节 / 32 帧" },
    LogEntry { time: "14:32:09.920", level: "INFO", source: "app", msg: "任务队列空闲" },
];

struct Showcase {
    connected: bool,
    devices_open: bool,
    active_panel: usize,
    filter: usize,
    show_hex: bool,
    show_raw: bool,
    auto_follow: bool,
    sender_hex: bool,
    crlf: bool,
    periodic: bool,
    dtr: bool,
    rts: bool,
    auto_reconnect: bool,
    selected_row: Option<usize>,
    main_ratio: f32,
    sender_visible: bool,
    resizing: bool,
}

impl Showcase {
    fn new() -> Self {
        let saved = layout::load_layout(&layout::layout_path());
        Self {
            connected: true,
            devices_open: saved.devices_open,
            active_panel: saved.active_tab,
            filter: 0,
            show_hex: false,
            show_raw: false,
            auto_follow: true,
            sender_hex: false,
            crlf: true,
            periodic: false,
            dtr: true,
            rts: false,
            auto_reconnect: true,
            selected_row: Some(0),
            main_ratio: saved.main_ratio,
            sender_visible: saved.sender_visible,
            resizing: false,
        }
    }

    fn snapshot(&self) -> layout::LayoutState {
        layout::LayoutState {
            main_ratio: self.main_ratio,
            active_tab: self.active_panel,
            devices_open: self.devices_open,
            sender_visible: self.sender_visible,
        }
    }

    fn persist(&self) {
        if let Err(error) = layout::save_layout(&layout::layout_path(), &self.snapshot()) {
            eprintln!("保存 GPUI showcase 布局失败：{error}");
        }
    }

    fn top_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let connected = self.connected;
        div()
            .flex()
            .items_center()
            .gap(px(10.))
            .h(px(56.))
            .flex_shrink_0()
            .px(px(14.))
            .bg(theme::c(0x0C0E15))
            .border_b_1()
            .border_color(theme::c(BORDER_SUBTLE))
            // 品牌
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(32.))
                            .rounded(px(8.))
                            .bg(linear_gradient(
                                140.,
                                linear_color_stop(theme::c(ACCENT), 0.0),
                                linear_color_stop(theme::c(CYAN), 1.0),
                            ))
                            .font(theme::ui_font(FontWeight::BOLD))
                            .text_size(px(11.))
                            .text_color(theme::c(0x0A0C14))
                            .child("HW"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(1.))
                            .child(
                                div()
                                    .font(theme::ui_font(FontWeight::SEMIBOLD))
                                    .text_size(px(13.))
                                    .text_color(theme::c(TEXT_PRIMARY))
                                    .child("硬件调试工作台"),
                            )
                            .child(
                                div()
                                    .font(theme::ui_font(FontWeight::MEDIUM))
                                    .text_size(px(9.))
                                    .text_color(theme::c(TEXT_FAINT))
                                    .child("SERIAL MONITOR"),
                            ),
                    ),
            )
            .child(
                div()
                    .w(px(1.))
                    .h(px(22.))
                    .bg(theme::c(BORDER_SUBTLE))
                    .mx(px(4.)),
            )
            // 连接入口（点击切换设备抽屉）
            .child(
                div()
                    .id("conn-pill")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .bg(theme::c(theme::BG_INPUT))
                    .border_1()
                    .border_color(theme::c(BORDER))
                    .hover(|style| style.border_color(theme::c(theme::BORDER_STRONG)))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.devices_open = !this.devices_open;
                        this.persist();
                        cx.notify();
                    }))
                    .child(
                        div()
                            .size(px(7.))
                            .rounded_full()
                            .bg(theme::c(if connected { GREEN } else { RED })),
                    )
                    .child(
                        div()
                            .font(theme::ui_font(FontWeight::SEMIBOLD))
                            .text_size(px(12.))
                            .text_color(theme::c(TEXT_PRIMARY))
                            .child("COM4"),
                    )
                    .child(
                        div()
                            .font(theme::mono_font(FontWeight::NORMAL))
                            .text_size(px(11.))
                            .text_color(theme::c(TEXT_MUTED))
                            .child("115200 8N1"),
                    )
                    .child(icon(icons::CHEVRON_DOWN, 11.0, theme::c(TEXT_MUTED))),
            )
            .child(ghost_button(
                "top-connect",
                None,
                if connected { "断开" } else { "连接" },
                cx.listener(|this, _, _, cx| {
                    this.connected = !this.connected;
                    cx.notify();
                }),
            ))
            .child(icon_button("top-reconnect", icons::REFRESH, false, |_, _, _| {}))
            .child(div().flex_1())
            .child(ghost_button("top-more", None, "更多 ⋯", |_, _, _| {}))
    }

    fn dock_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let active_panel = self.active_panel;
        card()
            .flex_1()
            .min_h(px(0.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(40.))
                    .flex_shrink_0()
                    .px(px(10.))
                    .border_b_1()
                    .border_color(theme::c(BORDER_SUBTLE))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .child(tab_button(
                                "dock-tab-receive",
                                "接收",
                                active_panel == 0,
                                cx.listener(|this, _, _, cx| {
                                    this.active_panel = 0;
                                    this.persist();
                                    cx.notify();
                                }),
                            ))
                            .child(tab_button(
                                "dock-tab-log",
                                "日志",
                                active_panel == 1,
                                cx.listener(|this, _, _, cx| {
                                    this.active_panel = 1;
                                    this.persist();
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .pr(px(4.))
                            .text_size(px(10.5))
                            .text_color(theme::c(TEXT_FAINT))
                            .child("COM4")
                            .child("UTF-8")
                            .child("12,480 行"),
                    ),
            )
            .child(if active_panel == 0 {
                self.terminal_view(cx).into_any_element()
            } else {
                self.log_view(cx).into_any_element()
            })
    }

    fn terminal_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let filter = self.filter;
        let show_hex = self.show_hex;
        let show_raw = self.show_raw;
        let auto_follow = self.auto_follow;
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(12.))
            .py(px(8.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(theme::c(BORDER_SUBTLE))
            // 方向过滤分段
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .p(px(2.))
                    .rounded(px(7.))
                    .bg(theme::a(0xFFFFFF06))
                    .border_1()
                    .border_color(theme::c(BORDER_SUBTLE))
                    .child(chip(
                        "flt-all",
                        "全部",
                        filter == 0,
                        cx.listener(|this, _, _, cx| {
                            this.filter = 0;
                            cx.notify();
                        }),
                    ))
                    .child(chip(
                        "flt-rx",
                        "RX",
                        filter == 1,
                        cx.listener(|this, _, _, cx| {
                            this.filter = 1;
                            cx.notify();
                        }),
                    ))
                    .child(chip(
                        "flt-tx",
                        "TX",
                        filter == 2,
                        cx.listener(|this, _, _, cx| {
                            this.filter = 2;
                            cx.notify();
                        }),
                    )),
            )
            .child(chip(
                "view-hex",
                "HEX",
                show_hex,
                cx.listener(|this, _, _, cx| {
                    this.show_hex = !this.show_hex;
                    cx.notify();
                }),
            ))
            .child(chip(
                "view-raw",
                "原始",
                show_raw,
                cx.listener(|this, _, _, cx| {
                    this.show_raw = !this.show_raw;
                    cx.notify();
                }),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(9.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .bg(theme::c(theme::BG_INPUT))
                    .border_1()
                    .border_color(theme::c(BORDER))
                    .text_color(theme::c(TEXT_MUTED))
                    .child(icon(icons::SEARCH, 12.0, theme::c(TEXT_MUTED)))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(theme::c(TEXT_MUTED))
                            .child("搜索接收数据…"),
                    ),
            )
            .child(div().flex_1())
            .child(link_button(
                "term-follow",
                if auto_follow { "暂停跟随" } else { "恢复跟随" },
                cx.listener(|this, _, _, cx| {
                    this.auto_follow = !this.auto_follow;
                    cx.notify();
                }),
            ))
            .child(link_button("term-export", "导出", |_, _, _| {}))
                            .child(link_button("term-clear", "清空", |_, _, _| {}))
    }

    fn terminal_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let filter = self.filter;
        let show_hex = self.show_hex;
        let selected_row = self.selected_row;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(self.terminal_toolbar(cx))
            .child(
                div()
                    .id("term-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .py(px(4.))
                    .children(
                        TERM_LINES
                            .iter()
                            .enumerate()
                            .filter(move |(_, line)| match filter {
                                1 => line.dir == "RX",
                                2 => line.dir == "TX",
                                _ => true,
                            })
                            .map(|(index, line)| {
                                let (fg, bg, msg_color) = match line.tone {
                                    1 => (ACCENT_SOFT, 0x7C8CFF1F, ACCENT_SOFT),
                                    2 => (RED, 0xF871711A, RED),
                                    3 => (AMBER, 0xF6C4531A, AMBER),
                                    _ => (CYAN, 0x5EEAD41A, TEXT_PRIMARY),
                                };
                                let selected = selected_row == Some(index);
                                div()
                                    .id(("term-row", index))
                                    .flex()
                                    .items_center()
                                    .gap(px(9.))
                                    .h(px(27.))
                                    .flex_shrink_0()
                                    .px(px(14.))
                                    .cursor_pointer()
                                    .when(selected, |el| el.bg(theme::a(0x7C8CFF14)))
                                    .hover(|style| style.bg(theme::a(0xFFFFFF08)))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.selected_row = Some(index);
                                        cx.notify();
                                    }))
                                    .child(
                                        div()
                                            .w(px(86.))
                                            .flex_shrink_0()
                                            .font(theme::mono_font(FontWeight::NORMAL))
                                            .text_size(px(10.5))
                                            .text_color(theme::c(TEXT_FAINT))
                                            .child(line.time),
                                    )
                                    .child(div().w(px(36.)).flex_shrink_0().child(badge(line.dir, fg, bg)))
                                    .child(
                                        div()
                                            .flex_1()
                                            .overflow_hidden()
                                            .font(if show_hex {
                                                theme::mono_font(FontWeight::NORMAL)
                                            } else {
                                                theme::mono_font(FontWeight::NORMAL)
                                            })
                                            .text_size(px(11.5))
                                            .text_color(theme::c(msg_color))
                                            .child(line.msg),
                                    )
                                    .when(show_hex, |el| {
                                        el.child(
                                            div()
                                                .flex_shrink_0()
                                                .font(theme::mono_font(FontWeight::NORMAL))
                                                .text_size(px(10.))
                                                .text_color(theme::c(TEXT_FAINT))
                                                .child("0x4D 0x31 0x30 0x35"),
                                        )
                                    })
                            }),
                    ),
            )
    }

    fn log_view(&self, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(12.))
                    .py(px(8.))
                    .flex_shrink_0()
                    .border_b_1()
                    .border_color(theme::c(BORDER_SUBTLE))
                    .child(chip("log-all", "全部", true, |_, _, _| {}))
                    .child(chip("log-info", "INFO", false, |_, _, _| {}))
                    .child(chip("log-warn", "WARN", false, |_, _, _| {}))
                    .child(chip("log-error", "ERROR", false, |_, _, _| {}))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .px(px(9.))
                            .py(px(5.))
                            .rounded(px(6.))
                            .bg(theme::c(theme::BG_INPUT))
                            .border_1()
                            .border_color(theme::c(BORDER))
                            .child(icon(icons::SEARCH, 12.0, theme::c(TEXT_MUTED)))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(theme::c(TEXT_MUTED))
                                    .child("搜索日志或来源…"),
                            ),
                    )
                    .child(div().flex_1())
                    .child(link_button("log-export", "导出", |_, _, _| {}))
                    .child(link_button("log-clear", "清空", |_, _, _| {})),
            )
            .child(
                div()
                    .id("log-scroll")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .py(px(4.))
                    .children(LOG_LINES.iter().enumerate().map(|(index, line)| {
                        let (fg, bg) = match line.level {
                            "ERROR" => (RED, 0xF871711A),
                            "WARN" => (AMBER, 0xF6C4531A),
                            _ => (CYAN, 0x5EEAD41A),
                        };
                        div()
                            .id(("log-row", index))
                            .flex()
                            .items_center()
                            .gap(px(9.))
                            .h(px(27.))
                            .flex_shrink_0()
                            .px(px(14.))
                            .hover(|style| style.bg(theme::a(0xFFFFFF08)))
                            .child(
                                div()
                                    .w(px(86.))
                                    .flex_shrink_0()
                                    .font(theme::mono_font(FontWeight::NORMAL))
                                    .text_size(px(10.5))
                                    .text_color(theme::c(TEXT_FAINT))
                                    .child(line.time),
                            )
                            .child(div().w(px(48.)).flex_shrink_0().child(badge(line.level, fg, bg)))
                            .child(
                                div()
                                    .w(px(108.))
                                    .flex_shrink_0()
                                    .overflow_hidden()
                                    .font(theme::mono_font(FontWeight::NORMAL))
                                    .text_size(px(11.))
                                    .text_color(theme::c(TEXT_MUTED))
                                    .child(line.source),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .overflow_hidden()
                                    .text_size(px(11.5))
                                    .text_color(theme::c(TEXT_PRIMARY))
                                    .child(line.msg),
                            )
                    })),
            )
    }

    fn divider(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let resizing = self.resizing;
        div()
            .id("dock-divider")
            .group("dock-divider")
            .w_full()
            .h(px(layout::DIVIDER_HEIGHT))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .cursor_row_resize()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.resizing = true;
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(
                div()
                    .w_full()
                    .h(px(2.))
                    .rounded_full()
                    .bg(if resizing {
                        theme::c(ACCENT)
                    } else {
                        theme::c(BORDER_SUBTLE)
                    })
                    .group_hover("dock-divider", |style| style.bg(theme::c(ACCENT))),
            )
    }

    fn collapsed_sender_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("sender-expand")
            .flex()
            .items_center()
            .justify_between()
            .h(px(layout::COLLAPSED_SENDER_HEIGHT))
            .flex_shrink_0()
            .px(px(12.))
            .rounded(px(theme::RADIUS_MD))
            .bg(theme::c(theme::BG_PANEL))
            .border_1()
            .border_color(theme::c(BORDER_SUBTLE))
            .cursor_pointer()
            .hover(|style| {
                style
                    .bg(theme::c(theme::BG_ELEVATED))
                    .border_color(theme::c(BORDER_STRONG))
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.sender_visible = true;
                this.persist();
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .text_size(px(11.5))
                    .font(theme::ui_font(FontWeight::SEMIBOLD))
                    .text_color(theme::c(TEXT_SECONDARY))
                    .child(icon(icons::SEND, 12.5, theme::c(TEXT_MUTED)))
                    .child("发送器已折叠"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(11.))
                    .text_color(theme::c(TEXT_MUTED))
                    .child("展开")
                    .child(icon(icons::CHEVRON_UP, 11.0, theme::c(TEXT_MUTED))),
            )
    }

    fn sender_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let sender_hex = self.sender_hex;
        let crlf = self.crlf;
        let periodic = self.periodic;
        let dtr = self.dtr;
        let rts = self.rts;
        card()
            .size_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .h(px(40.))
                    .flex_shrink_0()
                    .px(px(12.))
                    .border_b_1()
                    .border_color(theme::c(BORDER_SUBTLE))
                    .child(
                        div()
                            .font(theme::ui_font(FontWeight::SEMIBOLD))
                            .text_size(px(12.))
                            .text_color(theme::c(TEXT_PRIMARY))
                            .child("发送"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .p(px(2.))
                            .rounded(px(7.))
                            .bg(theme::a(0xFFFFFF06))
                            .border_1()
                            .border_color(theme::c(BORDER_SUBTLE))
                            .child(
                                div()
                                    .id("send-text")
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .when(!sender_hex, |el| {
                                        el.bg(theme::c(BG_ELEVATED))
                                            .text_color(theme::c(TEXT_PRIMARY))
                                    })
                                    .when(sender_hex, |el| el.text_color(theme::c(TEXT_MUTED)))
                                    .font(theme::ui_font(FontWeight::MEDIUM))
                                    .text_size(px(11.))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.sender_hex = false;
                                        cx.notify();
                                    }))
                                    .child("文本"),
                            )
                            .child(
                                div()
                                    .id("send-hex")
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(5.))
                                    .cursor_pointer()
                                    .when(sender_hex, |el| {
                                        el.bg(theme::c(BG_ELEVATED))
                                            .text_color(theme::c(TEXT_PRIMARY))
                                    })
                                    .when(!sender_hex, |el| el.text_color(theme::c(TEXT_MUTED)))
                                    .font(theme::ui_font(FontWeight::MEDIUM))
                                    .text_size(px(11.))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.sender_hex = true;
                                        cx.notify();
                                    }))
                                    .child("HEX"),
                            ),
                    )
                    .child(chip("send-history", "历史 12", false, |_, _, _| {}))
                    .child(chip(
                        "send-crlf",
                        "CRLF",
                        crlf,
                        cx.listener(|this, _, _, cx| {
                            this.crlf = !this.crlf;
                            cx.notify();
                        }),
                    ))
                    .child(div().flex_1())
                    .child(icon_button(
                        "send-collapse",
                        icons::CHEVRON_DOWN,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.sender_visible = false;
                            this.persist();
                            cx.notify();
                        }),
                    )),
            )
            .child(
                // 编辑区
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .flex_1()
                    .min_h(px(0.))
                    .px(px(14.))
                    .py(px(10.))
                    .overflow_hidden()
                    .font(theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(12.))
                    .text_color(theme::c(TEXT_PRIMARY))
                    .children(
                        [
                            "M104 S215",
                            "M105",
                            "M114",
                            "M155 S30",
                            "M109 S215",
                            "M84",
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(index, line)| {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(12.))
                                .h(px(21.))
                                .flex_shrink_0()
                                .child(
                                    div()
                                        .w(px(16.))
                                        .text_size(px(10.))
                                        .text_color(theme::c(TEXT_FAINT))
                                        .child(format!("{}", index + 1)),
                                )
                                .child(
                                    div()
                                        .text_color(theme::c(if index == 0 {
                                            TEXT_PRIMARY
                                        } else {
                                            TEXT_SECONDARY
                                        }))
                                        .child(line),
                                )
                        }),
                    ),
            )
            .child(
                // 底部操作条
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .h(px(42.))
                    .flex_shrink_0()
                    .px(px(12.))
                    .border_t_1()
                    .border_color(theme::c(BORDER_SUBTLE))
                    .bg(theme::a(0xFFFFFF03))
                    .child(checkbox(
                        "send-periodic",
                        "周期发送",
                        periodic,
                        cx.listener(|this, _, _, cx| {
                            this.periodic = !this.periodic;
                            cx.notify();
                        }),
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(5.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .px(px(8.))
                                    .py(px(3.))
                                    .w(px(56.))
                                    .rounded(px(5.))
                                    .bg(theme::c(theme::BG_INPUT))
                                    .border_1()
                                    .border_color(theme::c(BORDER))
                                    .font(theme::mono_font(FontWeight::MEDIUM))
                                    .text_size(px(11.))
                                    .text_color(theme::c(if periodic {
                                        TEXT_PRIMARY
                                    } else {
                                        TEXT_MUTED
                                    }))
                                    .child("1000"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(theme::c(TEXT_MUTED))
                                    .child("ms"),
                            ),
                    )
                    .child(checkbox(
                        "send-dtr",
                        "DTR",
                        dtr,
                        cx.listener(|this, _, _, cx| {
                            this.dtr = !this.dtr;
                            cx.notify();
                        }),
                    ))
                    .child(checkbox(
                        "send-rts",
                        "RTS",
                        rts,
                        cx.listener(|this, _, _, cx| {
                            this.rts = !this.rts;
                            cx.notify();
                        }),
                    ))
                    .child(div().flex_1())
                    .child(ghost_button("send-clear", None, "清空", |_, _, _| {}))
                    .child(primary_button("send-send", icons::SEND, "发送", |_, _, _| {})),
            )
    }

    fn devices_drawer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let connected = self.connected;
        let auto_reconnect = self.auto_reconnect;
        div()
            .flex()
            .flex_col()
            .w(px(316.))
            .h_full()
            .flex_shrink_0()
            .bg(theme::c(BG_SIDEBAR))
            .border_l_1()
            .border_color(theme::c(BORDER_SUBTLE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(48.))
                    .flex_shrink_0()
                    .px(px(14.))
                    .border_b_1()
                    .border_color(theme::c(BORDER_SUBTLE))
                    .child(
                        div()
                            .font(theme::ui_font(FontWeight::SEMIBOLD))
                            .text_size(px(12.5))
                            .text_color(theme::c(TEXT_PRIMARY))
                            .child("设备与连接"),
                    )
                    .child(icon_button(
                        "drawer-close",
                        icons::CLOSE,
                        false,
                        cx.listener(|this, _, _, cx| {
                            this.devices_open = false;
                            this.persist();
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .id("drawer-scroll")
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .px(px(14.))
                    .py(px(12.))
                    // 当前连接
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(section_title("当前连接"))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(9.))
                                    .p(px(9.))
                                    .rounded(px(8.))
                                    .bg(theme::c(BG_ELEVATED))
                                    .border_1()
                                    .border_color(theme::a(0x7C8CFF2E))
                                    .child(
                                        div()
                                            .size(px(7.))
                                            .rounded_full()
                                            .bg(theme::c(if connected { GREEN } else { RED })),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(1.))
                                            .flex_1()
                                            .child(
                                                div()
                                                    .font(theme::mono_font(FontWeight::SEMIBOLD))
                                                    .text_size(px(12.))
                                                    .text_color(theme::c(TEXT_PRIMARY))
                                                    .child("COM4"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(10.))
                                                    .text_color(theme::c(TEXT_MUTED))
                                                    .child("115200 8N1 · 主控板"),
                                            ),
                                    )
                                    .child(mini_button(
                                        "drawer-disconnect",
                                        if connected { "断开" } else { "连接" },
                                        false,
                                        cx.listener(|this, _, _, cx| {
                                            this.connected = !this.connected;
                                            cx.notify();
                                        }),
                                    )),
                            )
                            .child(field("别名", "主控板"))
                            .child(checkbox(
                                "drawer-reconnect",
                                "串口拔出后自动重连",
                                auto_reconnect,
                                cx.listener(|this, _, _, cx| {
                                    this.auto_reconnect = !this.auto_reconnect;
                                    cx.notify();
                                }),
                            )),
                    )
                    // 串口参数
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(section_title("串口参数"))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .child(div().flex_1().child(field("波特率", "115200")))
                                    .child(div().flex_1().child(field("数据位", "8"))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .child(div().flex_1().child(field("停止位", "1")))
                                    .child(div().flex_1().child(field("校验", "无"))),
                            ),
                    )
                    // 其他端口
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(section_title("其他端口"))
                            .child(port_row("COM1", "温度传感器", "连接", false, "port-com1"))
                            .child(port_row("COM2", "备用", "连接", false, "port-com2"))
                            .child(port_row("Klipper", "192.168.1.20:7125", "连接", false, "port-klipper"))
                            .child(port_row(
                                "COM4",
                                "已拔出，连接仍打开",
                                "强制关闭",
                                true,
                                "port-com4",
                            )),
                    )
                    // 网络端口
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(section_title("网络端口"))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px(px(9.))
                                    .py(px(7.))
                                    .rounded(px(6.))
                                    .border_1()
                                    .border_dashed()
                                    .border_color(theme::c(theme::BORDER_STRONG))
                                    .cursor_pointer()
                                    .text_size(px(10.5))
                                    .text_color(theme::c(TEXT_MUTED))
                                    .hover(|style| {
                                        style
                                            .border_color(theme::a(0xFFFFFF33))
                                            .text_color(theme::c(TEXT_PRIMARY))
                                    })
                                    .child("+ 添加网络端口"),
                            ),
                    ),
            )
    }

    fn status_bar(&self) -> impl IntoElement {
        let connected = self.connected;
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .h(px(34.))
            .flex_shrink_0()
            .px(px(14.))
            .bg(theme::c(0x0C0E15))
            .border_t_1()
            .border_color(theme::c(BORDER_SUBTLE))
            .font(theme::mono_font(FontWeight::NORMAL))
            .text_size(px(10.5))
            .text_color(theme::c(TEXT_MUTED))
            .child(
                div()
                    .size(px(6.))
                    .rounded_full()
                    .bg(theme::c(if connected { GREEN } else { RED })),
            )
            .child(
                div()
                    .font(theme::ui_font(FontWeight::SEMIBOLD))
                    .text_size(px(11.))
                    .text_color(theme::c(if connected { GREEN } else { RED }))
                    .child("COM4"),
            )
            .child("115200 8-N-1")
            .child("RX 12.4 KB/s")
            .child("TX 0.8 KB/s")
            .child("12,480 行")
            .child(div().flex_1())
            .child("v3.0.0")
            .child("GPUI 0.3.0")
    }
}

impl Render for Showcase {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let viewport_height = window.viewport_size().height.as_f32();
        let geometry = layout::dock_geometry(viewport_height, self.main_ratio, self.sender_visible);
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(theme::c(BG_APP))
            .text_color(theme::c(TEXT_PRIMARY))
            .font(theme::ui_font(FontWeight::NORMAL))
            .child(self.top_bar(cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w(px(0.))
                            .min_h(px(0.))
                            .px(px(14.))
                            .py(px(layout::DOCK_V_PADDING))
                            .overflow_hidden()
                            .child(self.dock_panel(cx))
                            .when(self.sender_visible, |el| {
                                el.child(self.divider(cx)).child(
                                    div()
                                        .h(px(geometry.sender_height))
                                        .flex_shrink_0()
                                        .child(self.sender_panel(cx)),
                                )
                            })
                            .when(!self.sender_visible, |el| {
                                el.child(self.collapsed_sender_bar(cx))
                            }),
                    )
                    .when(self.devices_open, |el| el.child(self.devices_drawer(cx))),
            )
            .child(self.status_bar())
            .when(self.resizing, |el| {
                // 拖拽期间用透明遮罩接管指针，指针移出分割条也不会丢失拖拽。
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .occlude()
                        .cursor_row_resize()
                        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                            let viewport_height = window.viewport_size().height.as_f32();
                            this.main_ratio = layout::ratio_from_pointer(
                                event.position.y.as_f32(),
                                viewport_height,
                            );
                            cx.notify();
                        }))
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.resizing = false;
                                this.persist();
                                cx.notify();
                            }),
                        ),
                )
            })
    }
}

fn port_row(
    name: &'static str,
    sub: &'static str,
    action: &'static str,
    warn: bool,
    id: &'static str,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .py(px(5.))
        .child(
            div()
                .size(px(6.))
                .rounded_full()
                .bg(theme::c(if warn { AMBER } else { TEXT_FAINT })),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(1.))
                .flex_1()
                .child(
                    div()
                        .font(theme::mono_font(FontWeight::MEDIUM))
                        .text_size(px(11.5))
                        .text_color(theme::c(TEXT_SECONDARY))
                        .child(name),
                )
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(theme::c(TEXT_MUTED))
                        .child(sub),
                ),
        )
        .child(mini_button(id, action, warn, |_, _, _| {}))
}

fn main() {
    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1320.0), px(850.0)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1080.0), px(700.0))),
                titlebar: Some(TitlebarOptions {
                    title: Some(SharedString::from("硬件调试工作台")),
                    appears_transparent: false,
                    traffic_light_position: None,
                }),
                ..Default::default()
            },
            |_, cx| cx.new(|_| Showcase::new()),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
