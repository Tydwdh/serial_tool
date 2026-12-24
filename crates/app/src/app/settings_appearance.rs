use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    AnimationExt as _, Context, Div, FontWeight, IntoElement, ParentElement, Role, SpringAnimation,
    SpringConfig, Stateful, Styled, Window, div, prelude::*, px,
};
use tool_ui::components::{ghost_button, section_title};
use tool_ui::controls::{
    SliderCallback, segmented_group, segmented_option, slider, stepper, toggle_switch,
};
use tool_ui::theme::{
    ACCENT, BG_PANEL, BORDER, BORDER_STRONG, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY, ThemeChoice,
    ThemePreview,
};

use crate::WorkbenchApp;
use crate::app::helpers::apply_theme_choice;
use crate::config::{self, UiDensity, WindowMaterial};

const DEFAULT_THEME_CHOICE_ID: &str = "__nebula_default__";

impl WorkbenchApp {
    pub(crate) fn settings_appearance(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_dir = config::user_themes_dir();
        let _ = std::fs::create_dir_all(&theme_dir);
        let open_dir = theme_dir.clone();
        div()
            .flex()
            .flex_col()
            .gap(tool_ui::theme::density_px(12.))
            .child(section_title("界面主题"))
            .child(
                div()
                    .text_size(tool_ui::theme::ui_text_px(11.5))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child("支持内置深浅色主题与用户目录 JSON 自定义主题，切换即时生效。"),
            )
            .child(self.settings_theme_choices(&theme_dir, cx))
            .child(self.settings_theme_buttons(open_dir, cx))
            .child(section_title("界面缩放与密度"))
            .child(self.settings_ui_font_row(cx))
            .child(self.settings_density_row(cx))
            .child(self.settings_mono_font_row(cx))
            .child(self.settings_window_material_row(cx))
            .child(self.settings_reduce_motion_row(cx))
    }

    fn settings_theme_choices(&self, theme_dir: &Path, cx: &mut Context<Self>) -> impl IntoElement {
        let choices = std::iter::once(ThemeChoice {
            id: DEFAULT_THEME_CHOICE_ID.to_owned(),
            name: "Nebula 默认".to_owned(),
            path: None,
            builtin: true,
            preview: tool_ui::theme::default_theme_preview(),
        })
        .chain(tool_ui::theme::discover_themes(theme_dir));
        let current = self.settings.theme_path.clone();
        let mut cards = Vec::new();
        for (index, choice) in choices.enumerate() {
            cards.push(self.theme_preview_card(index, choice, current.as_deref(), cx));
        }
        div()
            .flex()
            .flex_wrap()
            .gap(tool_ui::theme::density_px(8.))
            .children(cards)
    }

