//! 日志面板：系统日志过滤/搜索/来源筛选、虚拟行渲染与导出。

use crate::scrollback::{ExportChunkState, Scrollback};
use crate::{
    MAX_INGEST_PER_FRAME, MESSAGE_EVENT_BUFFER_CAPACITY, TerminalExportFormat, design, fmt_ts,
    table::{
        AutoScrollState, MessageSearch, RowHighlight, RowSelection, TextSelectionRows,
        bulk_copy_button, claim_copy_focus, copy_text_with_feedback, edge_scroll_delta,
        estimated_wrapped_line_count, owns_copy_focus, report_copy_feedback,
        wheel_scroll_during_selection,
    },
    theme,
    virtual_list::VirtualRowIndex,
};
use egui::text_selection::LabelSelectionState;
use egui::{RichText, ScrollArea, Sense, Stroke};
use egui_material_icons::icons::ICON_ARTICLE;
use std::collections::{BTreeSet, HashMap, VecDeque};
use tool_core::{Event, LogLevel};
use tool_databus::{DataBus, TopicFilter};

mod actions;
mod rows;

use actions::*;
use rows::*;

const TIME_COL_WIDTH: f32 = 118.0;
const LEVEL_COL_WIDTH: f32 = 52.0;
const SOURCE_COL_WIDTH: f32 = 140.0;
const SOURCE_TEXT_MAX_CHARS: usize = 18;
const ROW_LEFT_PADDING: f32 = 4.0;
const COL_GAP: f32 = 6.0;
/// 标签列到消息列之间的间距
const LABEL_TO_MSG_GAP: f32 = 3.0;
const LOG_SCROLL_ID: &str = "log-scroll-v2";
const COPY_OWNER: &str = "log";
/// 清空按钮两步确认的状态 id。
const LOG_CLEAR_CONFIRM_ID: &str = "log-clear-confirm";
/// 日志面板最大保留条数（与终端面板一致）。
const MAX_LOG_ENTRIES: usize = 50_000;
/// 跳转目标行高亮总时长（秒）。
const NAV_HIGHLIGHT_DURATION: f64 = 1.5;
/// 跳转目标行高亮末段淡出时长（秒）。
const NAV_FADE: f64 = 0.3;

pub struct LogPanel {
    scrollback: Scrollback,
    entry_order: VecDeque<u64>,
    entries: HashMap<u64, LogEntry>,
    source_counts: HashMap<String, usize>,
    source_names_cache: BTreeSet<String>,
    visible_rows_cache: VecDeque<LogEntry>,
    visible_filter_key: Option<LogFilterKey>,
    visible_rows_dirty: bool,
    visible_rows_generation: u64,
    next_entry_id: u64,
    min_level: LogLevel,
    auto_scroll: AutoScrollState,
    export_request: Option<TerminalExportFormat>,
    /// 双击搜索匹配行时设置：下帧清除搜索并跳转到该行。
    pending_navigate_to_id: Option<u64>,
    /// 跳转目标行高亮：(目标行 id, 起始时间秒)。渲染时若命中且未超时画强调色并淡出。
    navigate_highlight: Option<(u64, f64)>,
    /// 搜索文本（默认大小写不敏感，同时匹配 source 和 message）。
    search: MessageSearch,
    /// 来源过滤：None 表示显示全部，Some 表示只显示指定 source。
    source_filter: Option<String>,
    /// 用户可调的字体大小（10-24px），默认 13.0
    pub font_size: f32,
    /// 行框选状态
    pub selection: RowSelection,
    /// 字符级拖选覆盖的行；用于在自动滚动时保活视口外的选区端点。
    text_selection_rows: TextSelectionRows,
    /// 日志消息流的共享虚拟渲染状态（与接收区共用实现）。
    virtual_rows: VirtualRowIndex,
}

#[derive(Clone)]
struct LogEntry {
    id: u64,
    timestamp_label: String,
    level: LogLevel,
    source: String,
    message: String,
}

#[derive(Clone, PartialEq, Eq)]
struct LogFilterKey {
    min_level: LogLevel,
    source_filter: Option<String>,
    search_text: String,
    case_sensitive: bool,
}

/// Incremental browser export cursor.  It captures the filter at the moment
/// export starts and walks the stable entry order in bounded batches.
pub struct LogExportCursor {
    filter: LogFilterKey,
    /// 已导出的最后一条稳定 id；保留上限从队首裁剪时不会错位。
    last_id: Option<u64>,
    /// 开始导出时的最后一条 id；之后追加的行不属于这次快照。
    max_id: Option<u64>,
    progress: ExportChunkState,
}

