//! 硬件调试工作台 · GPUI 视觉原型。
//!
//! 布局对齐原工程（`crates/app/src/shared_shell.rs` / `docs/design/ui-review-v2.html`）：
//! 顶栏 → 中央 Dock（接收/日志 + 底部发送器）→ 右侧「设备与连接」抽屉 → 状态栏。
//! 验证「裸 GPUI + 自研设计系统」能否达到前端级视觉质量。

mod components;
mod dock;
mod icons;
mod layout;
mod perf;
mod theme;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::mpsc::{Receiver, sync_channel};
use std::time::{Duration, Instant};

use dock::{DockNode, DockTree, DropZone, PanelKind, TabDrag, TabPane};
use gpui::{
    AnyElement, App, Bounds, Context, Div, FontWeight, MouseButton, MouseMoveEvent, Pixels, Point,
    Render, SharedString, Stateful, TitlebarOptions, UniformListScrollHandle, Window, WindowBounds,
    WindowOptions, canvas, div, linear_color_stop, linear_gradient, prelude::*, px, relative, size,
    uniform_list,
};
use gpui_platform::application;
use perf::{PerfLog, PerfStore, ProducerControl, RateMeter};

use components::{
    badge, card, checkbox, chip, field, ghost_button, icon_button, link_button, mini_button,
    primary_button, section_title, waveform,
};
use icons::icon;
use theme::{
    ACCENT, ACCENT_SOFT, AMBER, BG_APP, BG_ELEVATED, BG_SIDEBAR, BORDER, BORDER_STRONG,
    BORDER_SUBTLE, CYAN, GREEN, PURPLE, RED, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

struct TermLine {
    time: &'static str,
    dir: &'static str,
    msg: &'static str,
    tone: u8,
}

const TERM_LINES: &[TermLine] = &[
    TermLine {
        time: "14:32:08.412",
        dir: "RX",
        msg: "$GPGGA,123519,4807.038,N,01131.000,E,1,08,0.9,545.4,M,46.9,M,,*47",
        tone: 0,
    },
    TermLine {
        time: "14:32:08.415",
        dir: "RX",
        msg: "[Klipper] MCU 'mcu' config loaded",
        tone: 0,
    },
    TermLine {
        time: "14:32:08.420",
        dir: "TX",
        msg: "M105",
        tone: 1,
    },
    TermLine {
        time: "14:32:08.512",
        dir: "RX",
        msg: "T:210.4 /210.0 B:60.1 /60.0",
        tone: 0,
    },
    TermLine {
        time: "14:32:08.530",
        dir: "RX",
        msg: "!! ADC out of range",
        tone: 2,
    },
    TermLine {
        time: "14:32:08.534",
        dir: "RX",
        msg: "ok",
        tone: 0,
    },
    TermLine {
        time: "14:32:08.701",
        dir: "RX",
        msg: "// probe: triggered @ 1.234",
        tone: 0,
    },
    TermLine {
        time: "14:32:08.720",
        dir: "RX",
        msg: "echo: cold extrusion prevented",
        tone: 3,
    },
    TermLine {
        time: "14:32:08.905",
        dir: "TX",
        msg: "M104 S215",
        tone: 1,
    },
    TermLine {
        time: "14:32:09.010",
        dir: "RX",
        msg: "ok T:210.4 /210.0 B:60.1 /60.0",
        tone: 0,
    },
    TermLine {
        time: "14:32:09.112",
        dir: "RX",
        msg: "echo: busy processing command",
        tone: 3,
    },
    TermLine {
        time: "14:32:09.208",
        dir: "RX",
        msg: "{\"temp\":210.4,\"target\":210.0,\"bed\":60.1}",
        tone: 0,
    },
    TermLine {
        time: "14:32:09.310",
        dir: "TX",
        msg: "M114",
        tone: 1,
    },
    TermLine {
        time: "14:32:09.402",
        dir: "RX",
        msg: "X:120.00 Y:80.00 Z:10.00 E:0.00",
        tone: 0,
    },
    TermLine {
        time: "14:32:09.480",
        dir: "RX",
        msg: "ok P15 B3",
        tone: 0,
    },
    TermLine {
        time: "14:32:09.512",
        dir: "TX",
        msg: "M155 S30",
        tone: 1,
    },
    TermLine {
        time: "14:32:09.603",
        dir: "RX",
        msg: "T:210.6 /210.0 B:60.2 /60.0",
        tone: 0,
    },
    TermLine {
        time: "14:32:09.720",
        dir: "RX",
        msg: "echo: unknown command \"M999\"",
        tone: 3,
    },
];

struct LogEntry {
    time: &'static str,
    level: &'static str,
    source: &'static str,
    msg: &'static str,
}

const LOG_LINES: &[LogEntry] = &[
    LogEntry {
        time: "14:32:01.120",
        level: "INFO",
        source: "transport",
        msg: "端口 COM4 已打开，波特率 115200",
    },
    LogEntry {
        time: "14:32:01.182",
        level: "INFO",
        source: "databus",
        msg: "订阅主题 sensor/# 成功",
    },
    LogEntry {
        time: "14:32:02.006",
        level: "INFO",
        source: "plugin:klipper",
        msg: "插件已加载，注册 2 个面板",
    },
    LogEntry {
        time: "14:32:03.342",
        level: "WARN",
        source: "transport",
        msg: "接收队列水位 72%，已启用批量摄入",
    },
    LogEntry {
        time: "14:32:04.118",
        level: "INFO",
        source: "lua",
        msg: "serial-shell 初始化完成",
    },
    LogEntry {
        time: "14:32:05.580",
        level: "ERROR",
        source: "transport",
        msg: "帧校验失败，已丢弃 1 帧（0x0A 0x55）",
    },
    LogEntry {
        time: "14:32:06.004",
        level: "INFO",
        source: "app",
        msg: "布局已保存到 workspace.json",
    },
    LogEntry {
        time: "14:32:07.221",
        level: "WARN",
        source: "databus",
        msg: "lossy_bounded 订阅者丢弃 12 条旧事件",
    },
    LogEntry {
        time: "14:32:08.412",
        level: "INFO",
        source: "transport",
        msg: "RX 1,024 字节 / 32 帧",
    },
    LogEntry {
        time: "14:32:09.920",
        level: "INFO",
        source: "app",
        msg: "任务队列空闲",
    },
];

#[derive(Clone, Copy)]
enum ResizeTarget {
    Sender,
    Split { id: u64, axis: dock::Axis },
}

struct Showcase {
    connected: bool,
    devices_open: bool,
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
    resize: Option<ResizeTarget>,
    dock: DockTree,
    dragging_tab: Option<TabDrag>,
    split_bounds: Rc<RefCell<HashMap<u64, Bounds<Pixels>>>>,
    perf_store: Rc<RefCell<PerfStore>>,
    perf_control: ProducerControl,
    perf_rate: RateMeter,
    perf_scroll: UniformListScrollHandle,
    perf_auto_follow: bool,
    perf_phase: f32,
}

impl Showcase {
    fn new(cx: &mut Context<Self>) -> Self {
        let saved = layout::load_layout(&layout::layout_path());
        let perf_store = Rc::new(RefCell::new(PerfStore::seeded(perf::SEED_LINES)));
        let (tx, rx) = sync_channel::<Vec<PerfLog>>(perf::CHANNEL_BATCHES);
        let perf_control = ProducerControl::new(perf::DEFAULT_RATE);
        perf::spawn_producer(tx, perf::SEED_LINES as u64, perf_control.clone());
        Self::start_perf_loop(cx, rx);
        Self {
            connected: true,
            devices_open: saved.devices_open,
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
            resize: None,
            dock: saved.dock,
            dragging_tab: None,
            split_bounds: Rc::new(RefCell::new(HashMap::new())),
            perf_store,
            perf_control,
            perf_rate: RateMeter::new(Instant::now()),
            perf_scroll: UniformListScrollHandle::default(),
            perf_auto_follow: true,
            perf_phase: 0.0,
        }
    }

    fn start_perf_loop(cx: &mut Context<Self>, rx: Receiver<Vec<PerfLog>>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let updated = this.update(cx, |this, cx| {
                    let added = this.drain_perf(&rx);
                    this.perf_phase = (this.perf_phase + 0.11) % std::f32::consts::TAU;
                    let perf_visible = this.dock.active_contains(PanelKind::Perf);
                    if added > 0 && perf_visible && this.perf_auto_follow {
                        this.perf_scroll.scroll_to_bottom();
                    }
                    if perf_visible {
                        cx.notify();
                    }
                });
                if updated.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    fn drain_perf(&mut self, rx: &Receiver<Vec<PerfLog>>) -> usize {
        let mut added = 0usize;
        {
            let mut store = self.perf_store.borrow_mut();
            while let Ok(batch) = rx.try_recv() {
                added += batch.len();
                store.ingest(batch);
            }
        }
        self.perf_rate.record(added as u64, Instant::now());
        added
    }

    fn snapshot(&self) -> layout::LayoutState {
        layout::LayoutState {
            main_ratio: self.main_ratio,
            devices_open: self.devices_open,
            sender_visible: self.sender_visible,
            dock: self.dock.clone(),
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
                    .child(div().size(px(7.)).rounded_full().bg(theme::c(if connected {
                        GREEN
                    } else {
                        RED
                    })))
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
            .child(icon_button(
                "top-reconnect",
                icons::REFRESH,
                false,
                |_, _, _| {},
            ))
            .child(div().flex_1())
            .child(ghost_button(
                "top-reset-layout",
                None,
                "重置布局",
                cx.listener(|this, _, _, cx| {
                    this.dock.reset();
                    this.dragging_tab = None;
                    this.resize = None;
                    this.persist();
                    cx.notify();
                }),
            ))
            .child(ghost_button("top-more", None, "更多 ⋯", |_, _, _| {}))
    }

    fn dock_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .child(self.render_dock_node(&self.dock.root, cx))
    }

    fn render_dock_node(&self, node: &DockNode, cx: &mut Context<Self>) -> AnyElement {
        match node {
            DockNode::Tabs(pane) => self.render_pane(pane, cx).into_any_element(),
            DockNode::Split(split) => {
                let id = split.id;
                let axis = split.axis;
                let ratio = split
                    .ratio
                    .clamp(dock::MIN_SPLIT_RATIO, dock::MAX_SPLIT_RATIO);
                let first = self.render_dock_node(&split.first, cx);
                let second = self.render_dock_node(&split.second, cx);
                let divider = self.split_divider(id, axis, cx);
                let bounds_map = self.split_bounds.clone();
                let observer = canvas(
                    move |bounds, _, _| {
                        bounds_map.borrow_mut().insert(id, bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0();
                match axis {
                    dock::Axis::Horizontal => div()
                        .relative()
                        .flex()
                        .flex_row()
                        .size_full()
                        .min_w(px(0.))
                        .min_h(px(0.))
                        .child(observer)
                        .child(
                            div()
                                .flex_basis(relative(ratio))
                                .min_w(px(0.))
                                .h_full()
                                .flex_shrink_0()
                                .child(first),
                        )
                        .child(divider)
                        .child(div().flex_1().min_w(px(0.)).h_full().child(second))
                        .into_any_element(),
                    dock::Axis::Vertical => div()
                        .relative()
                        .flex()
                        .flex_col()
                        .size_full()
                        .min_w(px(0.))
                        .min_h(px(0.))
                        .child(observer)
                        .child(
                            div()
                                .flex_basis(relative(ratio))
                                .min_h(px(0.))
                                .w_full()
                                .flex_shrink_0()
                                .child(first),
                        )
                        .child(divider)
                        .child(div().flex_1().min_h(px(0.)).w_full().child(second))
                        .into_any_element(),
                }
            }
        }
    }

    fn render_pane(&self, pane: &TabPane, cx: &mut Context<Self>) -> Div {
        let pane_id = pane.id;
        let active = pane.active_panel().unwrap_or(PanelKind::Terminal);
        let dragging = self.dragging_tab.is_some();
        card()
            .size_full()
            .min_w(px(0.))
            .min_h(px(0.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(40.))
                    .flex_shrink_0()
                    .px(px(8.))
                    .border_b_1()
                    .border_color(theme::c(BORDER_SUBTLE))
                    .on_drop(cx.listener(move |this, drag: &TabDrag, _, cx| {
                        this.handle_tab_drop(*drag, pane_id, DropZone::Center, cx);
                    }))
                    .child(
                        div().flex().items_center().gap(px(2.)).children(
                            pane.tabs
                                .iter()
                                .map(|panel| self.pane_tab(pane_id, *panel, *panel == active, cx)),
                        ),
                    )
                    .child(
                        div()
                            .pr(px(4.))
                            .text_size(px(10.5))
                            .text_color(theme::c(TEXT_FAINT))
                            .child(active.meta()),
                    ),
            )
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(0.))
                    .min_h(px(0.))
                    .child(self.render_panel(active, cx))
                    .when(dragging, |el| {
                        el.child(
                            div()
                                .absolute()
                                .inset_0()
                                .child(
                                    self.drop_zone(pane_id, DropZone::Left, "左", cx)
                                        .left(px(0.))
                                        .top(px(0.))
                                        .bottom(px(0.))
                                        .w(px(44.)),
                                )
                                .child(
                                    self.drop_zone(pane_id, DropZone::Right, "右", cx)
                                        .right(px(0.))
                                        .top(px(0.))
                                        .bottom(px(0.))
                                        .w(px(44.)),
                                )
                                .child(
                                    self.drop_zone(pane_id, DropZone::Top, "上", cx)
                                        .left(px(44.))
                                        .right(px(44.))
                                        .top(px(0.))
                                        .h(px(44.)),
                                )
                                .child(
                                    self.drop_zone(pane_id, DropZone::Bottom, "下", cx)
                                        .left(px(44.))
                                        .right(px(44.))
                                        .bottom(px(0.))
                                        .h(px(44.)),
                                )
                                .child(
                                    self.drop_zone(pane_id, DropZone::Center, "合并", cx)
                                        .left(px(44.))
                                        .right(px(44.))
                                        .top(px(44.))
                                        .bottom(px(44.)),
                                ),
                        )
                    }),
            )
    }

    fn render_panel(&self, panel: PanelKind, cx: &mut Context<Self>) -> AnyElement {
        match panel {
            PanelKind::Terminal => self.terminal_view(cx).into_any_element(),
            PanelKind::Logs => self.log_view(cx).into_any_element(),
            PanelKind::Perf => self.perf_view(cx).into_any_element(),
        }
    }

    fn pane_tab(
        &self,
        pane_id: u64,
        panel: PanelKind,
        active: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let drag = TabDrag { pane_id, panel };
        let weak = cx.weak_entity();
        let tab_id = pane_id * 100 + panel as u64;
        div()
            .id(("dock-tab", tab_id))
            .relative()
            .flex()
            .items_center()
            .gap(px(5.))
            .h(px(32.))
            .px(px(9.))
            .rounded(px(7.))
            .cursor_pointer()
            .text_size(px(12.))
            .font(theme::ui_font(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            }))
            .when(active, |el| {
                el.bg(theme::a(0x7C8CFF1A))
                    .text_color(theme::c(TEXT_PRIMARY))
            })
            .when(!active, |el| el.text_color(theme::c(TEXT_MUTED)))
            .hover(|style| {
                style
                    .bg(theme::c(theme::BG_HOVER))
                    .text_color(theme::c(TEXT_PRIMARY))
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.dock.activate(pane_id, panel) {
                    this.persist();
                }
                this.dragging_tab = None;
                cx.notify();
            }))
            .on_drag(drag, move |info: &TabDrag, position, _, cx| {
                weak.update(cx, |this, cx| {
                    this.dragging_tab = Some(*info);
                    cx.notify();
                })
                .ok();
                cx.new(|_| TabDragGhost {
                    label: info.panel.title(),
                    position,
                })
            })
            .when(active, |el| {
                el.child(
                    div()
                        .absolute()
                        .bottom(px(0.))
                        .left(px(8.))
                        .right(px(8.))
                        .h(px(2.))
                        .rounded_full()
                        .bg(theme::c(ACCENT)),
                )
            })
            .child(panel.title())
    }

    fn drop_zone(
        &self,
        pane_id: u64,
        zone: DropZone,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let key = pane_id * 10 + zone as u64;
        div()
            .id(("dock-drop-zone", key))
            .absolute()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .border_1()
            .border_color(theme::a(0x7C8CFF33))
            .bg(theme::a(0x7C8CFF0D))
            .text_size(px(10.5))
            .font(theme::ui_font(FontWeight::SEMIBOLD))
            .text_color(theme::a(0x7C8CFFB3))
            .hover(|style| {
                style
                    .bg(theme::a(0x7C8CFF33))
                    .border_color(theme::c(ACCENT))
            })
            .on_drop(cx.listener(move |this, drag: &TabDrag, _, cx| {
                this.handle_tab_drop(*drag, pane_id, zone, cx);
            }))
            .child(label)
    }

    fn handle_tab_drop(
        &mut self,
        drag: TabDrag,
        target_pane: u64,
        zone: DropZone,
        cx: &mut Context<Self>,
    ) {
        if self.dock.drop_tab(drag, target_pane, zone) {
            self.persist();
        }
        self.dragging_tab = None;
        cx.notify();
    }

    fn split_divider(&self, id: u64, axis: dock::Axis, cx: &mut Context<Self>) -> Stateful<Div> {
        let active = matches!(
            self.resize,
            Some(ResizeTarget::Split { id: active_id, .. }) if active_id == id
        );
        let base = div()
            .id(("dock-split-divider", id))
            .flex_shrink_0()
            .flex()
            .items_center()
            .justify_center()
            .hover(|style| style.bg(theme::a(0x7C8CFF1A)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.resize = Some(ResizeTarget::Split { id, axis });
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        let base = match axis {
            dock::Axis::Horizontal => base.w(px(8.)).h_full().cursor_col_resize(),
            dock::Axis::Vertical => base.h(px(8.)).w_full().cursor_row_resize(),
        };
        base.child(
            div()
                .when(axis == dock::Axis::Horizontal, |el| el.w(px(2.)).h_full())
                .when(axis == dock::Axis::Vertical, |el| el.h(px(2.)).w_full())
                .bg(if active {
                    theme::c(ACCENT)
                } else {
                    theme::c(BORDER_SUBTLE)
                }),
        )
    }

    fn perf_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (count, capacity, ring_bytes) = {
            let store = self.perf_store.borrow();
            (store.len(), store.capacity(), store.byte_size_estimate())
        };
        let measured = self.perf_rate.rate();
        let target = self.perf_control.rate();
        let dropped = self.perf_control.dropped();
        let paused = self.perf_control.is_paused();
        let auto_follow = self.perf_auto_follow;
        let phase = self.perf_phase;
        let temperature = 24.6 + phase.sin() * 0.35;
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.))
            .min_h(px(0.))
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(32.))
                    .flex_shrink_0()
                    .px(px(12.))
                    .overflow_hidden()
                    .border_b_1()
                    .border_color(theme::c(BORDER_SUBTLE))
                    .child(stat_box("缓冲", format!("{} / {}", count, capacity), CYAN))
                    .child(stat_box("实际", format!("{:.0} 行/s", measured), GREEN))
                    .child(stat_box(
                        "丢弃",
                        format!("{}", dropped),
                        if dropped > 0 { AMBER } else { TEXT_MUTED },
                    ))
                    .child(stat_box(
                        "体积",
                        format!("{:.1} MB", ring_bytes as f32 / 1_048_576.0),
                        PURPLE,
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .h(px(34.))
                    .flex_shrink_0()
                    .px(px(12.))
                    .overflow_hidden()
                    .border_b_1()
                    .border_color(theme::c(BORDER_SUBTLE))
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(theme::c(TEXT_FAINT))
                            .child("目标行/s"),
                    )
                    .children(
                        [
                            ("perf-rate-2k", "2k", 2_000u32),
                            ("perf-rate-10k", "10k", 10_000),
                            ("perf-rate-40k", "40k", 40_000),
                        ]
                        .into_iter()
                        .map(|(id, label, rate)| {
                            chip(
                                id,
                                label,
                                target == rate,
                                cx.listener(move |this, _, _, cx| {
                                    this.perf_control.set_rate(rate);
                                    cx.notify();
                                }),
                            )
                        }),
                    )
                    .child(div().flex_1())
                    .child(chip(
                        "perf-follow",
                        "跟随尾部",
                        auto_follow,
                        cx.listener(|this, _, _, cx| {
                            this.perf_auto_follow = !this.perf_auto_follow;
                            if this.perf_auto_follow {
                                this.perf_scroll.scroll_to_bottom();
                            }
                            cx.notify();
                        }),
                    ))
                    .child(link_button(
                        "perf-pause",
                        if paused { "继续" } else { "暂停" },
                        cx.listener(|this, _, _, cx| {
                            let next = !this.perf_control.is_paused();
                            this.perf_control.set_paused(next);
                            cx.notify();
                        }),
                    ))
                    .child(link_button(
                        "perf-clear",
                        "清空",
                        cx.listener(|this, _, _, cx| {
                            this.perf_store.borrow_mut().clear();
                            cx.notify();
                        }),
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .h(px(104.))
                    .flex_shrink_0()
                    .mx(px(12.))
                    .my(px(8.))
                    .px(px(12.))
                    .rounded(px(9.))
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(theme::a(0x111522), 0.0),
                        linear_color_stop(theme::a(0x0C0F17), 1.0),
                    ))
                    .border_1()
                    .border_color(theme::c(BORDER_SUBTLE))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .w(px(124.))
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(theme::c(TEXT_FAINT))
                                    .child("实时波形 · 60 Hz"),
                            )
                            .child(
                                div()
                                    .font(theme::mono_font(FontWeight::SEMIBOLD))
                                    .text_size(px(23.))
                                    .text_color(theme::c(TEXT_PRIMARY))
                                    .child(format!("{:.2}", temperature)),
                            )
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(theme::c(GREEN))
                                    .child("CH0 · 平滑 2 s · 140 samples"),
                            ),
                    )
                    .child(div().flex_1().h_full().child(waveform(
                        phase,
                        theme::c(ACCENT),
                        theme::c(CYAN),
                    ))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(9.))
                    .px(px(14.))
                    .py(px(6.))
                    .flex_shrink_0()
                    .bg(theme::a(0xFFFFFF04))
                    .border_b_1()
                    .border_color(theme::c(BORDER_SUBTLE))
                    .font(theme::ui_font(FontWeight::SEMIBOLD))
                    .text_size(px(10.))
                    .text_color(theme::c(TEXT_FAINT))
                    .child(div().w(px(78.)).child("时间"))
                    .child(div().w(px(42.)).child("级别"))
                    .child(div().w(px(86.)).child("来源"))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(0.))
                            .child("消息（uniform_list 仅渲染可见行）"),
                    )
                    .child(div().w(px(42.)).child("字节")),
            )
            .child(
                div().flex().flex_col().flex_1().min_h(px(0.)).child(
                    uniform_list(
                        "perf-virtual-list",
                        count,
                        cx.processor(|this, range: std::ops::Range<usize>, _, _| {
                            let store = this.perf_store.borrow();
                            let mut rows = Vec::with_capacity(range.len().min(96));
                            for index in range {
                                let Some(record) = store.get(index) else {
                                    break;
                                };
                                let (fg, bg) = match record.level {
                                    3 => (RED, 0xF871711A),
                                    2 => (AMBER, 0xF6C4531A),
                                    1 => (CYAN, 0x5EEAD41A),
                                    _ => (ACCENT_SOFT, 0x7C8CFF1F),
                                };
                                rows.push(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(9.))
                                        .h(px(27.))
                                        .flex_shrink_0()
                                        .px(px(14.))
                                        .hover(|style| style.bg(theme::a(0xFFFFFF08)))
                                        .child(
                                            div()
                                                .w(px(78.))
                                                .flex_shrink_0()
                                                .font(theme::mono_font(FontWeight::NORMAL))
                                                .text_size(px(10.5))
                                                .text_color(theme::c(TEXT_FAINT))
                                                .child(perf::timestamp(record.seq)),
                                        )
                                        .child(div().w(px(42.)).flex_shrink_0().child(badge(
                                            record.level_name(),
                                            fg,
                                            bg,
                                        )))
                                        .child(
                                            div()
                                                .w(px(86.))
                                                .flex_shrink_0()
                                                .overflow_hidden()
                                                .font(theme::mono_font(FontWeight::NORMAL))
                                                .text_size(px(11.))
                                                .text_color(theme::c(TEXT_MUTED))
                                                .child(record.source),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w(px(0.))
                                                .overflow_hidden()
                                                .text_size(px(11.5))
                                                .text_color(theme::c(if record.level == 3 {
                                                    RED
                                                } else if record.level == 2 {
                                                    AMBER
                                                } else {
                                                    TEXT_PRIMARY
                                                }))
                                                .child(record.message.to_string()),
                                        )
                                        .child(
                                            div()
                                                .w(px(42.))
                                                .flex_shrink_0()
                                                .font(theme::mono_font(FontWeight::NORMAL))
                                                .text_size(px(10.))
                                                .text_color(theme::c(TEXT_FAINT))
                                                .child(format!("{}", record.bytes)),
                                        ),
                                );
                            }
                            rows
                        }),
                    )
                    .track_scroll(&self.perf_scroll)
                    .h_full(),
                ),
            )
    }

    fn terminal_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let filter = self.filter;
        let show_hex = self.show_hex;
        let show_raw = self.show_raw;
        let auto_follow = self.auto_follow;
        div()
            .flex()
            .flex_wrap()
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
                if auto_follow {
                    "暂停跟随"
                } else {
                    "恢复跟随"
                },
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
                                    .child(
                                        div()
                                            .w(px(36.))
                                            .flex_shrink_0()
                                            .child(badge(line.dir, fg, bg)),
                                    )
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
                    .flex_wrap()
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
                            .child(
                                div()
                                    .w(px(48.))
                                    .flex_shrink_0()
                                    .child(badge(line.level, fg, bg)),
                            )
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
        let resizing = matches!(self.resize, Some(ResizeTarget::Sender));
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
                    this.resize = Some(ResizeTarget::Sender);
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
                        ["M104 S215", "M105", "M114", "M155 S30", "M109 S215", "M84"]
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
                    .child(primary_button(
                        "send-send",
                        icons::SEND,
                        "发送",
                        |_, _, _| {},
                    )),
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
                            .child(port_row(
                                "Klipper",
                                "192.168.1.20:7125",
                                "连接",
                                false,
                                "port-klipper",
                            ))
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
            .child(div().size(px(6.)).rounded_full().bg(theme::c(if connected {
                GREEN
            } else {
                RED
            })))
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
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.dragging_tab.take().is_some() {
                        cx.notify();
                    }
                }),
            )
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
            .when_some(self.resize, |el, target| {
                // 拖拽期间用透明遮罩接管指针，指针移出分割条也不会丢失拖拽。
                let column = matches!(
                    target,
                    ResizeTarget::Split {
                        axis: dock::Axis::Horizontal,
                        ..
                    }
                );
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .occlude()
                        .when(column, |it| it.cursor_col_resize())
                        .when(!column, |it| it.cursor_row_resize())
                        .on_mouse_move(cx.listener(
                            move |this, event: &MouseMoveEvent, window, cx| match target {
                                ResizeTarget::Sender => {
                                    let viewport_height = window.viewport_size().height.as_f32();
                                    this.main_ratio = layout::ratio_from_pointer(
                                        event.position.y.as_f32(),
                                        viewport_height,
                                    );
                                    cx.notify();
                                }
                                ResizeTarget::Split { id, axis } => {
                                    let bounds = this
                                        .split_bounds
                                        .borrow()
                                        .get(&id)
                                        .copied()
                                        .unwrap_or_else(|| Bounds::default());
                                    let width = bounds.size.width.as_f32().max(1.0);
                                    let height = bounds.size.height.as_f32().max(1.0);
                                    let ratio = match axis {
                                        dock::Axis::Horizontal => {
                                            (event.position.x - bounds.origin.x).as_f32() / width
                                        }
                                        dock::Axis::Vertical => {
                                            (event.position.y - bounds.origin.y).as_f32() / height
                                        }
                                    };
                                    if this.dock.set_split_ratio(id, ratio) {
                                        cx.notify();
                                    }
                                }
                            },
                        ))
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.resize = None;
                                this.persist();
                                cx.notify();
                            }),
                        ),
                )
            })
    }
}