    fn theme_preview_card(
        &self,
        index: usize,
        choice: ThemeChoice,
        current: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let value = choice
            .path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| choice.id.clone());
        let selected = if current.is_none() {
            choice.id == DEFAULT_THEME_CHOICE_ID
        } else {
            current == Some(value.as_str())
        };
        let preview = choice.preview;
        let aria = if selected {
            format!("{}，当前主题", choice.name)
        } else {
            format!("切换到主题 {}", choice.name)
        };
        let tag = if selected {
            "当前"
        } else if preview.dark_mode {
            "深色"
        } else {
            "浅色"
        };
        div()
            .id(("theme-choice", index))
            .role(Role::Button)
            .aria_label(aria)
            .relative()
            .overflow_hidden()
            .w(px(142.))
            .p(px(7.))
            .rounded(px(9.))
            .cursor_pointer()
            .flex()
            .flex_col()
            .gap(px(6.))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER))
            .bg(tool_ui::theme::c(BG_PANEL))
            .shadow(vec![tool_ui::theme::card_shadow()])
            .when(!selected, |el| {
                el.hover(|hover| hover.border_color(tool_ui::theme::c(BORDER_STRONG)))
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                if value == DEFAULT_THEME_CHOICE_ID {
                    tool_ui::theme::reset_theme();
                    this.settings.theme_path = None;
                    this.status_message = "已应用默认主题：Nebula".to_owned();
                    this.persist();
                } else {
                    this.apply_theme_and_persist(&value);
                }
                this.apply_window_material(window);
                cx.notify();
            }))
            .child(theme_selection_ring(selected))
            .child(theme_preview_canvas(preview))
            .child(theme_preview_footer(choice.name, selected, tag))
    }

    fn settings_theme_buttons(
        &self,
        open_dir: PathBuf,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(tool_ui::theme::density_px(8.))
            .child(ghost_button(
                "theme-default",
                None,
                "恢复默认主题",
                cx.listener(|this, _, window, cx| {
                    tool_ui::theme::reset_theme();
                    this.settings.theme_path = None;
                    this.apply_window_material(window);
                    this.persist();
                    this.status_message = "已恢复默认主题".to_owned();
                    cx.notify();
                }),
            ))
            .child(ghost_button(
                "theme-refresh",
                None,
                "刷新列表",
                cx.listener(|this, _, _, cx| {
                    let count =
                        1 + tool_ui::theme::discover_themes(&config::user_themes_dir()).len();
                    this.status_message = format!("已刷新主题列表，共 {count} 个主题");
                    cx.notify();
                }),
            ))
            .child(ghost_button(
                "theme-open-dir",
                None,
                "打开主题目录",
                cx.listener(move |this, _, _, cx| {
                    let _ = std::fs::create_dir_all(&open_dir);
                    if let Err(error) = open::that(&open_dir) {
                        this.status_message = format!("打开主题目录失败：{error}");
                    }
                    cx.notify();
                }),
            ))
    }

    fn settings_ui_font_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.settings.ui_font_size;
        let weak = cx.weak_entity();
        let on_slide: SliderCallback = Rc::new(move |value, _, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.set_ui_font_size((value * 2.0).round() / 2.0);
                cx.notify();
            });
        });
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(setting_row_label(
                "界面字号",
                "调整菜单、按钮与表单标签基准字号",
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(slider(
                        "ui-font-slider",
                        self.window_state.ui_font_slider.clone(),
                        current,
                        (config::MIN_UI_FONT_SIZE, config::MAX_UI_FONT_SIZE, 0.5),
                        px(130.),
                        on_slide,
                    ))
                    .child(stepper(
                        "ui-font",
                        "界面字号",
                        format!("{current:.1}px"),
                        current > config::MIN_UI_FONT_SIZE + 0.05,
                        current < config::MAX_UI_FONT_SIZE - 0.05,
                        cx.listener(|this, _, _, cx| {
                            this.set_ui_font_size(this.settings.ui_font_size - 0.5);
                            cx.notify();
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.set_ui_font_size(this.settings.ui_font_size + 0.5);
                            cx.notify();
                        }),
                    )),
            )
    }

    fn settings_density_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.settings.ui_density;
        let options = [UiDensity::Comfortable, UiDensity::Compact]
            .into_iter()
            .map(|density| {
                segmented_option(
                    ("ui-density", density.is_compact() as usize),
                    density.label(),
                    current == density,
                    cx.listener(move |this, _, _, cx| {
                        this.set_ui_density(density);
                        cx.notify();
                    }),
                )
            });
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(setting_row_label(
                "排版密度",
                "切换组件内边距与表单排布紧凑程度",
            ))
            .child(segmented_group("ui-density-group", options))
    }

    fn settings_mono_font_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.settings.monospace_font_size;
        let weak = cx.weak_entity();
        let on_slide: SliderCallback = Rc::new(move |value, _, cx| {
            let _ = weak.update(cx, |this, cx| {
                this.set_font_size(value.round());
                let _ = this.sync_ssh_panel_font(cx);
                cx.notify();
            });
        });
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(setting_row_label(
                "等宽字体大小",
                "控制终端、HEX 视图、日志与 SSH 等宽字号",
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(slider(
                        "mono-font-slider",
                        self.window_state.mono_font_slider.clone(),
                        current,
                        (config::MIN_FONT_SIZE, config::MAX_FONT_SIZE, 1.0),
                        px(130.),
                        on_slide,
                    ))
                    .child(stepper(
                        "font",
                        "等宽字体",
                        format!("{current:.0}px"),
                        current > config::MIN_FONT_SIZE + 0.05,
                        current < config::MAX_FONT_SIZE - 0.05,
                        cx.listener(|this, _, _, cx| {
                            this.set_font_size(this.settings.monospace_font_size - 1.0);
                            let _ = this.sync_ssh_panel_font(cx);
                            cx.notify();
                        }),
                        cx.listener(|this, _, _, cx| {
                            this.set_font_size(this.settings.monospace_font_size + 1.0);
                            let _ = this.sync_ssh_panel_font(cx);
                            cx.notify();
                        }),
                    )),
            )
    }

    fn settings_window_material_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.settings.window_material;
        let options = [WindowMaterial::Solid, WindowMaterial::Mica]
            .into_iter()
            .map(|material| {
                segmented_option(
                    (
                        "window-material",
                        (material == WindowMaterial::Mica) as usize,
                    ),
                    material.label(),
                    current == material,
                    cx.listener(move |this, _, window, cx| {
                        this.set_window_material(material, window);
                        cx.notify();
                    }),
                )
            });
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(setting_row_label(
                "窗口背景材质",
                "Windows 深色主题可选云母透光，浅色或不支持平台自动回退实体表面",
            ))
            .child(segmented_group("window-material-group", options))
    }

    pub(crate) fn set_window_material(&mut self, material: WindowMaterial, window: &Window) {
        self.settings.window_material = material;
        self.apply_window_material(window);
        self.status_message = format!("窗口材质：{}", material.label());
        self.persist();
    }

    fn settings_reduce_motion_row(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = self.settings.reduce_motion;
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(setting_row_label(
                "减弱动态效果",
                "关闭脉冲与过渡动画，降低跳转高亮重绘频率",
            ))
            .child(toggle_switch(
                "settings-reduce-motion",
                if enabled { "已开启" } else { "关闭" },
                enabled,
                cx.listener(|this, _, _, cx| {
                    this.set_reduce_motion(!this.settings.reduce_motion, cx);
                    cx.notify();
                }),
            ))
    }

    pub(crate) fn set_reduce_motion(&mut self, enabled: bool, cx: &mut Context<Self>) {
        self.settings.reduce_motion = enabled;
        cx.set_reduce_motion(enabled);
        self.status_message = if enabled {
            "已开启减弱动态效果".to_owned()
        } else {
            "已恢复完整界面动效".to_owned()
        };
        self.persist();
    }

    pub(crate) fn apply_theme_and_persist(&mut self, choice: &str) {
        match apply_theme_choice(choice) {
            Ok(()) => {
                self.settings.theme_path = Some(choice.to_owned());
                self.terminal_invalidate_text_metrics();
                self.status_message = format!("已应用主题：{choice}");
                self.persist();
            }
            Err(error) => {
                self.status_message = format!("加载主题失败：{error}");
            }
        }
    }

    pub(crate) fn set_font_size(&mut self, size: f32) {
        self.settings.monospace_font_size =
            size.clamp(config::MIN_FONT_SIZE, config::MAX_FONT_SIZE);
        self.terminal_invalidate_text_metrics();
        self.terminal.scroll.remeasure();
        self.logs.scroll.remeasure();
        self.terminal.row_bounds.borrow_mut().clear();
        self.logs.row_bounds.borrow_mut().clear();
        self.persist();
    }

    pub(crate) fn set_ui_font_size(&mut self, size: f32) {
        let clamped =
            (size.clamp(config::MIN_UI_FONT_SIZE, config::MAX_UI_FONT_SIZE) * 2.0).round() / 2.0;
        self.settings.ui_font_size = clamped;
        tool_ui::theme::set_ui_metrics(clamped, self.settings.ui_density.is_compact());
        self.persist();
    }

    pub(crate) fn set_ui_density(&mut self, density: UiDensity) {
        self.settings.ui_density = density;
        tool_ui::theme::set_ui_metrics(self.settings.ui_font_size, density.is_compact());
        self.persist();
    }
}