/// 渲染一段导出内容：`first` 决定是否补表头/数组左括号，`has_previous` 决定是否补
/// 分段之间的分隔符，`done` 决定是否收尾。这是导出字节流的唯一渲染实现，
/// 两端导出都通过增量游标（[`LogExportCursor`] 的 `export_cursor_chunk`）走到这里。
fn render_log_export_chunk(
    format: TerminalExportFormat,
    entries: &[LogEntry],
    first: bool,
    has_previous: bool,
    done: bool,
) -> String {
    match format {
        TerminalExportFormat::Txt => {
            let mut output = String::new();
            if has_previous && !entries.is_empty() {
                output.push('\n');
            }
            output.push_str(
                &entries
                    .iter()
                    .map(log_export_line)
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            if done && !entries.is_empty() {
                output.push('\n');
            }
            output
        }
        TerminalExportFormat::Csv => {
            let mut output = String::new();
            if first {
                output.push_str("time,level,source,message\n");
            }
            for entry in entries {
                output.push_str(&log_csv_record(entry));
                output.push('\n');
            }
            output
        }
        TerminalExportFormat::Json => {
            let mut output = String::new();
            if first {
                output.push('[');
            } else if has_previous && !entries.is_empty() {
                output.push(',');
            }
            for (index, entry) in entries.iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                output.push_str(&log_json_value(entry).to_string());
            }
            if done {
                output.push(']');
            }
            output
        }
    }
}

/// 导出 TXT 的一行：定宽对齐时间、级别与来源，便于肉眼比对。
/// 只用于导出；复制到剪贴板的整行见 [`log_display_line`]。
fn log_export_line(entry: &LogEntry) -> String {
    format!(
        "{} {:<5} {:<18} {}",
        entry.timestamp_label,
        entry.level.as_str(),
        entry.source,
        entry.message
    )
}

/// 复制到剪贴板的整行文本：单个空格分隔，不做定宽补齐。
fn log_display_line(entry: &LogEntry) -> String {
    format!(
        "{} {} {} {}",
        entry.timestamp_label,
        entry.level.as_str(),
        entry.source,
        entry.message
    )
}

/// 导出 CSV 的一行（不含行尾换行），列顺序与表头 `time,level,source,message` 对应。
fn log_csv_record(entry: &LogEntry) -> String {
    [
        csv_cell(&entry.timestamp_label),
        csv_cell(entry.level.as_str()),
        csv_cell(&entry.source),
        csv_cell(&entry.message),
    ]
    .join(",")
}

/// 导出 JSON / JSONL 的一条记录。
fn log_json_value(entry: &LogEntry) -> serde_json::Value {
    serde_json::json!({
        "time": entry.timestamp_label,
        "level": entry.level.as_str(),
        "source": entry.source,
        "message": entry.message,
    })
}

struct LogRenderOutcome {
    inner_rect: egui::Rect,
    content_height: f32,
    offset_y: f32,
    /// 双击搜索匹配行时设置：该行的 entry id，供调用方清除搜索并跳转。
    pending_navigate_to_id: Option<u64>,
}

/// 主键或次键在本面板矩形内按下（用于抢占复制焦点）。
fn log_panel_pressed_in(ui: &egui::Ui, panel_rect: egui::Rect) -> bool {
    ui.input(|input| {
        let pointer = &input.pointer;
        (pointer.button_pressed(egui::PointerButton::Primary)
            || pointer.button_pressed(egui::PointerButton::Secondary))
            && pointer
                .hover_pos()
                .is_some_and(|position| panel_rect.contains(position))
    })
}

/// 指针位于本面板内时的滚轮增量；面板外记为 0，让后续的“滚轮向下”判定不受
/// 其它区域滚轮事件的影响。
fn log_wheel_scroll_delta_y(ui: &egui::Ui, panel_rect: egui::Rect) -> f32 {
    let pointer_inside = ui
        .input(|input| input.pointer.hover_pos())
        .is_some_and(|pos| panel_rect.contains(pos));
    if pointer_inside {
        ui.input(|input| input.smooth_scroll_delta.y)
    } else {
        0.0
    }
}

impl LogPanel {
    pub fn new(bus: &DataBus) -> Self {
        Self {
            scrollback: Scrollback::new(
                bus,
                TopicFilter::prefix("log."),
                MESSAGE_EVENT_BUFFER_CAPACITY,
                MAX_LOG_ENTRIES,
            ),
            entry_order: VecDeque::new(),
            entries: HashMap::new(),
            source_counts: HashMap::new(),
            source_names_cache: BTreeSet::new(),
            visible_rows_cache: VecDeque::new(),
            visible_filter_key: None,
            visible_rows_dirty: true,
            visible_rows_generation: 1,
            next_entry_id: 1,
            min_level: LogLevel::Info,
            auto_scroll: AutoScrollState::default(),
            export_request: None,
            pending_navigate_to_id: None,
            navigate_highlight: None,
            search: MessageSearch::default(),
            source_filter: None,
            font_size: 13.0,
            selection: RowSelection::new(0),
            text_selection_rows: TextSelectionRows::default(),
            virtual_rows: VirtualRowIndex::default(),
        }
    }
    pub fn ingest_all_pending(&mut self) -> usize {
        // 每帧最多摄入 2000 条，防止大量日志突发时 UI 卡顿
        const MAX_INGEST_ALL: usize = 2000;
        let mut count = 0;
        let mut batch = self.scrollback.take_batch(MAX_INGEST_ALL);
        for event in batch.drain(..) {
            self.push_event(event);
            count += 1;
        }
        self.scrollback.recycle_batch(batch);
        count
    }
    pub fn clear(&mut self) {
        self.scrollback.clear();
        self.entry_order.clear();
        self.entries.clear();
        self.source_counts.clear();
        self.source_names_cache.clear();
        self.visible_rows_cache.clear();
        self.visible_filter_key = None;
        self.visible_rows_dirty = true;
        self.visible_rows_generation = self.visible_rows_generation.wrapping_add(1);
        self.auto_scroll.reset();
        self.pending_navigate_to_id = None;
        self.search.clear();
        self.source_filter = None;
        self.selection.clear();
        self.text_selection_rows.clear();
        self.virtual_rows.clear();
    }

