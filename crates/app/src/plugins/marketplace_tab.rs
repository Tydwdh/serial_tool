//! 插件市场卡片与安装操作渲染。

use gpui::{
    AnyElement, Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px,
    relative,
};
use tool_application::marketplace::MarketplacePluginView;
use tool_ui::components::{badge, mini_button};
use tool_ui::theme::{
    AMBER, BORDER_SUBTLE, GREEN, TEXT_FAINT, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};

use crate::WorkbenchApp;

impl WorkbenchApp {
    pub(crate) fn market_card(
        &self,
        plugin: &MarketplacePluginView,
        installed_version: Option<&str>,
        installing: bool,
        progress: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(12.))
            .rounded(px(10.))
            .bg(tool_ui::theme::a(0xFFFFFF04))
            .border_1()
            .border_color(tool_ui::theme::c(BORDER_SUBTLE))
            .child(self.market_card_header(plugin, installed_version, installing, progress, cx))
            .when_some(plugin.description.clone(), |el, text| {
                el.child(
                    div()
                        .text_size(px(11.))
                        .text_color(tool_ui::theme::c(TEXT_SECONDARY))
                        .child(text),
                )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .text_size(px(10.))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .when_some(plugin.author.clone(), |el, author| {
                        el.child(format!("作者：{author}"))
                    })
                    .when_some(plugin.category.clone(), |el, category| {
                        el.child(format!("分类：{category}"))
                    }),
            )
            .into_any_element()
    }

    fn market_card_header(
        &self,
        plugin: &MarketplacePluginView,
        installed_version: Option<&str>,
        installing: bool,
        progress: f32,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let update_available = installed_version.is_some_and(|installed| {
            tool_marketplace::is_newer_version(&plugin.version, installed)
        });
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(
                div()
                    .font(tool_ui::theme::ui_font(FontWeight::SEMIBOLD))
                    .text_size(px(12.5))
                    .text_color(tool_ui::theme::c(TEXT_PRIMARY))
                    .child(plugin.name.clone()),
            )
            .child(
                div()
                    .font(tool_ui::theme::mono_font(FontWeight::NORMAL))
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_MUTED))
                    .child(format!("v{} · {}", plugin.version, plugin.id)),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(TEXT_FAINT))
                    .child(format!("{} KB", plugin.size / 1024)),
            )
            .child(div().flex_1())
            .when_some(installed_version, |el, version| {
                el.child(badge(
                    "已安装",
                    if update_available { AMBER } else { GREEN },
                    if update_available {
                        0xF6C4531A
                    } else {
                        0x3DDC971A
                    },
                ))
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(tool_ui::theme::c(TEXT_FAINT))
                        .child(format!("v{version}")),
                )
            })
            .when(update_available, |el| {
                el.child(badge("可更新", AMBER, 0xF6C4531A))
            })
            .when(installing, |el| {
                el.child(Self::market_progress_view(progress))
            })
            .when(!installing, |el| {
                el.child(self.market_install_action(
                    plugin,
                    installed_version,
                    update_available,
                    cx,
                ))
            })
    }

    fn market_progress_view(progress: f32) -> impl IntoElement {
        let progress = if progress.is_finite() {
            progress.clamp(0.0, 1.0)
        } else {
            0.0
        };
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .w(px(72.))
                    .h(px(5.))
                    .rounded_full()
                    .bg(tool_ui::theme::c(tool_ui::theme::BG_INPUT))
                    .child(
                        div()
                            .w(relative(progress))
                            .h_full()
                            .rounded_full()
                            .bg(tool_ui::theme::c(AMBER)),
                    ),
            )
            .child(
                div()
                    .text_size(px(10.5))
                    .text_color(tool_ui::theme::c(AMBER))
                    .child(format!("{:.0}%", progress * 100.0)),
            )
    }

    fn market_install_action(
        &self,
        plugin: &MarketplacePluginView,
        installed_version: Option<&str>,
        update_available: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let plugin_id = plugin.id.clone();
        let plugin_name = plugin.name.clone();
        let (label, emphasized) = match installed_version {
            None => ("安装", false),
            Some(_) if update_available => ("更新", true),
            Some(_) => ("重装", false),
        };
        mini_button(
            format!("market-install:{}", plugin.id),
            label,
            emphasized,
            cx.listener(move |this, _, _, cx| {
                this.start_marketplace_install(&plugin_id);
                cx.notify();
            }),
        )
        .aria_label(format!("{label}插件 {plugin_name}"))
        .into_any_element()
    }
}