fn theme_preview_footer(name: String, selected: bool, tag: &'static str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.))
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .truncate()
                .font(tool_ui::theme::ui_font(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::MEDIUM
                }))
                .text_size(tool_ui::theme::ui_text_px(11.5))
                .text_color(tool_ui::theme::c(if selected {
                    ACCENT
                } else {
                    TEXT_PRIMARY
                }))
                .child(name),
        )
        .child(
            div()
                .text_size(px(10.))
                .text_color(tool_ui::theme::c(if selected {
                    ACCENT
                } else {
                    TEXT_FAINT
                }))
                .child(tag),
        )
}

fn theme_preview_header(preview: ThemePreview) -> impl IntoElement {
    div()
        .h(px(12.))
        .w_full()
        .px(px(5.))
        .bg(preview.bg_panel)
        .border_b_1()
        .border_color(preview.border)
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(2.5))
                .child(div().w(px(4.)).h(px(4.)).rounded_full().bg(preview.red))
                .child(div().w(px(4.)).h(px(4.)).rounded_full().bg(preview.amber))
                .child(div().w(px(4.)).h(px(4.)).rounded_full().bg(preview.green)),
        )
        .child(
            div()
                .w(px(14.))
                .h(px(3.5))
                .rounded(px(2.))
                .bg(preview.accent),
        )
}