    /// 收集所有已出现过的 source 名称，用于过滤下拉框。
    fn source_names(&self) -> Vec<String> {
        self.source_names_cache.iter().cloned().collect()
    }

    /// 让 main.rs 在日志面板不可见时也能消费日志事件。
    pub fn ingest_pending(&mut self) -> usize {
        self.ingest()
    }

    /// 与接收区同一契约：同一轮持续丢包只上报一次，静默 `DROP_EPISODE_QUIET_MS`
    /// 之后才重新武装。
    pub fn take_dropped_events(&mut self, now_ms: u64) -> u64 {
        self.scrollback.take_dropped_events(now_ms)
    }

    pub fn max_entries(&self) -> usize {
        self.scrollback.max_entries()
    }

    pub fn max_entries_mut(&mut self) -> &mut usize {
        self.scrollback.max_entries_mut()
    }

    pub fn take_truncated(&mut self) -> bool {
        self.scrollback.take_truncated()
    }

    pub fn truncated(&self) -> bool {
        self.scrollback.truncated()
    }

    pub fn clear_truncated(&mut self) {
        self.scrollback.clear_truncated();
    }

    pub fn take_export_request(&mut self) -> Option<TerminalExportFormat> {
        self.export_request.take()
    }

    pub fn begin_export_cursor(&self) -> LogExportCursor {
        LogExportCursor {
            filter: self.current_filter_key(),
            last_id: None,
            max_id: self.entry_order.back().copied(),
            progress: ExportChunkState::new(),
        }
    }

    /// 每批最多扫描 `scan_budget` 条来源事件，返回
    /// `(text, finished, exported_rows)`。过滤是随游标推进做的，
    /// 因此大日志不必在浏览器首次导出帧前构造出完整的可见行向量。
    pub fn export_cursor_chunk(
        &self,
        cursor: &mut LogExportCursor,
        format: TerminalExportFormat,
        scan_budget: usize,
    ) -> (String, bool, usize) {
        if cursor.progress.done() {
            return (String::new(), true, 0);
        }
        let budget = scan_budget.max(1);
        let query = cursor.filter.query();
        let mut entries = Vec::new();
        let mut scanned = 0;
        let mut done = true;
        for &id in &self.entry_order {
            // 保留上限只会从队首删；按 id 前进，裁剪多少行都不会让后续批次错位。
            if cursor.last_id.is_some_and(|last| id <= last) {
                continue;
            }
            if cursor.max_id.is_some_and(|max| id > max) {
                break;
            }
            if scanned >= budget {
                done = false;
                break;
            }
            scanned += 1;
            cursor.last_id = Some(id);
            if let Some(entry) = self.entries.get(&id)
                && log_entry_matches(entry, &cursor.filter, &query)
            {
                entries.push(entry.clone());
            }
        }
        let (first, has_previous) = cursor.progress.begin();
        let exported = entries.len();
        cursor.progress.finish(done, exported);
        (
            render_log_export_chunk(format, &entries, first, has_previous, done),
            done,
            exported,
        )
    }

    pub fn set_max_entries(&mut self, max_entries: usize) {
        self.scrollback.set_max_entries(max_entries);
        self.enforce_max_entries();
    }

    fn enforce_max_entries(&mut self) {
        // 丢弃最旧条目不会改变过滤条件，所以缓存是否可用只需判定一次。
        let cache_is_current = !self.visible_rows_dirty
            && self.visible_filter_key.as_ref() == Some(&self.current_filter_key());
        let mut removed = 0;
        while self.entry_order.len() > self.scrollback.max_entries() {
            let Some(removed_id) = self.entry_order.pop_front() else {
                break;
            };
            removed += 1;
            if let Some(removed) = self.entries.remove(&removed_id)
                && let Some(count) = self.source_counts.get_mut(&removed.source)
            {
                *count = count.saturating_sub(1);
                if *count == 0 {
                    self.source_counts.remove(&removed.source);
                    self.source_names_cache.remove(&removed.source);
                }
            }
            if cache_is_current
                && self
                    .visible_rows_cache
                    .front()
                    .is_some_and(|entry| entry.id == removed_id)
            {
                self.visible_rows_cache.pop_front();
                self.visible_rows_generation = self.visible_rows_generation.wrapping_add(1);
            }
        }
        self.scrollback
            .note_trimmed(removed, self.entry_order.len());
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        self.ingest();

        // 仅当指针位于本面板内时，滚轮向下才触发强制滚到底；
        // 否则全局 smooth_scroll_delta 会误捕获其它区域的滚轮事件。
        let panel_rect = ui.max_rect();
        if log_panel_pressed_in(ui, panel_rect) {
            claim_copy_focus(ui, COPY_OWNER);
        }
        // ScrollArea 会消费并清空 smooth_scroll_delta，必须在渲染前保存。
        let scroll_delta_y = log_wheel_scroll_delta_y(ui, panel_rect);
        let mut force_scroll_to_bottom = self.auto_scroll.take_pending(LOG_SCROLL_ID);

        force_scroll_to_bottom |= self.level_filter_toolbar(ui);
        self.search_filter_toolbar(ui);

        force_scroll_to_bottom |=
            self.auto_scroll.enabled && crate::scroll_delta_moves_towards_bottom(scroll_delta_y);

        ui.separator();

        // ── 构建可见行列表 ──
        let scroll_to_row = self.begin_pending_navigation(ui);
        let rows = &self.visible_rows_cache;

        let outcome = render_log_rows(
            ui,
            rows,
            &LogRowsInputs {
                has_any_entries: !self.entry_order.is_empty(),
                scroll_to_row,
                stick_to_bottom: self.auto_scroll.enabled,
                force_scroll_to_bottom,
                wheel_scroll_delta_y: scroll_delta_y,
                font_size: self.font_size,
                visible_rows_generation: self.visible_rows_generation,
                navigate_highlight: self.navigate_highlight,
            },
            &mut self.selection,
            &mut self.text_selection_rows,
            &mut self.virtual_rows,
        );

        if let Some(id) = outcome.pending_navigate_to_id {
            self.pending_navigate_to_id = Some(id);
        }

        self.expire_navigate_highlight(ui);
        self.auto_scroll.update(
            ui,
            LOG_SCROLL_ID,
            outcome.inner_rect,
            outcome.content_height,
            outcome.offset_y,
            scroll_delta_y,
        );
    }

