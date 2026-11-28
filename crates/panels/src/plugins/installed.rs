//! “已安装” tab：管理卡片、诊断、状态指标与插件卡片列表。
//!
//! 输入：插件摘要与诊断 DTO、平台选项；输出：最多一个 [`PluginPanelEvent`]。
//! 不变量：一帧内最多上报一个按钮事件；按钮顺序固定为 启用/禁用 → 重启 →
//! 卸载（两步确认），后面的按钮在前一个命中时不再创建。

use egui::{ScrollArea, TextEdit};
use egui_material_icons::icons::{
    ICON_APPS, ICON_CANCEL, ICON_CONTENT_COPY, ICON_DELETE, ICON_DIAGNOSIS, ICON_FOLDER_OPEN,
    ICON_MANAGE_ACCOUNTS, ICON_OPEN_IN_NEW, ICON_REFRESH, ICON_RESTART_ALT, ICON_TOGGLE_OFF,
    ICON_TOGGLE_ON,
};
use tool_application::plugin::{
    PluginDiagnosticSeverityView, PluginDiagnosticView, PluginStateView, PluginSummaryView,
};

use super::{
    PluginPanelEvent, PluginPanelOptions, PluginsPanel, TWO_COLUMN_CARD_GAP, plugin_column_count,
    state_color, state_label,
};
use crate::{
    copy_text_with_feedback,
    design::{self, ButtonKind},
    theme,
};

const PLUGIN_METRIC_WIDTH: f32 = 104.0;

impl PluginsPanel {
    pub(super) fn installed_tab_inner(
        &mut self,
        ui: &mut egui::Ui,
        summaries: &[PluginSummaryView],
        diagnostics: &[PluginDiagnosticView],
        options: &PluginPanelOptions<'_>,
    ) -> Option<PluginPanelEvent> {
        let status = self.installed_management_card(ui, options);

        if summaries.is_empty() && diagnostics.is_empty() {
            ui.add_space(8.0);
            design::empty_state(ui, ICON_APPS, "未找到插件");
            return status;
        }

        if !summaries.is_empty() {
            Self::installed_metrics_card(ui, summaries, diagnostics);
        }

        if !diagnostics.is_empty() {
            Self::installed_diagnostics_card(ui, diagnostics);
        }

        if summaries.is_empty() {
            ui.add_space(8.0);
            ui.label("没有可加载插件");
            return status;
        }

        ui.add_space(8.0);

        let scroll_result = ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| self.installed_cards(ui, summaries));

