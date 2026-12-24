use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, Div, Entity, FontWeight, IntoElement, ParentElement, Pixels, Role, Styled,
    Window, anchored, deferred, div, point, prelude::*, px,
};
use tool_application::{AppCommand, TaskKind};
use tool_platform::PortId;
use tool_ui::TextInput;
use tool_ui::components::mini_button;
use tool_ui::icons;
use tool_ui::icons::icon;
use tool_ui::theme::BORDER_SUBTLE;

use crate::app::helpers::{parity_label_text, rise_in_element};
use crate::devices::port_meta::PortMetaEditor;
use crate::serial::state::ReconnectState;
use crate::{RECONNECT_MAX_ATTEMPTS, WorkbenchApp};

pub(crate) struct SerialUi {
    pub(crate) baud_rate: String,
    pub(crate) data_bits: String,
    pub(crate) stop_bits: String,
    pub(crate) parity: String,
    pub(crate) auto_reconnect: bool,
    pub(crate) dtr: bool,
    pub(crate) rts: bool,
    pub(crate) custom_baud: Entity<TextInput>,
    pub(crate) port_meta_editor: Option<PortMetaEditor>,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum SerialParam {
    Baud,
    DataBits,
    StopBits,
    Parity,
}

impl SerialParam {
    fn key(self) -> &'static str {
        match self {
            Self::Baud => "baud",
            Self::DataBits => "data",
            Self::StopBits => "stop",
            Self::Parity => "parity",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Baud => "波特率",
            Self::DataBits => "数据位",
            Self::StopBits => "停止位",
            Self::Parity => "校验",
        }
    }

    fn width(self) -> f32 {
        match self {
            Self::Baud => 82.0,
            Self::DataBits => 44.0,
            Self::StopBits => 44.0,
            Self::Parity => 50.0,
        }
    }
}

const MAX_CUSTOM_BAUD: u32 = 50_000_000;

fn parse_custom_baud(text: &str) -> Option<u32> {
    text.trim()
        .parse::<u32>()
        .ok()
        .filter(|value| (1..=MAX_CUSTOM_BAUD).contains(value))
}

const TOP_BAUD_RATES: [&str; 11] = [
    "9600", "19200", "38400", "57600", "115200", "230400", "460800", "921600", "1000000",
    "2000000", "3000000",
];

pub(crate) fn reconnect_delay(attempts: u32) -> Duration {
    let seconds = (0.5 * 2_f64.powi(attempts.min(4) as i32)).min(8.0);
    Duration::from_secs_f64(seconds)
}

impl WorkbenchApp {
    pub(crate) fn serial_settings_locked(&self) -> bool {
        self.connected_port().is_some()
            || self.view.connecting
            || self
                .workbench
                .has_active_task_kind(TaskKind::ConnectSerial.as_str())
            || self
                .workbench
                .has_active_task_kind(TaskKind::ConnectNetwork.as_str())
    }

    pub(crate) fn top_serial_controls(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let locked = self.serial_settings_locked();
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(self.top_serial_control(SerialParam::Baud, locked, cx))
            .child(self.top_serial_control(SerialParam::DataBits, locked, cx))
            .child(self.top_serial_control(SerialParam::StopBits, locked, cx))
            .child(self.top_serial_control(SerialParam::Parity, locked, cx))
    }