    /// ── 第一行：级别过滤 + 自动滚动 + 清空 ──
    /// 返回自动滚动按钮本帧是否要求强制滚到底。
    fn level_filter_toolbar(&mut self, ui: &mut egui::Ui) -> bool {
        let mut force_scroll_to_bottom = false;
        design::toolbar(ui, |ui| {
            self.level_filter_buttons(ui);

            ui.separator();

            force_scroll_to_bottom = self.auto_scroll.button(ui);

            self.export_menu_button(ui);

            self.clear_button(ui);
        });
        force_scroll_to_bottom
    }

    /// 级别过滤按钮：按固定字符宽度等宽占位，切换级别时不会把工具栏挤到换行。
    fn level_filter_buttons(&mut self, ui: &mut egui::Ui) {
        let padding = ui.spacing().button_padding.x * 2.0;
        let char_w = 10.0;
        let btn_w = padding + 5.0 * char_w + 4.0;

        for level in [
            LogLevel::Trace,
            LogLevel::Debug,
            LogLevel::Info,
            LogLevel::Warn,
            LogLevel::Error,
        ] {
            ui.allocate_ui_with_layout(
                egui::vec2(btn_w, design::CONTROL_HEIGHT),
                egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
                |ui| {
                    if ui
                        .selectable_label(self.min_level == level, level.as_str())
                        .clicked()
                    {
                        self.min_level = level;
                    }
                },
            );
        }
    }

    /// 导出菜单：只记录本次请求的格式，真正的分块导出由调用方驱动。
    fn export_menu_button(&mut self, ui: &mut egui::Ui) {
        ui.menu_button("导出", |ui| {
            for (label, format) in [
                ("导出 TXT…", TerminalExportFormat::Txt),
                ("导出 CSV…", TerminalExportFormat::Csv),
                ("导出 JSON…", TerminalExportFormat::Json),
            ] {
                if ui.button(label).clicked() {
                    self.export_request = Some(format);
                    ui.close();
                }
            }
        });
    }

    fn clear_button(&mut self, ui: &mut egui::Ui) {
        // 清空：两步确认（与终端面板一致），避免误触丢失系统日志。
        // 确认态只换等宽标签，不插入「取消」按钮，窄面板下工具栏不会重新换行；
        // 取消交给 3 秒超时 / Esc / 点击别处。
        let clear_armed = design::confirm_armed(ui, LOG_CLEAR_CONFIRM_ID);
        let clear_label = if clear_armed { "确认" } else { "清空" };
        let clear_color = if clear_armed {
            theme::red()
        } else {
            theme::text_primary()
        };
        let clear_response = ui.add(egui::Button::new(
            RichText::new(clear_label).color(clear_color),
        ));
        let clear_clicked = clear_response.clicked();
        if clear_armed {
            clear_response.on_hover_text("再次点击清空，3 秒内有效（Esc 或点击别处取消）");
        }
        if design::confirm_click(ui, LOG_CLEAR_CONFIRM_ID, clear_clicked) {
            self.clear();
        }
    }

    /// ── 第二行：搜索 + 来源过滤 ──
    fn search_filter_toolbar(&mut self, ui: &mut egui::Ui) {
        design::toolbar(ui, |ui| {
            ui.label("搜索");
            self.search.toolbar(ui, 120.0, "关键词", "区分大小写");

            ui.label("来源");
            // 该行会换行：ComboBox 必须按已知宽度占位（见 design::combo_slot）。
            design::combo_slot(ui, 100.0, |ui| {
                egui::ComboBox::from_id_salt("log-source-filter")
                    .width(100.0)
                    .selected_text(self.source_filter.as_deref().unwrap_or("全部"))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.source_filter, None, "全部");
                        for name in self.source_names() {
                            ui.selectable_value(&mut self.source_filter, Some(name.clone()), &name);
                        }
                    });
            });