        status.or(scroll_result.inner)
    }

    /// 根目录、刷新、打开目录与导入等平台控制。
    fn installed_management_card(
        &mut self,
        ui: &mut egui::Ui,
        options: &PluginPanelOptions<'_>,
    ) -> Option<PluginPanelEvent> {
        design::card()
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                design::section_header(ui, ICON_MANAGE_ACCOUNTS, "插件管理");
                ui.separator();
                ui.horizontal_wrapped(|ui| -> Option<PluginPanelEvent> {
                    if options.show_root {
                        ui.label("根目录");
                        ui.add(TextEdit::singleline(&mut self.root).desired_width(240.0));
                    }
                    if design::button(ui, ICON_REFRESH, "刷新", ButtonKind::Primary).clicked() {
                        return Some(PluginPanelEvent::RefreshPlugins {
                            root: self.root.clone(),
                        });
                    }
                    if options.show_root
                        && design::button(ui, ICON_FOLDER_OPEN, "打开目录", ButtonKind::Secondary)
                            .clicked()
                    {
                        let _ = open::that(&self.root);
                    }
                    if options.show_import && ui.button("导入 Lua 插件").clicked() {
                        return Some(PluginPanelEvent::ImportPlugin);
                    }
                    None
                })
                .inner
            })
            .inner
    }

    /// 已发现/运行/未运行/异常/诊断数量徽标。
    fn installed_metrics_card(
        ui: &mut egui::Ui,
        summaries: &[PluginSummaryView],
        diagnostics: &[PluginDiagnosticView],
    ) {
        let running = summaries
            .iter()
            .filter(|summary| matches!(summary.state, PluginStateView::Running))
            .count();
        let failed = summaries
            .iter()
            .filter(|summary| matches!(summary.state, PluginStateView::Failed))
            .count();
        let inactive = summaries.len().saturating_sub(running + failed);
        ui.add_space(8.0);
        design::card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                design::status_pill_sized(
                    ui,
                    theme::cyan(),
                    format!("已发现 {}", summaries.len()),
                    PLUGIN_METRIC_WIDTH,
                );
                design::status_pill_sized(
                    ui,
                    theme::green(),
                    format!("运行 {running}"),
                    PLUGIN_METRIC_WIDTH,
                );
                design::status_pill_sized(
                    ui,
                    theme::text_secondary(),
                    format!("未运行 {inactive}"),
                    PLUGIN_METRIC_WIDTH,
                );
                if failed > 0 {
                    design::status_pill_sized(
                        ui,
                        theme::red(),
                        format!("异常 {failed}"),
                        PLUGIN_METRIC_WIDTH,
                    );
                }
                if !diagnostics.is_empty() {
                    design::status_pill_sized(
                        ui,
                        theme::yellow(),
                        format!("诊断 {}", diagnostics.len()),
                        PLUGIN_METRIC_WIDTH,
                    );
                }
            });
        });
    }

    fn installed_diagnostics_card(ui: &mut egui::Ui, diagnostics: &[PluginDiagnosticView]) {
        ui.add_space(8.0);
        design::card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            design::section_header(ui, ICON_DIAGNOSIS, "诊断");
            ui.separator();
            for diagnostic in diagnostics {
                diagnostic_row(ui, diagnostic);
            }
        });
    }

    /// 单列或双列插件卡片列表；返回本帧第一个按钮事件。
    fn installed_cards(
        &mut self,
        ui: &mut egui::Ui,
        summaries: &[PluginSummaryView],
    ) -> Option<PluginPanelEvent> {
        let mut row_status: Option<PluginPanelEvent> = None;
        if plugin_column_count(ui.available_width()) == 2 {
            let card_width = ((ui.available_width() - TWO_COLUMN_CARD_GAP) / 2.0).max(320.0);
            let mut summaries = summaries.iter();
            while let Some(left) = summaries.next() {
                let right = summaries.next();
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = TWO_COLUMN_CARD_GAP;
                    ui.vertical(|ui| {
                        ui.set_width(card_width);
                        let event = self.plugin_row(ui, left);
                        if row_status.is_none() {
                            row_status = event;
                        }
                    });
                    if let Some(right) = right {
                        ui.vertical(|ui| {
                            ui.set_width(card_width);
                            let event = self.plugin_row(ui, right);
                            if row_status.is_none() {
                                row_status = event;
                            }
                        });
                    } else {
                        // 奇数个插件时用等宽占位，保证左右两列宽度一致。
                        ui.allocate_space(egui::vec2(card_width, 0.0));
                    }
                });
                ui.add_space(TWO_COLUMN_CARD_GAP);
            }
        } else {
            for summary in summaries {
                let event = self.plugin_row(ui, summary);
                if row_status.is_none() {
                    row_status = event;
                }
                ui.add_space(8.0);
            }
        }
        row_status
    }

    fn plugin_row(
        &mut self,
        ui: &mut egui::Ui,
        summary: &PluginSummaryView,
    ) -> Option<PluginPanelEvent> {
        design::card()
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());

                // 标题行
                Self::plugin_title_row(ui, summary);

                ui.separator();

                // 详情行
                Self::plugin_detail_rows(ui, summary);
                Self::plugin_path_row(ui, summary);
                Self::plugin_panels_row(ui, summary);

                // ── 命令状态（仅 Running 时展示对账结果） ──

                if let Some(error) = &summary.last_error {
                    ui.colored_label(theme::red(), error);
                }

                // 按钮行
                // 三个按钮必须在同一个 horizontal_wrapped 里，任一按钮被点中就提前返回事件，
                // 后面的按钮本帧不再创建。
                ui.horizontal_wrapped(|ui| -> Option<PluginPanelEvent> {
                    if let Some(event) = Self::plugin_toggle_button(ui, summary) {
                        return Some(event);
                    }
                    if let Some(event) = self.plugin_restart_button(ui, summary) {
                        return Some(event);
                    }
                    self.plugin_uninstall_button(ui, summary)
                })
                .inner
            })
            .inner
    }

    /// 名称、ID、版本与状态徽标。
    fn plugin_title_row(ui: &mut egui::Ui, summary: &PluginSummaryView) {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(&summary.name)
                    .strong()
                    .color(theme::text_primary()),
            );
            ui.label(
                egui::RichText::new(&summary.id)
                    .monospace()
                    .color(theme::text_secondary()),
            );
            ui.label(format!("v{}", summary.version));
            design::status_pill(ui, state_color(summary.state), state_label(summary.state));
        });
    }

    /// 运行时 / API 版本，以及权限徽标列表。
    fn plugin_detail_rows(ui: &mut egui::Ui, summary: &PluginSummaryView) {
        ui.horizontal_wrapped(|ui| {
            ui.label("运行时");
            ui.label(
                egui::RichText::new(&summary.runtime)
                    .monospace()
                    .color(theme::text_primary()),
            );
            ui.label("API");
            ui.label(
                egui::RichText::new(&summary.api_version)
                    .monospace()
                    .color(theme::text_primary()),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.label("权限");
            if summary.permissions.is_empty() {
                design::badge(ui, "无额外权限", theme::green());
            } else {
                for permission in &summary.permissions {
                    design::badge(ui, permission, theme::orange());
                }
            }
        });
    }

    fn plugin_path_row(ui: &mut egui::Ui, summary: &PluginSummaryView) {
        // 路径控件必须使用标签后的剩余宽度；horizontal_wrapped 配合整行宽度
        // 会把“路径”标签和路径控件挤成两行。
        ui.horizontal(|ui| {
            ui.label("路径");
            let full_path = summary.path.clone();
            let available_width = ui.available_width().max(1.0);
            let display_path =
                crate::compact_middle(&full_path, plugin_path_char_limit(available_width));
            ui.add_sized(
                egui::vec2(available_width, ui.spacing().interact_size.y),
                egui::Label::new(
                    egui::RichText::new(display_path)
                        .monospace()
                        .color(theme::text_primary()),
                )
                .truncate(),
            )
            .on_hover_text(full_path);
        });
    }

    /// 插件贡献的面板；未声明面板时不占一行。
    fn plugin_panels_row(ui: &mut egui::Ui, summary: &PluginSummaryView) {
        if !summary.contributes.panels.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label("面板");
                for panel in &summary.contributes.panels {
                    ui.label(
                        egui::RichText::new(format!("{} ({})", panel.title, panel.kind))
                            .monospace()
                            .color(theme::text_primary()),
                    );
                }
            });
        }
    }

    /// 插件启用/禁用按钮。
    fn plugin_toggle_button(
        ui: &mut egui::Ui,
        summary: &PluginSummaryView,
    ) -> Option<PluginPanelEvent> {
        if plugin_is_active(summary) {
            if design::button(ui, ICON_TOGGLE_OFF, "禁用", ButtonKind::Secondary).clicked() {
                return Some(PluginPanelEvent::Disable(summary.id.clone()));
            }
        } else if design::button(ui, ICON_TOGGLE_ON, "启用", ButtonKind::Primary).clicked() {
            return Some(PluginPanelEvent::Enable(summary.id.clone()));
        }
        None
    }

    /// 重启语义：Running/Enabled 先 disable 再 enable（走 pending_restart 队列等线程退出）；
    /// Disabled/Finished/Failed 已无运行时，直接 enable 即可重新拉起。
    /// 因此「重启」对所有非 Discovered 状态都可点。
    fn plugin_restart_button(
        &mut self,
        ui: &mut egui::Ui,
        summary: &PluginSummaryView,
    ) -> Option<PluginPanelEvent> {
        let can_restart = !matches!(summary.state, PluginStateView::Discovered);
        if ui
            .add_enabled_ui(can_restart, |ui| {
                design::button(ui, ICON_RESTART_ALT, "重启", ButtonKind::Ghost)
            })
            .inner
            .on_hover_text("禁用后重新启用")
            .clicked()
        {
            if plugin_is_active(summary) {
                self.pending_restart.push(summary.id.clone());
                return Some(PluginPanelEvent::Disable(summary.id.clone()));
            }
            return Some(PluginPanelEvent::Enable(summary.id.clone()));
        }
        None
    }

    /// 卸载按钮（两步确认，避免误删）：
    /// 第一次点「卸载」→ 进入确认态，按钮文案变为「确认卸载?」并伴随「取消」。
    /// 第二次点「确认卸载?」→ 发出 UninstallPlugin 事件。
    fn plugin_uninstall_button(
        &mut self,
        ui: &mut egui::Ui,
        summary: &PluginSummaryView,
    ) -> Option<PluginPanelEvent> {
        let confirming = self.pending_uninstall.as_deref() == Some(&summary.id);
        if confirming {
            if design::button(ui, ICON_DELETE, "确认卸载?", ButtonKind::Danger).clicked() {
                self.pending_uninstall = None;
                return Some(PluginPanelEvent::UninstallPlugin(summary.id.clone()));
            }
            if design::button(ui, ICON_CANCEL, "取消", ButtonKind::Ghost).clicked() {
                self.pending_uninstall = None;
            }
        } else if design::button(ui, ICON_DELETE, "卸载", ButtonKind::Danger).clicked() {
            self.pending_uninstall = Some(summary.id.clone());
        }
        None
    }
}