fn theme_preview_canvas(preview: ThemePreview) -> impl IntoElement {
    div()
        .h(px(46.))
        .w_full()
        .rounded(px(6.))
        .overflow_hidden()
        .border_1()
        .border_color(preview.border)
        .bg(preview.bg_app)
        .flex()
        .flex_col()
        .child(theme_preview_header(preview))
        .child(
            div()
                .flex_1()
                .flex()
                .gap(px(4.))
                .p(px(4.))
                .child(
                    div()
                        .w(px(28.))
                        .h_full()
                        .rounded(px(3.))
                        .bg(preview.bg_elevated)
                        .border_1()
                        .border_color(preview.border),
                )
                .child(
                    div()
                        .flex_1()
                        .h_full()
                        .rounded(px(3.))
                        .bg(preview.bg_panel)
                        .p(px(4.))
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .w(px(30.))
                                .h(px(3.5))
                                .rounded(px(2.))
                                .bg(preview.accent),
                        )
                        .child(
                            div()
                                .w(px(52.))
                                .h(px(2.5))
                                .rounded(px(1.5))
                                .bg(preview.text_primary),
                        )
                        .child(
                            div()
                                .w(px(36.))
                                .h(px(2.5))
                                .rounded(px(1.5))
                                .bg(preview.border),
                        ),
                ),
        )
}

fn theme_selection_ring(selected: bool) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .rounded(px(9.))
        .border_2()
        .with_spring(
            "theme-ring",
            SpringAnimation::new(SpringConfig::new(420.0, 32.0, 1.0))
                .to(if selected { 1.0 } else { 0.0 })
                .with_epsilon(0.01),
            |el, p| {
                let p = p.clamp(0.0, 1.0);
                el.bg(tool_ui::theme::accent_with_alpha(0.12 * p))
                    .border_color(tool_ui::theme::accent_with_alpha(p))
            },
        )
}

fn setting_row_label(title: &'static str, hint: &'static str) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(tool_ui::theme::ui_text_px(12.))
                .font(tool_ui::theme::ui_font(FontWeight::MEDIUM))
                .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                .child(title),
        )
        .child(
            div()
                .text_size(tool_ui::theme::ui_text_px(11.))
                .text_color(tool_ui::theme::c(TEXT_MUTED))
                .child(hint),
        )
}
