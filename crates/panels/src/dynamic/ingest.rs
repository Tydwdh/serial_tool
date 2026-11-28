//! 动态面板事件摄入的入口：每帧按顺序调度各类事件。
//!
//! 事件解析、owner 鉴权与面板构建见 `events.rs`；本文件只保留帧编排，
//! 让 `ingest` 的阅读顺序与订阅顺序一致。

mod events;

use crate::PanelManager;

impl super::DynamicPanels {
    /// 每帧调度一轮动态面板事件：创建/移除、字段状态更新、表格行操作。
    pub fn ingest(&mut self, panel_manager: &mut PanelManager) {
        self.ingest_creates(panel_manager);
        self.ingest_removes(panel_manager);
        self.ingest_field_events();
        // file browse 事件由 composition root 处理；Web 用浏览器文件选择器，
        // Native 使用 Workbench 的桌面文件服务。
        self.ingest_file_selected();
        self.ingest_table_events();
    }
}