/// 插件当前是否处于「已启用」状态（决定按钮显示启用还是禁用、重启走哪条路径）。
///
/// 注意：Finished/Failed 视为未启用 —— disable() 对这两个状态是 no-op
/// （运行时早已移除），因此把它们归入「启用」分支，保留直接重新启用的入口。
fn plugin_is_active(summary: &PluginSummaryView) -> bool {
    matches!(
        summary.state,
        PluginStateView::Running | PluginStateView::Enabled
    )
}

fn plugin_path_char_limit(available_width: f32) -> usize {
    (available_width / 8.5).floor().max(12.0) as usize
}

fn diagnostic_row(ui: &mut egui::Ui, diagnostic: &PluginDiagnosticView) {
    let color = match diagnostic.severity {
        PluginDiagnosticSeverityView::Warning => theme::yellow(),
        PluginDiagnosticSeverityView::Error => theme::red(),
    };

    ui.horizontal_wrapped(|ui| {
        let severity = match diagnostic.severity {
            PluginDiagnosticSeverityView::Warning => "警告",
            PluginDiagnosticSeverityView::Error => "错误",
        };
        design::badge(ui, severity, color);
        ui.label(
            egui::RichText::new(&diagnostic.code)
                .monospace()
                .color(theme::text_primary()),
        );
        if let Some(plugin_id) = &diagnostic.plugin_id {
            ui.label(
                egui::RichText::new(plugin_id)
                    .monospace()
                    .color(theme::text_primary()),
            );
        }
        ui.label(&diagnostic.message);
    });
    ui.horizontal_wrapped(|ui| {
        ui.label("路径");
        ui.label(
            egui::RichText::new(&diagnostic.path)
                .monospace()
                .color(theme::text_primary()),
        );
        if design::button(ui, ICON_CONTENT_COPY, "复制", ButtonKind::Ghost).clicked() {
            copy_text_with_feedback(ui, diagnostic.path.clone(), "已复制插件诊断路径");
        }
        if design::button(ui, ICON_OPEN_IN_NEW, "打开位置", ButtonKind::Ghost).clicked() {
            let path = std::path::Path::new(&diagnostic.path);
            let target = if path.is_file() {
                path.parent().unwrap_or(path)
            } else {
                path
            };
            let _ = open::that(target);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_path_limit_scales_with_card_width() {
        assert_eq!(plugin_path_char_limit(80.0), 12);
        assert!(plugin_path_char_limit(700.0) > plugin_path_char_limit(350.0));
    }
}