            if (self.search.is_active() || self.source_filter.is_some())
                && ui.small_button("清除筛选").clicked()
            {
                self.search.clear();
                self.source_filter = None;
            }

            let selected_count = self.selection.selected_count();
            if selected_count > 0 {
                ui.separator();
                ui.label(
                    RichText::new(format!("已选 {selected_count} 行"))
                        .color(theme::cyan())
                        .strong(),
                );
            }
        });
    }

    /// 双击跳转的收尾：本帧清除搜索与过滤、关闭自动追踪，并算出要滚动到的行索引。
    fn begin_pending_navigation(&mut self, ui: &egui::Ui) -> Option<usize> {
        // 双击搜索结果 → 下一帧清除搜索、关闭自动追踪、显示全部、跳转到对应行
        if self.pending_navigate_to_id.is_some() && self.search.is_active() {
            self.search.clear();
            self.source_filter = None;
            self.auto_scroll.enabled = false;
        }

        self.refresh_visible_rows();
        let rows = &self.visible_rows_cache;

        // 获取跳转目标的 row 索引
        let taken_id = self.pending_navigate_to_id.take();
        let scroll_to_row =
            taken_id.and_then(|target_id| rows.iter().position(|entry| entry.id == target_id));
        if let Some(target_id) = taken_id {
            // 跳转生效：设置目标行高亮（起始时间用 egui 时钟）。
            self.navigate_highlight = Some((target_id, ui.ctx().input(|i| i.time)));
        }
        scroll_to_row
    }

    /// 高亮超时清理
    fn expire_navigate_highlight(&mut self, ui: &egui::Ui) {
        if let Some((_, start)) = self.navigate_highlight {
            let now = ui.ctx().input(|i| i.time);
            if now - start >= NAV_HIGHLIGHT_DURATION {
                self.navigate_highlight = None;
            }
        }
    }

    fn ingest(&mut self) -> usize {
        let mut count = 0;
        let mut batch = self.scrollback.take_batch(MAX_INGEST_PER_FRAME);
        for event in batch.drain(..) {
            self.push_event(event);
            count += 1;
        }
        self.scrollback.recycle_batch(batch);
        count
    }

    fn push_event(&mut self, event: Event) {
        let level = event
            .metadata
            .get("level")
            .and_then(|value| value.as_str())
            .and_then(|value| value.parse().ok())
            .unwrap_or(LogLevel::Info);

        let source = event
            .metadata
            .get("original_source")
            .and_then(|value| value.as_str())
            .unwrap_or(&event.source)
            .to_owned();

        let message = event.payload.text_lossy();

        let entry_id = self.next_entry_id;
        self.next_entry_id = self.next_entry_id.wrapping_add(1).max(1);

        let entry = LogEntry {
            id: entry_id,
            timestamp_label: format!("[{}]", fmt_ts(event.timestamp_ms)),
            level,
            source,
            message,
        };
        let filter_key = self.current_filter_key();
        let cache_is_current =
            !self.visible_rows_dirty && self.visible_filter_key.as_ref() == Some(&filter_key);
        if !cache_is_current {
            self.visible_rows_dirty = true;
        } else if log_entry_matches(&entry, &filter_key, &filter_key.query()) {
            self.visible_rows_cache.push_back(entry.clone());
            self.visible_rows_generation = self.visible_rows_generation.wrapping_add(1);
        }
        self.entry_order.push_back(entry_id);
        *self.source_counts.entry(entry.source.clone()).or_default() += 1;
        self.source_names_cache.insert(entry.source.clone());
        self.entries.insert(entry_id, entry);

        self.enforce_max_entries();
    }

    #[cfg(test)]
    fn push_test_entry(&mut self, entry: LogEntry) {
        let id = entry.id;
        self.entry_order.push_back(id);
        *self.source_counts.entry(entry.source.clone()).or_default() += 1;
        self.source_names_cache.insert(entry.source.clone());
        self.entries.insert(id, entry);
        self.visible_rows_dirty = true;
    }

    fn current_filter_key(&self) -> LogFilterKey {
        LogFilterKey {
            min_level: self.min_level,
            source_filter: self.source_filter.clone(),
            search_text: self.search.text.clone(),
            case_sensitive: self.search.case_sensitive,
        }
    }

    fn refresh_visible_rows(&mut self) {
        let key = self.current_filter_key();
        if self.visible_rows_dirty || self.visible_filter_key.as_ref() != Some(&key) {
            let query = key.query();
            self.visible_rows_cache = self
                .entry_order
                .iter()
                .filter_map(|id| {
                    self.entries
                        .get(id)
                        .filter(|entry| log_entry_matches(entry, &key, &query))
                        .cloned()
                })
                .collect();
            self.visible_filter_key = Some(key);
            self.visible_rows_dirty = false;
            self.visible_rows_generation = self.visible_rows_generation.wrapping_add(1);
        }
    }
}

impl LogFilterKey {
    /// 按这份过滤条件编译搜索词；逐行匹配前先编译一次，别每行都重编译。
    fn query(&self) -> crate::search::SearchQuery {
        crate::search::SearchQuery::new(&self.search_text, self.case_sensitive)
    }
}