    fn top_serial_control(
        &self,
        param: SerialParam,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let store = self.top_param_bounds.clone();
        let current = self.top_param_current(param);
        let aria_label = if locked {
            format!("{}：{}，串口打开时不可修改", param.label(), current)
        } else {
            format!("{}：{}，点击选择", param.label(), current)
        };
        div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_MUTED))
                    .child(param.label()),
            )
            .child(
                div()
                    .on_children_prepainted(move |bounds, _, _| {
                        if let Some(bounds) = bounds.first() {
                            store.borrow_mut().insert(param, *bounds);
                        }
                    })
                    .child(
                        div()
                            .id(format!("top-serial-{}", param.key()))
                            .role(Role::Button)
                            .aria_label(aria_label)
                            .flex()
                            .items_center()
                            .justify_between()
                            .w(px(param.width()))
                            .h(px(24.))
                            .px(px(7.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
                            .border_1()
                            .border_color(tool_ui::theme::c(if locked {
                                tool_ui::theme::BORDER_SUBTLE
                            } else {
                                tool_ui::theme::BORDER
                            }))
                            .when(locked, |el| el.opacity(0.55))
                            .when(!locked, |el| {
                                el.hover(|style| {
                                    style.border_color(tool_ui::theme::c(
                                        tool_ui::theme::BORDER_STRONG,
                                    ))
                                })
                            })
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.toggle_top_param(param, window, cx);
                            }))
                            .child(
                                div()
                                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                                    .text_size(px(11.))
                                    .text_color(tool_ui::theme::c(tool_ui::theme::TEXT_PRIMARY))
                                    .child(current),
                            )
                            .child(icon(
                                icons::CHEVRON_DOWN,
                                9.0,
                                tool_ui::theme::c(tool_ui::theme::TEXT_MUTED),
                            )),
                    ),
            )
    }

    fn top_param_current(&self, param: SerialParam) -> String {
        match param {
            SerialParam::Baud => self.serial.baud_rate.clone(),
            SerialParam::DataBits => self.serial.data_bits.clone(),
            SerialParam::StopBits => self.serial.stop_bits.clone(),
            SerialParam::Parity => match self.serial.parity.as_str() {
                "odd" => "奇".to_owned(),
                "even" => "偶".to_owned(),
                _ => "无".to_owned(),
            },
        }
    }

    fn top_param_options(&self, param: SerialParam) -> Vec<(String, String)> {
        match param {
            SerialParam::Baud => {
                let current = self.serial.baud_rate.clone();
                let mut values: Vec<(String, String)> = TOP_BAUD_RATES
                    .iter()
                    .map(|value| ((*value).to_owned(), (*value).to_owned()))
                    .collect();
                if !values.iter().any(|(value, _)| value == &current) {
                    values.insert(0, (current.clone(), current));
                }
                values
            }
            SerialParam::DataBits => ["5", "6", "7", "8"]
                .iter()
                .map(|value| ((*value).to_owned(), (*value).to_owned()))
                .collect(),
            SerialParam::StopBits => ["1", "2"]
                .iter()
                .map(|value| ((*value).to_owned(), (*value).to_owned()))
                .collect(),
            SerialParam::Parity => vec![
                ("none".to_owned(), "无".to_owned()),
                ("odd".to_owned(), "奇".to_owned()),
                ("even".to_owned(), "偶".to_owned()),
            ],
        }
    }

    fn top_param_value(&self, param: SerialParam) -> String {
        match param {
            SerialParam::Baud => self.serial.baud_rate.clone(),
            SerialParam::DataBits => self.serial.data_bits.clone(),
            SerialParam::StopBits => self.serial.stop_bits.clone(),
            SerialParam::Parity => self.serial.parity.clone(),
        }
    }

    pub(crate) fn top_serial_param_popover(
        &self,
        param: SerialParam,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let bounds = self.top_param_bounds.borrow().get(&param).copied();
        let (position, width) = match bounds {
            Some(bounds) => (
                point(
                    bounds.origin.x,
                    bounds.origin.y + bounds.size.height + px(4.),
                ),
                bounds.size.width.as_f32().max(param.width()),
            ),
            None => (point(px(300.), px(52.)), param.width()),
        };
        let menu_width = if param == SerialParam::Baud {
            width.max(180.0)
        } else {
            width.max(64.0)
        };
        deferred(
            anchored()
                .position(position)
                .snap_to_window_with_margin(px(8.))
                .child(rise_in_element(
                    "top-serial-menu-in",
                    self.top_serial_param_menu(param, px(menu_width), cx),
                    200,
                    -8.0,
                )),
        )
    }

    fn top_serial_param_menu(
        &self,
        param: SerialParam,
        width: Pixels,
        cx: &mut Context<Self>,
    ) -> Div {
        let current = self.top_param_value(param);
        let options = self.top_param_options(param);
        let rows: Vec<AnyElement> = options
            .into_iter()
            .enumerate()
            .map(|(index, (value, label))| {
                let active = value == current;
                let action_value = value.clone();
                let aria_label = if active {
                    format!("{label}，当前")
                } else {
                    label.clone()
                };
                div()
                    .id(format!("top-serial-opt-{}-{index}", param.key()))
                    .role(Role::Button)
                    .aria_label(aria_label)
                    .flex()
                    .items_center()
                    .h(px(26.))
                    .px(px(8.))
                    .rounded(px(5.))
                    .cursor_pointer()
                    .when(active, |el| el.bg(tool_ui::theme::accent_with_alpha(0.15)))
                    .hover(|style| style.bg(tool_ui::theme::a(0xFFFFFF0A)))
                    .text_size(px(11.))
                    .text_color(tool_ui::theme::c(if active {
                        tool_ui::theme::TEXT_PRIMARY
                    } else {
                        tool_ui::theme::TEXT_MUTED
                    }))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.apply_top_serial_param(param, action_value.clone(), window, cx);
                    }))
                    .child(label)
                    .into_any_element()
            })
            .collect();
        div()
            .occlude()
            .flex()
            .flex_col()
            .w(width)
            .p(px(4.))
            .rounded(px(8.))
            .bg(tool_ui::theme::c(tool_ui::theme::BG_ELEVATED))
            .border_1()
            .border_color(tool_ui::theme::c(tool_ui::theme::BORDER))
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.dismiss_top_param_menu(cx);
            }))
            .child(
                div()
                    .id(format!("top-serial-menu-{}", param.key()))
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .max_h(px(260.))
                    .overflow_y_scroll()
                    .children(rows),
            )
            .when(param == SerialParam::Baud, |el| {
                el.child(self.custom_baud_row(cx))
            })
    }

    fn custom_baud_row(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .mt(px(4.))
            .pt(px(4.))
            .border_t_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(self.input_box(self.serial.custom_baud.clone(), px(128.), cx))
            .child(
                mini_button(
                    "top-baud-custom-apply",
                    "应用",
                    false,
                    cx.listener(|this, _, window, cx| {
                        this.apply_custom_baud(window, cx);
                    }),
                )
                .aria_label("应用自定义波特率"),
            )
    }

    pub(crate) fn close_top_param_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(param) = self.top_param_menu.take() {
            self.top_param_closed_at = Some((param, Instant::now()));
            self.restore_return_focus(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn dismiss_top_param_menu(&mut self, cx: &mut Context<Self>) {
        if let Some(param) = self.top_param_menu.take() {
            self.top_param_closed_at = Some((param, Instant::now()));
            if let Some(focus) = self.return_focus.take() {
                self.focus_before_pointer_down = Some(focus);
            }
            cx.notify();
        }
    }

    fn toggle_top_param(
        &mut self,
        param: SerialParam,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.serial_settings_locked() {
            self.top_param_menu = None;
            self.remember_return_focus(window, cx);
            self.restore_return_focus(window, cx);
            self.status_message = "串口打开时不可修改参数，请先关闭端口".to_owned();
            cx.notify();
            return;
        }
        let dismissed = self.top_param_closed_at.take().is_some_and(|(closed, at)| {
            closed == param && at.elapsed() < Duration::from_millis(250)
        });
        if dismissed {
            self.top_param_menu = None;
            self.restore_focus_before_pointer_down(window, cx);
        } else if self.top_param_menu == Some(param) {
            self.top_param_menu = None;
            self.restore_return_focus(window, cx);
        } else {
            self.remember_return_focus(window, cx);
            if param == SerialParam::Baud {
                let current = self.serial.baud_rate.clone();
                self.serial
                    .custom_baud
                    .update(cx, |input, cx| input.set_text_silent(current, cx));
            }
            self.top_param_menu = Some(param);
            self.focus_root(window, cx);
        }
        cx.notify();
    }

    pub(crate) fn apply_custom_baud(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.serial_settings_locked() {
            self.status_message = "串口打开时不可修改参数，请先关闭端口".to_owned();
            cx.notify();
            return;
        }
        let raw = self.serial.custom_baud.read(cx).value().to_owned();
        let Some(value) = parse_custom_baud(&raw) else {
            self.status_message = format!("波特率必须是 1–{MAX_CUSTOM_BAUD} 的整数");
            cx.notify();
            return;
        };
        self.apply_top_serial_param(SerialParam::Baud, value.to_string(), window, cx);
    }

    fn apply_top_serial_param(
        &mut self,
        param: SerialParam,
        value: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.serial_settings_locked() {
            self.top_param_menu = None;
            self.remember_return_focus(window, cx);
            self.restore_return_focus(window, cx);
            self.status_message = "串口打开时不可修改参数，请先关闭端口".to_owned();
            cx.notify();
            return;
        }
        match param {
            SerialParam::Baud => {
                self.serial.baud_rate = value.clone();
                self.settings.baud_rate = value.clone();
                self.status_message = format!("波特率：{value}");
            }
            SerialParam::DataBits => {
                self.serial.data_bits = value.clone();
                self.settings.data_bits = value.clone();
                self.status_message = format!("数据位：{value}");
            }
            SerialParam::StopBits => {
                self.serial.stop_bits = value.clone();
                self.settings.stop_bits = value.clone();
                self.status_message = format!("停止位：{value}");
            }
            SerialParam::Parity => {
                self.status_message = format!("校验：{}", parity_label_text(&value));
                self.serial.parity = value.clone();
                self.settings.parity = value;
            }
        }
        self.apply_serial_settings();
        self.persist();
        self.top_param_menu = None;
        self.top_param_closed_at = None;
        self.restore_return_focus(window, cx);
        cx.notify();
    }
    pub(crate) fn tick_reconnect(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(state) = self.reconnect.as_ref() else {
            return false;
        };
        if self.connected_port().is_some() {
            self.reconnect = None;
            return true;
        }
        let now = Instant::now();
        let port = state.port.clone();
        let attempts = state.attempts;
        if now < state.next {
            let remaining_tenths =
                (state.next.saturating_duration_since(now).as_secs_f32() * 10.0).ceil() as u32;
            let mut changed = false;
            if let Some(current) = self.reconnect.as_mut()
                && current.display_tenths != remaining_tenths
            {
                current.display_tenths = remaining_tenths;
                changed = true;
            }
            return changed;
        }
        let connect_active = self
            .workbench
            .has_active_task_kind(TaskKind::ConnectSerial.as_str())
            || self
                .workbench
                .has_active_task_kind(TaskKind::ConnectNetwork.as_str());
        if connect_active {
            return false;
        }
        if attempts >= RECONNECT_MAX_ATTEMPTS {
            self.reconnect = None;
            self.status_message =
                format!("自动重连 {port} 失败（已尝试 {RECONNECT_MAX_ATTEMPTS} 次）");
            return true;
        }
        let next_attempt = attempts + 1;
        self.reconnect = None;
        self.connect_port(port.clone(), cx);
        self.status_message =
            format!("正在重连 {port}（第 {next_attempt}/{RECONNECT_MAX_ATTEMPTS} 次）…");
        let delay = if next_attempt >= RECONNECT_MAX_ATTEMPTS {
            Duration::ZERO
        } else {
            reconnect_delay(next_attempt)
        };
        let next = Instant::now() + delay;
        self.reconnect = Some(ReconnectState {
            port,
            next,
            attempts: next_attempt,
            display_tenths: (delay.as_secs_f32() * 10.0).ceil() as u32,
        });
        true
    }

    pub(crate) fn cancel_auto_reconnect(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.reconnect.take() else {
            return;
        };
        let _ = self.workbench.dispatch(AppCommand::CancelReconnect {
            port: PortId::new(state.port.clone()),
        });
        self.status_message = format!("已取消自动重连 {}", state.port);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_baud_accepts_positive_integers_within_limit() {
        assert_eq!(parse_custom_baud(" 500000 "), Some(500_000));
        assert_eq!(parse_custom_baud("1"), Some(1));
        assert_eq!(parse_custom_baud("0"), None);
        assert_eq!(parse_custom_baud("-115200"), None);
        assert_eq!(parse_custom_baud("50000001"), None);
        assert_eq!(parse_custom_baud("abc"), None);
    }

    #[test]
    fn reconnect_backoff_matches_original_ladder() {
        let ladder: Vec<u64> = (1..=RECONNECT_MAX_ATTEMPTS)
            .map(|attempt| reconnect_delay(attempt).as_secs())
            .collect();
        assert_eq!(ladder, vec![1, 2, 4, 8, 8, 8, 8, 8, 8, 8]);
        assert_eq!(reconnect_delay(0).as_secs_f64(), 0.5);
    }
}
