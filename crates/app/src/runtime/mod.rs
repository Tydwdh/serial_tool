//! 主循环 tick 逻辑：把原 `tick.rs` 按职责拆成多个子模块。
//!
//! `tick_pre_ui` / `tick_post_ui` 是两个编排入口（在 [crate::app] 的 `eframe::App::update`
//! 中调用），按顺序调度各子模块的 `tick_*` 方法。各子模块仍以 `impl WorkbenchApp`
//! 的 inherent impl 形式分散实现，Rust 允许 inherent impl 跨文件。

mod autosave;
pub(crate) mod marketplace;
pub(crate) mod periodic_send;
mod plugin;
mod port_refresh;
mod timing;
// 自动更新链路只在非 Linux 构建里存在：发布清单的下载物是 Windows 便携 zip，
// Linux 走 `.deb` 包管理器更新。整条链路按 cfg 编译掉，避免 Linux clippy 的
// dead_code 诊断吞掉真正的回归（见 `docs/known-gaps.md`）。
#[cfg(not(target_os = "linux"))]
mod update;

use crate::app::WorkbenchApp;
use eframe::egui;

impl WorkbenchApp {
    pub(crate) fn tick_pre_ui(&mut self, ctx: &egui::Context) {
        // 先收取统一后台任务事件：串口、插件扫描和导出都在这里
        // 将结果安全地应用回 Workbench/UI 线程。
        self.workbench.tick(ctx.input(|input| input.time));
        self.sync_ports_from_workbench(false);

        // 帧级缓存重置：每帧 UI 构建前清空 plugin_summaries_cache，使其在首次
        // ui_contribution_slot 调用时重新计算，同帧后续调用复用。
        self.plugin_summaries_cache = std::cell::OnceCell::new();

        // 通知队列在 status_bar 渲染时自动清理过期消息。
        let plugin_started = self.perf.begin_frame();
        self.tick_plugin_lifecycle();
        self.perf.record_plugin_callback(plugin_started);
        self.sync_marketplace_installed_ids();
        self.tick_port_refresh(ctx);
        self.tick_pending_port_open_notice(ctx);
        self.tick_reconnects();
        self.tick_periodic_send(ctx);
        self.tick_auto_save(ctx);
        #[cfg(not(target_os = "linux"))]
        self.tick_update();
        self.tick_marketplace();
        self.tick_native_export(ctx);
    }

    pub(crate) fn tick_post_ui(&mut self, _ctx: &egui::Context) {
        let log_started = self.perf.begin_frame();
        let log_ingested = self.bottom_log_panel.ingest_pending();
        self.perf.record_log_ingest(log_started, log_ingested);
        self.process_ui_set_status();
    }

    /// 处理 Lua 插件通过 ctx.ui.set_status() 推送的状态栏通知。
    fn process_ui_set_status(&mut self) {
        for event in self.ui_events.drain_status(32) {
            if let tool_core::Payload::Json(payload) = event.payload
                && let Some(message) = payload.get("message").and_then(|value| value.as_str())
            {
                self.notifications.push(
                    "plugin",
                    crate::state::StatusLevel::Warn,
                    message.to_owned(),
                );
            }
        }
    }
}