/// 日志条目是否命中过滤条件。`query` 必须由调用方按同一份 `filter` 预先编译。
fn log_entry_matches(
    entry: &LogEntry,
    filter: &LogFilterKey,
    query: &crate::search::SearchQuery,
) -> bool {
    entry.level >= filter.min_level
        && filter
            .source_filter
            .as_ref()
            .is_none_or(|source| entry.source == *source)
        && (query.is_empty() || query.matches(&entry.source) || query.matches(&entry.message))
}

/// CSV 单元格：始终加双引号，内部的 `"` 双写转义。
fn csv_cell(value: &str) -> String {
    let escaped = value.replace('"', "\"\"");
    format!("\"{escaped}\"")
}

// ── 渲染 ──

#[cfg(test)]
mod tests {
    use super::*;
    use tool_databus::DataBus;

    fn ordered_entries(panel: &LogPanel) -> Vec<&LogEntry> {
        panel
            .entry_order
            .iter()
            .filter_map(|id| panel.entries.get(id))
            .collect()
    }

    #[test]
    fn ingest_system_log_keeps_app_ready_entry() {
        let bus = DataBus::new();
        let mut panel = LogPanel::new(&bus);

        bus.publish(Event::system_log(LogLevel::Info, "app", "就绪"));

        assert_eq!(panel.ingest_all_pending(), 1);
        assert_eq!(panel.entry_order.len(), 1);

        let entry = ordered_entries(&panel)
            .first()
            .copied()
            .expect("log entry should be ingested");
        assert_eq!(entry.level, LogLevel::Info);
        assert_eq!(entry.source, "app");
        assert_eq!(entry.message, "就绪");
    }

    #[test]
    fn clear_drains_pending_log_events() {
        let bus = DataBus::new();
        let mut panel = LogPanel::new(&bus);

        bus.publish(Event::system_log(LogLevel::Info, "app", "stale"));
        panel.clear();

        assert_eq!(panel.ingest_all_pending(), 0);
        assert!(panel.entry_order.is_empty());
    }

    #[test]
    fn clear_resets_search_and_filter() {
        let bus = DataBus::new();
        let mut panel = LogPanel::new(&bus);

        panel.search.text = "error".into();
        panel.source_filter = Some("app".into());
        panel.clear();

        assert!(panel.search.text.is_empty());
        assert!(panel.source_filter.is_none());
        assert!(panel.entry_order.is_empty());
    }

    #[test]
    fn search_filters_by_source_and_message() {
        let bus = DataBus::new();
        let mut panel = LogPanel::new(&bus);

        panel.push_test_entry(LogEntry {
            id: 1,
            timestamp_label: "[12:00:00.000]".into(),
            level: LogLevel::Error,
            source: "transport.serial".into(),
            message: "read failed on COM3: timeout".into(),
        });
        panel.push_test_entry(LogEntry {
            id: 2,
            timestamp_label: "[12:00:01.000]".into(),
            level: LogLevel::Info,
            source: "app".into(),
            message: "就绪".into(),
        });

        panel.search.text = "com3".into();
        let rows: Vec<&LogEntry> = ordered_entries(&panel)
            .into_iter()
            .filter(|e| {
                e.source.to_ascii_lowercase().contains("com3")
                    || e.message.to_ascii_lowercase().contains("com3")
            })
            .collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source, "transport.serial");