struct TabDragGhost {
    label: &'static str,
    position: Point<Pixels>,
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
                    .bg(theme::c(theme::BG_ELEVATED))
                    .border_1()
                    .border_color(theme::c(ACCENT))
                    .shadow(vec![
                        gpui::BoxShadow::new(px(0.), px(6.), theme::a(0x00000066).into())
                            .blur_radius(px(18.)),
                    ])
                    .text_size(px(11.5))
                    .font(theme::ui_font(FontWeight::SEMIBOLD))
                    .text_color(theme::c(TEXT_PRIMARY))
                    .child(self.label),
            )
    }
}

fn stat_box(label: &'static str, value: impl Into<SharedString>, color: u32) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .px(px(8.))
        .py(px(4.))
        .rounded(px(6.))
        .bg(theme::a(0xFFFFFF06))
        .border_1()
        .border_color(theme::c(BORDER_SUBTLE))
        .child(
            div()
                .text_size(px(10.))
                .text_color(theme::c(TEXT_FAINT))
                .child(label),
        )
        .child(
            div()
                .font(theme::mono_font(FontWeight::SEMIBOLD))
                .text_size(px(11.))
                .text_color(theme::c(color))
                .child(value.into()),
        )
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
        .child(div().size(px(6.)).rounded_full().bg(theme::c(if warn {
            AMBER
        } else {
            TEXT_FAINT
        })))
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
            |_, cx| cx.new(Showcase::new),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
