use std::collections::VecDeque;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, MouseButton, ParentElement, Styled, Window, div,
    prelude::*, px, relative,
};
use tool_ui::components::icon_button;
use tool_ui::icons;
use tool_ui::icons::icon;
use tool_ui::theme::{AMBER, BG_ELEVATED, BORDER_STRONG, RED, TEXT_PRIMARY, TEXT_SECONDARY};

use crate::app::helpers::{fade_in_element, tooltip_view};
use crate::runtime::wake::min_deadline;
use crate::{TITLEBAR_HEIGHT, TOP_BAR_HEIGHT, WorkbenchApp};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum StatusLevel {
    Info,
    Warn,
    Error,
}

impl StatusLevel {
    pub(crate) fn ttl(self) -> Duration {
        match self {
            Self::Info => Duration::from_millis(1_500),
            Self::Warn => Duration::from_millis(2_000),
            Self::Error => Duration::from_millis(4_000),
        }
    }

    pub(crate) fn toast_lifetime(self) -> Duration {
        self.ttl() / 2
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Info => "提示",
            Self::Warn => "警告",
            Self::Error => "错误",
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Notification {
    pub(crate) id: u64,
    pub(crate) level: StatusLevel,
    pub(crate) text: String,
    deadline: Instant,
}

#[derive(Default)]
pub(crate) struct NotificationQueue {
    entries: VecDeque<(String, Notification)>,
    next_id: u64,
}

impl NotificationQueue {
    pub(crate) fn push(&mut self, source: &str, level: StatusLevel, text: impl Into<String>) {
        let now = Instant::now();
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let notification = Notification {
            id: self.next_id,
            level,
            text: text.into(),
            deadline: now + level.ttl(),
        };
        for (existing_source, existing) in self.entries.iter_mut().rev() {
            if existing_source == source {
                *existing = notification;
                return;
            }
        }
        self.entries.push_back((source.to_owned(), notification));
    }

    pub(crate) fn current(&self) -> Vec<Notification> {
        let now = Instant::now();
        self.entries
            .iter()
            .filter(|(_, notification)| now <= notification.deadline)
            .map(|(_, notification)| notification.clone())
            .collect()
    }

    pub(crate) fn visible_count(&self) -> usize {
        let now = Instant::now();
        self.entries
            .iter()
            .filter(|(_, notification)| now <= notification.deadline)
            .count()
    }

    fn prune(&mut self) -> bool {
        let before = self.entries.len();
        let now = Instant::now();
        self.entries
            .retain(|(_, notification)| now <= notification.deadline);
        before != self.entries.len()
    }
}

#[derive(Clone)]
pub(crate) struct Toast {
    pub(crate) id: u64,
    pub(crate) level: StatusLevel,
    pub(crate) text: String,
    pub(crate) lifetime: Duration,
    pub(crate) deadline: Instant,
}

#[derive(Default)]
pub(crate) struct ToastOverlay {
    toasts: VecDeque<Toast>,
}

impl ToastOverlay {
    const MAX_TOASTS: usize = 5;

    pub(crate) fn push_error(&mut self, id: u64, level: StatusLevel, text: String) {
        if level != StatusLevel::Error {
            return;
        }
        let now = Instant::now();
        let lifetime = level.toast_lifetime();
        let deadline = now + lifetime;
        if let Some(existing) = self
            .toasts
            .iter_mut()
            .rev()
            .find(|toast| toast.text == text)
        {
            existing.deadline = deadline;
            return;
        }
        self.toasts.push_back(Toast {
            id,
            level,
            text,
            lifetime,
            deadline,
        });
        while self.toasts.len() > Self::MAX_TOASTS {
            self.toasts.pop_front();
        }
    }

    pub(crate) fn toasts(&self) -> Vec<Toast> {
        let now = Instant::now();
        self.toasts
            .iter()
            .filter(|toast| now < toast.deadline)
            .cloned()
            .collect()
    }

    pub(crate) fn dismiss(&mut self, id: u64) {
        self.toasts.retain(|toast| toast.id != id);
    }

    fn tick(&mut self) -> bool {
        if self.toasts.is_empty() {
            return false;
        }
        let now = Instant::now();
        self.toasts.retain(|toast| now < toast.deadline);
        // 卡片可见期间每次轮询都重绘，读条按真实时间推进。
        true
    }

    pub(crate) fn fraction(&self, toast: &Toast) -> f32 {
        let total = toast.lifetime.as_secs_f32().max(0.001);
        (toast
            .deadline
            .saturating_duration_since(Instant::now())
            .as_secs_f32()
            / total)
            .clamp(0.0, 1.0)
    }
}

pub(crate) struct NotificationUi {
    pub(crate) last_status_notified: String,
    pub(crate) center: NotificationCenter,
    pub(crate) overflow_open: bool,
    pub(crate) overflow_closed_at: Option<Instant>,
    pub(crate) terminal_drop: DropEpisode,
    pub(crate) log_drop: DropEpisode,
}

impl NotificationUi {
    pub(crate) fn new(status: &str) -> Self {
        let mut center = NotificationCenter::default();
        center.push("general", classify_status(status), status.to_owned());
        Self {
            last_status_notified: status.to_owned(),
            center,
            overflow_open: false,
            overflow_closed_at: None,
            terminal_drop: DropEpisode::default(),
            log_drop: DropEpisode::default(),
        }
    }
}

#[derive(Default)]
pub(crate) struct NotificationCenter {
    queue: NotificationQueue,
    toasts: ToastOverlay,
}

impl NotificationCenter {
    pub(crate) fn push(&mut self, source: &str, level: StatusLevel, text: impl Into<String>) {
        let text = text.into();
        self.queue.push(source, level, text.clone());
        let id = self
            .queue
            .entries
            .iter()
            .rev()
            .find(|(entry_source, _)| entry_source == source)
            .map(|(_, notification)| notification.id)
            .unwrap_or(0);
        self.toasts.push_error(id, level, text);
    }

    pub(crate) fn current(&self) -> Vec<Notification> {
        self.queue.current()
    }

    pub(crate) fn visible_count(&self) -> usize {
        self.queue.visible_count()
    }

    pub(crate) fn toasts(&self) -> Vec<Toast> {
        self.toasts.toasts()
    }

    pub(crate) fn dismiss_toast(&mut self, id: u64) {
        self.toasts.dismiss(id);
    }

    pub(crate) fn tick(&mut self) -> bool {
        let pruned = self.queue.prune();
        let toasts = self.toasts.tick();
        pruned || toasts
    }

    pub(crate) fn has_active_toasts(&self) -> bool {
        !self.toasts.toasts.is_empty()
    }

    pub(crate) fn next_expiry(&self) -> Option<Instant> {
        let queue_min = self
            .queue
            .entries
            .iter()
            .map(|(_, notification)| notification.deadline)
            .min();
        let toast_min = self.toasts.toasts.iter().map(|toast| toast.deadline).min();
        min_deadline(queue_min, toast_min)
    }
}

/// 突发丢包只报告一次，直到订阅连续安静一段时间才允许下一次提醒。
pub(crate) struct DropEpisode {
    reported: bool,
    last_drop: Instant,
    last_observe: Option<Instant>,
}

impl Default for DropEpisode {
    fn default() -> Self {
        Self {
            reported: false,
            last_drop: Instant::now(),
            last_observe: None,
        }
    }
}

impl DropEpisode {
    const QUIET: Duration = Duration::from_millis(2_000);

    pub(crate) fn observe(&mut self, dropped: u64) -> u64 {
        self.observe_at(Instant::now(), dropped)
    }

    fn observe_at(&mut self, now: Instant, dropped: u64) -> u64 {
        if self
            .last_observe
            .is_some_and(|last| now.duration_since(last) >= Self::QUIET)
        {
            self.reported = false;
        }
        self.last_observe = Some(now);
        if dropped > 0 {
            self.last_drop = now;
            if self.reported {
                return 0;
            }
            self.reported = true;
            return dropped;
        }
        if self.reported && now.duration_since(self.last_drop) >= Self::QUIET {
            self.reported = false;
        }
        0
    }
}

pub(crate) fn classify_status(text: &str) -> StatusLevel {
    if ["失败", "错误", "异常", "丢失", "无法", "不可用"]
        .iter()
        .any(|needle| text.contains(needle))
    {
        StatusLevel::Error
    } else if ["警告", "确认", "请先", "请选择", "不可", "已断开"]
        .iter()
        .any(|needle| text.contains(needle))
    {
        StatusLevel::Warn
    } else {
        StatusLevel::Info
    }
}

impl WorkbenchApp {
    pub(crate) fn notify(&mut self, source: &str, level: StatusLevel, text: impl Into<String>) {
        let text = text.into();
        self.status_message = text.clone();
        self.notification_ui.last_status_notified = text.clone();
        self.notification_ui.center.push(source, level, text);
    }

    pub(crate) fn sync_status_notification(&mut self) {
        if self.status_message != self.notification_ui.last_status_notified {
            let level = classify_status(&self.status_message);
            let text = self.status_message.clone();
            self.notification_ui.last_status_notified = text.clone();
            self.notification_ui.center.push("general", level, text);
        }
    }

    /// 清点本帧的订阅丢包与行数截断，并推送对应通知。
    pub(crate) fn push_data_loss_notifications(&mut self) {
        let terminal_dropped = self.rx.take_dropped_count() + self.tx.take_dropped_count();
        let terminal_dropped = self.notification_ui.terminal_drop.observe(terminal_dropped);
        if terminal_dropped > 0 {
            self.notification_ui.center.push(
                "terminal-data-loss",
                StatusLevel::Error,
                format!("接收区缓冲已满，丢弃 {terminal_dropped} 条新事件"),
            );
        }
        let log_dropped = self.system_logs.take_dropped_count();
        let log_dropped = self.notification_ui.log_drop.observe(log_dropped);
        if log_dropped > 0 {
            self.notification_ui.center.push(
                "log-data-loss",
                StatusLevel::Warn,
                format!("日志缓冲已满，丢弃 {log_dropped} 条新事件"),
            );
        }
        if self.terminal.take_truncated() {
            self.notification_ui.center.push(
                "terminal",
                StatusLevel::Warn,
                format!("终端已截断，仅保留最近 {} 条", self.terminal.max_rows),
            );
        }
        if self.logs.take_truncated() {
            self.notification_ui.center.push(
                "log",
                StatusLevel::Warn,
                format!("日志已截断，仅保留最近 {} 条", self.logs.max_rows),
            );
        }
    }

    pub(crate) fn close_notification_overflow(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.notification_ui.overflow_open {
            return;
        }
        self.notification_ui.overflow_open = false;
        self.notification_ui.overflow_closed_at = Some(Instant::now());
        self.restore_return_focus(window, cx);
        cx.notify();
    }

    pub(crate) fn dismiss_notification_overflow(&mut self, cx: &mut Context<Self>) {
        if !self.notification_ui.overflow_open {
            return;
        }
        self.notification_ui.overflow_open = false;
        self.notification_ui.overflow_closed_at = Some(Instant::now());
        if let Some(focus) = self.return_focus.take() {
            self.focus_before_pointer_down = Some(focus);
        }
        cx.notify();
    }

    pub(crate) fn notification_list_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let notifications = self.notification_ui.center.current();
        fade_in_element(
            "notification-list-in",
            div()
                .absolute()
                .bottom(px(44.))
                .right(px(14.))
                .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                    this.dismiss_notification_overflow(cx);
                }))
                .child(
                    div()
                        .id("notification-overflow-panel")
                        .occlude()
                        .w(px(340.))
                        .max_h(px(280.))
                        .overflow_y_scroll()
                        .rounded(px(10.))
                        .border_1()
                        .border_color(tool_ui::theme::c(BORDER_STRONG))
                        .bg(tool_ui::theme::c(BG_ELEVATED))
                        .shadow(vec![
                            gpui::BoxShadow::new(
                                px(0.),
                                px(10.),
                                tool_ui::theme::a(0x0000006B).into(),
                            )
                            .blur_radius(px(28.)),
                        ])
                        .p(px(10.))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_, _, _, cx| cx.stop_propagation()),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                                        .text_size(px(11.5))
                                        .child("通知列表"),
                                )
                                .child(
                                    icon_button(
                                        "notification-close",
                                        icons::CLOSE,
                                        true,
                                        cx.listener(|this, _, window, cx| {
                                            this.close_notification_overflow(window, cx);
                                        }),
                                    )
                                    .aria_label("关闭通知列表")
                                    .tooltip(tooltip_view("关闭通知列表".to_owned())),
                                ),
                        )
                        .children(notifications.into_iter().map(|notification| {
                            let color = notification_color(notification.level);
                            div()
                                .rounded(px(6.))
                                .bg(tool_ui::theme::a(0xFFFFFF06))
                                .px(px(8.))
                                .py(px(6.))
                                .text_size(px(11.))
                                .text_color(tool_ui::theme::c(color))
                                .child(notification.text)
                        })),
                ),
            120,
        )
        .into_any_element()
    }

    pub(crate) fn toast_overlay(&self, cx: &mut Context<Self>) -> AnyElement {
        let toasts = self.notification_ui.center.toasts();
        div()
            .absolute()
            .top(px(TITLEBAR_HEIGHT + TOP_BAR_HEIGHT + 8.))
            .right(px(14.))
            .w(px(320.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(toasts.into_iter().map(|toast| self.toast_card(toast, cx)))
            .into_any_element()
    }

    fn toast_card(&self, toast: Toast, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let color = notification_color(toast.level);
        let fraction = self.notification_ui.center.toasts.fraction(&toast);
        let id = toast.id;
        let card = div()
            .id(("toast", id))
            .occlude()
            .rounded(px(9.))
            .border_1()
            .border_color(tool_ui::theme::c(color))
            .bg(tool_ui::theme::c(BG_ELEVATED))
            .shadow(vec![
                gpui::BoxShadow::new(px(0.), px(8.), tool_ui::theme::a(0x0000006B).into())
                    .blur_radius(px(24.)),
            ])
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .px(px(11.))
                    .pt(px(9.))
                    .child(icon(icons::BELL, 14.0, tool_ui::theme::c(color)))
                    .child(
                        div()
                            .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                            .text_size(px(11.5))
                            .text_color(tool_ui::theme::c(color))
                            .child(toast.level.label()),
                    )
                    .child(div().flex_1())
                    .child(
                        icon_button(
                            ("toast-close", id),
                            icons::CLOSE,
                            true,
                            cx.listener(move |this, _, _, cx| {
                                this.notification_ui.center.dismiss_toast(id);
                                cx.notify();
                            }),
                        )
                        .aria_label("关闭错误提示")
                        .tooltip(tooltip_view("关闭错误提示".to_owned())),
                    ),
            )
            .child(
                div()
                    .px(px(11.))
                    .pb(px(9.))
                    .text_size(px(11.5))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    .child(toast.text),
            )
            .child(
                div()
                    .w_full()
                    .h(px(2.))
                    .bg(tool_ui::theme::a(0xFFFFFF10))
                    .child(
                        div()
                            .h_full()
                            .w(relative(fraction))
                            .bg(tool_ui::theme::c(color)),
                    ),
            );
        fade_in_element(("toast-in", id), card, 160)
    }
}