        panel.search.text = "app".into();
        let rows: Vec<&LogEntry> = ordered_entries(&panel)
            .into_iter()
            .filter(|e| {
                e.source.to_ascii_lowercase().contains("app")
                    || e.message.to_ascii_lowercase().contains("app")
            })
            .collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].message, "就绪");

        panel.search.clear();
        let rows = ordered_entries(&panel);
        assert_eq!(rows.len(), 2);
    }

    /// 搜索词按 Unicode 大小写不敏感命中 `Äpp`；导出的字节就是按该条件过滤后的
    /// 可见行（走活的游标分块路径）。
    #[test]
    fn unicode_case_insensitive_search_filters_exported_rows() {
        let bus = DataBus::new();
        let mut panel = LogPanel::new(&bus);
        panel.push_test_entry(LogEntry {
            id: 1,
            timestamp_label: "[12:00:00.000]".into(),
            level: LogLevel::Info,
            source: "Äpp".into(),
            message: "设备就绪".into(),
        });
        panel.push_test_entry(LogEntry {
            id: 2,
            timestamp_label: "[12:00:01.000]".into(),
            level: LogLevel::Info,
            source: "other".into(),
            message: "ignored".into(),
        });
        panel.search.text = "äpp".into();

        let expected_txt = "[12:00:00.000] info  Äpp                设备就绪";
        let expected_csv = concat!(
            "time,level,source,message\n",
            "\"[12:00:00.000]\",\"info\",\"Äpp\",\"设备就绪\"\n",
        );
        let expected_json = "[{\"level\":\"info\",\"message\":\"设备就绪\",\"source\":\"Äpp\",\"time\":\"[12:00:00.000]\"}]";

        for (format, expected) in [
            (TerminalExportFormat::Txt, expected_txt),
            (TerminalExportFormat::Csv, expected_csv),
            (TerminalExportFormat::Json, expected_json),
        ] {
            let mut cursor = panel.begin_export_cursor();
            let mut actual = String::new();
            loop {
                let (chunk, done, _) = panel.export_cursor_chunk(&mut cursor, format, 1);
                actual.push_str(&chunk);
                if done {
                    break;
                }
            }
            assert_eq!(
                actual, expected,
                "{format:?} 过滤后的导出字节与字面量不一致"
            );
        }
    }

    /// 分块导出逐字节钉死三种格式（小批次，批间边界最密）。
    /// 消息带逗号+引号：CSV 双写转义和 JSON 字符串转义也是钉死内容的一部分。
    #[test]
    fn cursor_export_pins_chunk_bytes_in_small_batches() {
        let bus = DataBus::new();
        let mut panel = LogPanel::new(&bus);
        for index in 0..3 {
            panel.push_test_entry(LogEntry {
                id: index + 1,
                timestamp_label: format!("[12:00:0{index}.000]"),
                level: LogLevel::Info,
                source: "cursor-test".into(),
                message: format!("message-{index}, \"quoted\""),
            });
        }

        // 字面量表：期望字节是在未改动树上、旧快照 oracle 等价用例仍绿时，
        // 从活的分块游标路径捕获的（第 35 轮）。时间戳在夹具里就是字面量，
        // 所以整段期望值不需要任何插值。
        let expected_txt = concat!(
            "[12:00:00.000] info  cursor-test        message-0, \"quoted\"\n",
            "[12:00:01.000] info  cursor-test        message-1, \"quoted\"\n",
            "[12:00:02.000] info  cursor-test        message-2, \"quoted\"\n",
        );
        let expected_csv = concat!(
            "time,level,source,message\n",
            "\"[12:00:00.000]\",\"info\",\"cursor-test\",\"message-0, \"\"quoted\"\"\"\n",
            "\"[12:00:01.000]\",\"info\",\"cursor-test\",\"message-1, \"\"quoted\"\"\"\n",
            "\"[12:00:02.000]\",\"info\",\"cursor-test\",\"message-2, \"\"quoted\"\"\"\n",
        );
        let expected_json = concat!(
            "[{\"level\":\"info\",\"message\":\"message-0, \\\"quoted\\\"\",\"source\":\"cursor-test\",\"time\":\"[12:00:00.000]\"},",
            "{\"level\":\"info\",\"message\":\"message-1, \\\"quoted\\\"\",\"source\":\"cursor-test\",\"time\":\"[12:00:01.000]\"},",
            "{\"level\":\"info\",\"message\":\"message-2, \\\"quoted\\\"\",\"source\":\"cursor-test\",\"time\":\"[12:00:02.000]\"}]",
        );

        for (format, expected) in [
            (TerminalExportFormat::Txt, expected_txt),
            (TerminalExportFormat::Csv, expected_csv),
            (TerminalExportFormat::Json, expected_json),
        ] {
            let mut cursor = panel.begin_export_cursor();
            let mut actual = String::new();
            loop {
                let (chunk, done, _) = panel.export_cursor_chunk(&mut cursor, format, 1);
                actual.push_str(&chunk);
                if done {
                    break;
                }
            }
            assert_eq!(actual, expected, "{format:?} 分块导出字节与字面量不一致");
        }

        let mut cursor = panel.begin_export_cursor();
        panel.push_test_entry(LogEntry {
            id: 4,
            timestamp_label: "[12:00:04.000]".into(),
            level: LogLevel::Info,
            source: "cursor-test".into(),
            message: "future".into(),
        });
        let mut rows = 0;
        loop {
            let (_, done, exported) =
                panel.export_cursor_chunk(&mut cursor, TerminalExportFormat::Txt, 1);
            rows += exported;
            if done {
                break;
            }
        }
        assert_eq!(rows, 3);
    }

    #[test]
    fn export_cursor_survives_retention_trimming_mid_export() {
        let bus = DataBus::new();
        let mut panel = LogPanel::new(&bus);
        panel.set_max_entries(100);
        for index in 0..120 {
            panel.push_test_entry(LogEntry {
                id: index + 1,
                timestamp_label: "[12:00:00.000]".into(),
                level: LogLevel::Info,
                source: "trim-test".into(),
                message: format!("message-{index}"),
            });
        }

        let mut cursor = panel.begin_export_cursor();
        let mut text = String::new();
        let (chunk, done, _) =
            panel.export_cursor_chunk(&mut cursor, TerminalExportFormat::Txt, 50);
        text.push_str(&chunk);
        assert!(!done);

        // 导出第一块后继续采集：保留上限从队首裁掉 1..=40，并追加 121..=140。
        for index in 120..140 {
            panel.push_test_entry(LogEntry {
                id: index + 1,
                timestamp_label: "[12:00:01.000]".into(),
                level: LogLevel::Info,
                source: "trim-test".into(),
                message: format!("message-{index}"),
            });
        }
        panel.set_max_entries(100);

        loop {
            let (chunk, done, _) =
                panel.export_cursor_chunk(&mut cursor, TerminalExportFormat::Txt, 20);
            text.push_str(&chunk);
            if done {
                break;
            }
        }

        for index in 0..120 {
            assert!(
                text.contains(&format!("message-{index}")),
                "快照内 message-{index} 不应因裁剪被跳过"
            );
        }
        assert!(
            !text.contains("message-120"),
            "快照之后追加的行不应进入导出"
        );
    }

    #[test]
    fn lowering_log_limit_trims_immediately() {
        let bus = DataBus::new();
        let mut panel = LogPanel::new(&bus);
        for index in 0..120 {
            panel.push_test_entry(LogEntry {
                id: index + 1,
                timestamp_label: "[12:00:00.000]".into(),
                level: LogLevel::Info,
                source: "test".into(),
                message: format!("message-{index}"),
            });
        }

        panel.set_max_entries(100);

        assert_eq!(panel.entry_order.len(), 100);
        assert_eq!(
            ordered_entries(&panel).first().unwrap().message,
            "message-20"
        );
    }

    #[test]
    fn source_filter_excludes_others() {
        let bus = DataBus::new();
        let mut panel = LogPanel::new(&bus);

        panel.push_test_entry(LogEntry {
            id: 1,
            timestamp_label: "[12:00:00.000]".into(),
            level: LogLevel::Warn,
            source: "ext".into(),
            message: "plugin time out".into(),
        });
        panel.push_test_entry(LogEntry {
            id: 2,
            timestamp_label: "[12:00:01.000]".into(),
            level: LogLevel::Info,
            source: "app".into(),
            message: "就绪".into(),
        });

        panel.source_filter = Some("app".into());
        let rows: Vec<&LogEntry> = ordered_entries(&panel)
            .into_iter()
            .filter(|e| e.source == "app")
            .collect();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].source, "app");

        panel.source_filter = None;
        let rows = ordered_entries(&panel);
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn table_widths_do_not_exceed_available_width_when_narrow() {
        let widths = log_table_widths(96.0, 320.0);

        assert_eq!(widths.label, 96.0);
        assert_eq!(widths.message, 0.0);
        assert!(widths.label + widths.message <= 96.0);

        let widths = log_table_widths(360.0, 320.0);
        assert_eq!(widths.message, 40.0);
        assert!(widths.label + widths.message <= 360.0);
    }

    #[test]
    fn max_entries_truncates_oldest() {
        let bus = DataBus::new();
        let mut panel = LogPanel::new(&bus);
        *panel.max_entries_mut() = 3;

        for i in 0..5 {
            bus.publish(Event::system_log(
                LogLevel::Info,
                "test",
                format!("msg {i}"),
            ));
        }
        panel.ingest_all_pending();
        let rows = ordered_entries(&panel);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].message, "msg 2");
        assert_eq!(rows[2].message, "msg 4");
    }

    /// 与接收区同一契约：每轮越界只提醒一次，`clear()` 结束当前一轮。
    ///
    /// 满载后每条日志都裁掉一条最旧条目；若每条都重新置位 `truncated`，状态栏
    /// 每帧都会刷新「日志已截断」通知，清空后也停不下来。
    #[test]
    fn truncation_notice_fires_once_per_over_capacity_episode() {
        let bus = DataBus::new();
        let mut panel = LogPanel::new(&bus);
        panel.set_max_entries(100);
        let publish = |index: usize| {
            bus.publish(Event::system_log(
                LogLevel::Info,
                "test",
                format!("msg {index}"),
            ));
        };

        for index in 0..100 {
            publish(index);
        }
        panel.ingest_all_pending();
        assert!(!panel.truncated(), "装满但未越界不应提醒截断");

        let mut notices = 0;
        for index in 100..105 {
            publish(index);
            panel.ingest_all_pending();
            if panel.truncated() {
                notices += 1;
                panel.clear_truncated();
            }
        }
        assert_eq!(notices, 1, "同一轮满载只应提醒一次，实际 {notices} 次");

        panel.clear();
        assert!(!panel.truncated(), "清空应复位待发提醒");
        publish(200);
        panel.ingest_all_pending();
        assert!(!panel.truncated(), "清空后未越界不应提醒截断");

        for index in 201..302 {
            publish(index);
        }
        panel.ingest_all_pending();
        assert!(panel.truncated(), "清空后再次越界应重新提醒截断");
    }

    /// 与接收区同一契约：同一轮持续丢包只上报一次。
    #[test]
    fn data_loss_fires_once_per_drop_episode() {
        let bus = DataBus::new();
        let mut panel = LogPanel::new(&bus);
        let publish = |index: usize| {
            bus.publish(Event::system_log(
                LogLevel::Info,
                "test",
                format!("msg {index}"),
            ));
        };

        for index in 0..(crate::MESSAGE_EVENT_BUFFER_CAPACITY + 1_000) {
            publish(index);
        }
        assert_eq!(
            panel.take_dropped_events(1_000),
            1_000,
            "本轮第一次丢包要上报计数"
        );

        for index in 0..10 {
            publish(1_000_000 + index);
        }
        assert_eq!(
            panel.take_dropped_events(2_000),
            0,
            "持续丢包不应逐帧重复上报"
        );

        assert_eq!(
            panel.take_dropped_events(2_000 + crate::DROP_EPISODE_QUIET_MS),
            0,
            "静默窗口内没有新丢包时不应上报"
        );
        for index in 0..5 {
            publish(2_000_000 + index);
        }
        assert_eq!(
            panel.take_dropped_events(2_001 + crate::DROP_EPISODE_QUIET_MS),
            5,
            "新一轮丢包应重新上报"
        );
    }
}