pub(crate) fn notification_color(level: StatusLevel) -> u32 {
    match level {
        StatusLevel::Info => TEXT_SECONDARY,
        StatusLevel::Warn => AMBER,
        StatusLevel::Error => RED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replacing_a_source_keeps_queue_position_and_creates_new_version() {
        let mut queue = NotificationQueue::default();
        queue.push("serial", StatusLevel::Info, "first");
        let first_id = queue.current()[0].id;
        queue.push("serial", StatusLevel::Warn, "second");
        let notifications = queue.current();
        assert_eq!(notifications.len(), 1);
        assert!(notifications[0].id > first_id);
        assert_eq!(notifications[0].text, "second");
    }

    #[test]
    fn only_errors_create_toasts_and_repeats_refresh_the_existing_card() {
        let mut center = NotificationCenter::default();
        center.push("info", StatusLevel::Info, "提示");
        center.push("warn", StatusLevel::Warn, "警告");
        assert!(center.toasts().is_empty());
        center.push("serial", StatusLevel::Error, "访问被拒绝");
        center.push("serial-2", StatusLevel::Error, "访问被拒绝");
        let toasts = center.toasts();
        assert_eq!(toasts.len(), 1);
        assert_eq!(toasts[0].text, "访问被拒绝");
        assert_eq!(
            toasts[0].lifetime,
            Duration::from_millis(2_000),
            "错误卡片停留时间应为状态栏 TTL 的一半"
        );
    }

    #[test]
    fn skipped_info_notifications_do_not_block_a_later_error() {
        let mut center = NotificationCenter::default();
        center.push("plugin", StatusLevel::Info, "已连接");
        assert!(center.toasts().is_empty());
        center.push("plugin-error", StatusLevel::Error, "访问被拒绝");
        assert_eq!(center.toasts().len(), 1);
    }

    #[test]
    fn drop_episode_reports_once_until_quiet() {
        let mut episode = DropEpisode::default();
        let base = Instant::now();
        assert_eq!(episode.observe_at(base, 3), 3);
        assert_eq!(episode.observe_at(base + Duration::from_millis(10), 4), 0);
        let quiet_at = base + Duration::from_millis(10) + DropEpisode::QUIET;
        assert_eq!(episode.observe_at(quiet_at, 0), 0);
        assert_eq!(episode.observe_at(quiet_at, 5), 5);
    }
}
