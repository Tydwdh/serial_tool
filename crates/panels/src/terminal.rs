//! 接收区面板：多端口 RX/TX 行、HEX/原始/文本、搜索、复制/导出与保留上限。

use crate::scrollback::{ExportChunkState, Scrollback};
use crate::{
    MAX_INGEST_PER_FRAME, MESSAGE_EVENT_BUFFER_CAPACITY,
    design::{self, ButtonKind},
    fmt_ts,
    table::{
        AutoScrollState, MessageSearch, RowHighlight, RowSelection, TextSelectionRows,
        bulk_copy_button, claim_copy_focus, copy_text_with_feedback, edge_scroll_delta,
        owns_copy_focus, report_copy_feedback, wheel_scroll_during_selection,
    },
    theme,
    virtual_list::VirtualRowIndex,
};
use egui::text_selection::LabelSelectionState;
use egui::{Color32, RichText, ScrollArea, Sense, Stroke};
use egui_material_icons::icons::{
    ICON_DELETE_SWEEP, ICON_DOWNLOAD, ICON_FILTER_ALT_OFF, ICON_SEARCH, ICON_TERMINAL,
};
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash, Hasher};
use tool_application::service::terminal_store::{
    MAX_TERMINAL_BLOCK_BYTES, TerminalAssembler, TerminalItem, TerminalStore, TerminalStoreUpdate,
};
use tool_core::topics as serial_topics;
use tool_core::{Direction, Event};
use tool_databus::{DataBus, TopicFilter};

mod export;
mod rows;
mod screen;
mod view;

use export::*;
use rows::*;
use view::*;

const TIME_COL_WIDTH: f32 = 118.0;
const PORT_COL_WIDTH: f32 = 52.0;
const DIR_COL_WIDTH: f32 = 28.0;
const ROW_LEFT_PADDING: f32 = 4.0;
const COL_GAP: f32 = 3.0;
const PREVIEW_COL_MIN_WIDTH: f32 = 80.0;
const COPY_OWNER: &str = "terminal";
/// 清空按钮两步确认的状态 id。
const CLEAR_CONFIRM_ID: &str = "terminal-clear-confirm";

/// 终端端口列的短显示名：IPv4 地址 + 端口（如 `192.168.1.100:7125`）
/// 只显示 IP 后两段（`1.100`），避免长端口名占据接收区视野；
/// 其余端口名（COM3、虚拟端口等）原样返回。
/// 仅用于界面显示，CSV/JSONL 导出仍使用完整端口名。
fn short_port_display(port: &str) -> Cow<'_, str> {
    let host = port.rsplit_once(':').map(|(h, _)| h).unwrap_or(port);
    let segments: Vec<&str> = host.split('.').collect();
    if segments.len() == 4
        && segments
            .iter()
            .all(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_digit()))
    {
        Cow::Owned(format!(
            "{}.{}",
            segments[segments.len() - 2],
            segments[segments.len() - 1]
        ))
    } else {
        Cow::Borrowed(port)
    }
}

/// 端口列的显示名：配置了别名则显示别名，否则回退到短显示（IPv4 后两段）。
/// 仅用于界面显示，CSV/JSONL 导出仍使用完整端口名。
fn port_display_name<'b>(port: &'b str, port_aliases: &'b HashMap<String, String>) -> Cow<'b, str> {
    if let Some(alias) = port_aliases.get(port)
        && !alias.trim().is_empty()
    {
        Cow::Borrowed(alias.as_str())
    } else {
        short_port_display(port)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalExportFormat {
    Txt,
    Csv,
    Json,
}

/// 跳转目标行高亮总时长（秒）。
const NAV_HIGHLIGHT_DURATION: f64 = 1.5;
/// 跳转目标行高亮末段淡出时长（秒）。
const NAV_FADE: f64 = 0.3;

pub struct TerminalPanel {
    scrollback: Scrollback,
    store: TerminalStore,
    assembler: TerminalAssembler,
    view_index: TerminalViewIndex,
    /// 端口别名（app 层注入，渲染端口列时优先显示）。
    port_aliases: HashMap<String, String>,

    show_rx: bool,
    show_tx: bool,
    show_hex: bool,
    show_raw: bool,
    auto_scroll: AutoScrollState,
    /// 工具栏产生的导出请求，由 app 层打开原生文件保存框并写入文件。
    export_request: Option<TerminalExportFormat>,

    search: MessageSearch,
    port_filter: Option<String>,

    pub height: f32,

    /// 双击搜索匹配行时设置：下帧清除搜索并滚动到该行。
    pending_navigate_to_id: Option<u64>,
    /// 跳转目标行高亮：(目标行 id, 起始时间秒)。渲染时若命中且未超时画强调色并淡出。
    navigate_highlight: Option<(u64, f64)>,

    /// 用户可调的字体大小（10-24px），默认 13.0
    pub font_size: f32,
    /// 展示块的空闲结束阈值：只决定"何时把未封存的行封存"（影响后续数据是否并入同一行），
    /// 不代表协议帧边界，也不再影响显示（未封存的行与封存的行渲染相同）。
    pub merge_window_ms: u64,
    /// 框选状态
    pub selection: RowSelection,
    /// 字符级拖选覆盖的行；用于在自动滚动时保活视口外的选区端点。
    text_selection_rows: TextSelectionRows,
    /// 接收消息流的虚拟行索引：只布局视口和 overscan 范围内的行。
    virtual_rows: VirtualRowIndex,
}

struct VisibleRow<'a> {
    id: u64,
    port: Option<Cow<'a, str>>,
    timestamp_label: Cow<'a, str>,
    direction: Direction,
    raw_text: Cow<'a, str>,
    display_text: Cow<'a, str>,
    hex_text: Cow<'a, str>,
    preview_text: Cow<'a, str>,
}

/// 导出游标：点「导出」时不先物化全部可见行，所属面板按稳定 id 顺序、以有界
/// 批次被扫描，所以 5 万行的导出不会在首帧制造大块临时分配。
/// 原生与浏览器两端的导出都走这一条路径。
pub struct TerminalExportCursor {
    filter: TerminalViewFilter,
    last_id: Option<u64>,
    max_id: Option<u64>,
    progress: ExportChunkState,
}

#[derive(Clone, PartialEq, Eq)]
struct TerminalViewFilter {
    port_filter: Option<String>,
    show_rx: bool,
    show_tx: bool,
    search_text: String,
    search_case_sensitive: bool,
    show_hex: bool,
    show_raw: bool,
}

#[derive(Default)]
struct TerminalViewIndex {
    visible_ids: Vec<u64>,
    filter: Option<TerminalViewFilter>,
    changed_ids: BTreeSet<u64>,
    removed_ids: BTreeSet<u64>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct VisibleIdsUpdate {
    changed: bool,
    append_only: bool,
}

impl TerminalViewIndex {
    fn clear(&mut self) {
        self.visible_ids.clear();
        self.filter = None;
        self.changed_ids.clear();
        self.removed_ids.clear();
    }

    fn mark_changed(&mut self, ids: impl IntoIterator<Item = u64>) {
        self.changed_ids.extend(ids);
    }

    fn mark_removed(&mut self, ids: impl IntoIterator<Item = u64>) {
        self.removed_ids.extend(ids);
    }

    fn sync(&mut self, store: &TerminalStore, filter: TerminalViewFilter) -> VisibleIdsUpdate {
        let query =
            crate::search::SearchQuery::new(&filter.search_text, filter.search_case_sensitive);

        if self.filter.as_ref() != Some(&filter) {
            let next_visible_ids: Vec<u64> = store
                .iter()
                .filter(|item| terminal_item_matches(item, &filter, &query))
                .map(TerminalItem::id)
                .collect();
            let visible_ids_changed = self.visible_ids != next_visible_ids;
            self.visible_ids = next_visible_ids;
            self.filter = Some(filter);
            self.changed_ids.clear();
            self.removed_ids.clear();
            return VisibleIdsUpdate {
                changed: visible_ids_changed,
                append_only: false,
            };
        }

        let mut update = VisibleIdsUpdate::default();
        for id in std::mem::take(&mut self.removed_ids) {
            if let Ok(index) = self.visible_ids.binary_search(&id) {
                self.visible_ids.remove(index);
                update.changed = true;
                update.append_only = false;
            }
        }

        for id in std::mem::take(&mut self.changed_ids) {
            let should_be_visible = store
                .get(id)
                .is_some_and(|item| terminal_item_matches(item, &filter, &query));
            match self.visible_ids.binary_search(&id) {
                Ok(index) if !should_be_visible => {
                    self.visible_ids.remove(index);
                    update.changed = true;
                    update.append_only = false;
                }
                Err(index) if should_be_visible => {
                    let append_candidate = !update.changed || update.append_only;
                    self.visible_ids.insert(index, id);
                    update.changed = true;
                    update.append_only = append_candidate && index == self.visible_ids.len() - 1;
                }
                _ => {}
            }
        }
        update
    }
}

impl VisibleRow<'static> {
    fn from_item(item: &TerminalItem) -> Self {
        let raw_text = String::from_utf8_lossy(item.bytes()).into_owned();
        Self {
            id: item.id(),
            port: Some(Cow::Owned(item.port().to_owned())),
            timestamp_label: Cow::Owned(format!("[{}]", fmt_ts(item.first_timestamp_ms()))),
            direction: item.direction(),
            display_text: Cow::Owned(format_terminal_text(&raw_text)),
            hex_text: Cow::Owned(format_hex(item.bytes())),
            preview_text: Cow::Owned(format_utf8_preview(item.bytes())),
            raw_text: Cow::Owned(raw_text),
        }
    }
}

/// 渲染一段导出内容：`first` 决定是否补表头/数组左括号，`has_previous` 决定是否补
/// 分段之间的分隔符，`done` 决定是否收尾（TXT 末尾换行、JSON 右括号）。
/// 这是导出字节流的唯一渲染实现，两端导出都通过增量游标
/// （[`TerminalExportCursor`] 的 `export_cursor_chunk`）走到这里。
fn render_terminal_export_chunk(
    format: TerminalExportFormat,
    rows: &[VisibleRow<'static>],
    show_hex: bool,
    show_raw: bool,
    first: bool,
    has_previous: bool,
    done: bool,
) -> String {
    match format {
        TerminalExportFormat::Txt => {
            let mut output = String::new();
            if has_previous && !rows.is_empty() {
                output.push('\n');
            }
            output.push_str(
                &rows
                    .iter()
                    .map(|row| visible_row_content(row, show_hex, show_raw))
                    .collect::<Vec<_>>()
                    .join("\n"),
            );
            if done && !rows.is_empty() {
                output.push('\n');
            }
            output
        }
        TerminalExportFormat::Csv => {
            let mut output = String::new();
            if first {
                output.push_str("time,port,direction,");
                output.push_str(content_column_name(show_hex, show_raw));
                output.push('\n');
            }
            for row in rows {
                output.push_str(&visible_row_csv_record(row, show_hex, show_raw));
                output.push('\n');
            }
            output
        }
        TerminalExportFormat::Json => {
            let mut output = String::new();
            if first {
                output.push('[');
            } else if has_previous && !rows.is_empty() {
                output.push(',');
            }
            for (index, row) in rows.iter().enumerate() {
                if index > 0 {
                    output.push(',');
                }
                output.push_str(
                    &serde_json::to_string(&visible_row_json(row, show_hex, show_raw))
                        .unwrap_or_else(|_| "null".to_owned()),
                );
            }
            if done {
                output.push(']');
            }
            output
        }
    }
}

/// 导出记录里的内容列名/JSON 字段名：HEX 模式为 `hex`，原始模式为 `raw`，否则为 `text`。
fn content_column_name(show_hex: bool, show_raw: bool) -> &'static str {
    if show_hex {
        "hex"
    } else if show_raw {
        "raw"
    } else {
        "text"
    }
}

/// 一行终端记录的 CSV 文本（不含行尾换行）；列顺序与表头 `time,port,direction,<内容列>` 对应。
fn visible_row_csv_record(row: &VisibleRow<'_>, show_hex: bool, show_raw: bool) -> String {
    [
        csv_cell(&row.timestamp_label),
        csv_cell(row.port.as_deref().unwrap_or("")),
        csv_cell(direction_export_label(row.direction)),
        csv_cell(&visible_row_content(row, show_hex, show_raw)),
    ]
    .join(",")
}

fn visible_row_json(row: &VisibleRow<'_>, show_hex: bool, show_raw: bool) -> serde_json::Value {
    let content_key = content_column_name(show_hex, show_raw);
    serde_json::json!({
        "time": row.timestamp_label.to_string(),
        "port": row.port.as_deref().unwrap_or(""),
        "direction": direction_export_label(row.direction),
        content_key: visible_row_content(row, show_hex, show_raw),
    })
}

fn terminal_item_matches(
    item: &TerminalItem,
    filter: &TerminalViewFilter,
    query: &crate::search::SearchQuery,
) -> bool {
    if filter
        .port_filter
        .as_deref()
        .is_some_and(|port| port != item.port())
        || !entry_visible(item.direction(), filter.show_rx, filter.show_tx)
    {
        return false;
    }

    if query.is_empty() {
        return true;
    }

    let row = VisibleRow::from_item(item);
    row_matches_search(&row, query, filter.show_hex, filter.show_raw)
}

struct RenderOutcome {
    inner_rect: egui::Rect,
    content_height: f32,
    offset_y: f32,
    /// 双击搜索匹配行时设置：该行的 entry id，供调用方清除搜索并跳转。
    pending_navigate_to_id: Option<u64>,
}

impl TerminalPanel {
    pub fn new(bus: &DataBus) -> Self {
        Self {
            scrollback: Scrollback::new(
                bus,
                TopicFilter::prefix("transport.serial."),
                MESSAGE_EVENT_BUFFER_CAPACITY,
                50_000,
            ),
            store: TerminalStore::new(50_000),
            assembler: TerminalAssembler {
                idle_finalize_ms: 5,
                max_block_bytes: MAX_TERMINAL_BLOCK_BYTES,
            },
            view_index: TerminalViewIndex::default(),
            port_aliases: HashMap::new(),

            show_rx: true,
            show_tx: true,
            show_hex: false,
            show_raw: false,
            auto_scroll: AutoScrollState::default(),
            export_request: None,

            search: MessageSearch::default(),
            port_filter: None,

            height: 350.0,

            pending_navigate_to_id: None,
            navigate_highlight: None,

            font_size: 13.0,
            merge_window_ms: 5,
            selection: RowSelection::new(0),
            text_selection_rows: TextSelectionRows::default(),
            virtual_rows: VirtualRowIndex::default(),
        }
    }

    /// 一次性摄入积压事件：启动或长时间卡顿后的追赶路径。
    pub fn ingest_all_pending(&mut self) -> usize {
        // 每帧最多摄入 5000 条，防止大量数据突发时 UI 卡顿
        const MAX_INGEST_ALL: usize = 5000;
        self.ingest(MAX_INGEST_ALL)
    }

    /// 常规每帧摄入，预算受 `MAX_INGEST_PER_FRAME` 限制。
    pub fn ingest_pending(&mut self) -> usize {
        self.ingest(MAX_INGEST_PER_FRAME)
    }

    fn ingest(&mut self, budget: usize) -> usize {
        let mut count = 0;
        let mut batch = self.scrollback.take_batch(budget);
        for event in batch.drain(..) {
            if !matches!(
                event.topic.as_str(),
                serial_topics::SERIAL_RX | serial_topics::SERIAL_TX
            ) {
                continue;
            }

            self.push_event(event);
            count += 1;
        }
        self.scrollback.recycle_batch(batch);

        if count > 0 {
            self.enforce_max_entries();
        }

        count
    }

    pub fn clear(&mut self) {
        self.scrollback.clear();
        self.store.clear();
        self.view_index.clear();
        self.auto_scroll.reset();
        self.search.clear();
        self.port_filter = None;
        self.virtual_rows.clear();
        // 清空后重置为自动滚动，与 LogPanel::clear() 保持一致
        self.show_raw = false;
        self.selection.clear();
        self.text_selection_rows.clear();
    }

    /// 取走自上次调用以来新丢弃的事件数；同一轮持续丢包只返回一次正数。
    ///
    /// 快速接收时 UI 消费不过来，`take_dropped_count` 每帧都会非零。若每帧都上报，
    /// 通知文本里的计数每帧都在变，Toast 无法按文本去重，屏幕上会滚出一串新红条。
    /// 因此本轮第一次丢包立即返回计数；之后持续丢包只更新静默计时、不重复上报；
    /// 连续 `DROP_EPISODE_QUIET_MS` 没有新丢包才算这一轮结束，下一轮重新上报。
    pub fn take_dropped_events(&mut self, now_ms: u64) -> u64 {
        self.scrollback.take_dropped_events(now_ms)
    }

    pub fn max_entries(&self) -> usize {
        self.scrollback.max_entries()
    }

    pub fn max_entries_mut(&mut self) -> &mut usize {
        self.scrollback.max_entries_mut()
    }

    /// Split borrow for the shared data-settings view: the merge window and
    /// the retention cap live in different fields, so hand both out at once.
    pub fn data_settings_mut(&mut self) -> (&mut u64, &mut usize) {
        (&mut self.merge_window_ms, self.scrollback.max_entries_mut())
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

    /// 设置接收区的全局保留上限，并立即清理所有端口中最旧的条目。
    pub fn set_max_entries(&mut self, max_entries: usize) {
        self.scrollback.set_max_entries(max_entries);
        self.enforce_max_entries();
    }

    /// 同步端口别名（app 层在别名变更后调用）。
    pub fn set_port_aliases(&mut self, aliases: &HashMap<String, String>) {
        self.port_aliases = aliases.clone();
    }

    fn enforce_max_entries(&mut self) {
        let removed = self.store.set_max_entries(self.scrollback.max_entries());
        self.view_index.mark_removed(removed.iter().copied());
        self.scrollback
            .note_trimmed(removed.len(), self.store.len());
    }

    fn current_view_filter(&self) -> TerminalViewFilter {
        TerminalViewFilter {
            port_filter: self.port_filter.clone(),
            show_rx: self.show_rx,
            show_tx: self.show_tx,
            search_text: self.search.text.clone(),
            search_case_sensitive: self.search.case_sensitive,
            show_hex: self.show_hex,
            show_raw: self.show_raw,
        }
    }

    #[cfg(test)]
    fn collect_visible_rows(&mut self) -> Vec<VisibleRow<'static>> {
        let filter = self.current_view_filter();
        self.view_index.sync(&self.store, filter);
        self.view_index
            .visible_ids
            .iter()
            .filter_map(|id| self.store.get(*id))
            .map(VisibleRow::from_item)
            .collect()
    }

    pub fn take_export_request(&mut self) -> Option<TerminalExportFormat> {
        self.export_request.take()
    }

    pub fn begin_export_cursor(&self) -> TerminalExportCursor {
        TerminalExportCursor {
            filter: self.current_view_filter(),
            last_id: None,
            max_id: self.store.iter().next_back().map(TerminalItem::id),
            progress: ExportChunkState::new(),
        }
    }

    /// Render at most `scan_budget` store items and return
    /// `(text, finished, exported_rows)`.  The scan budget is deliberately
    /// independent from the number of matching rows: a restrictive filter
    /// cannot turn one frame into an unbounded full-store scan.
    pub fn export_cursor_chunk(
        &self,
        cursor: &mut TerminalExportCursor,
        format: TerminalExportFormat,
        scan_budget: usize,
    ) -> (String, bool, usize) {
        if cursor.progress.done() {
            return (String::new(), true, 0);
        }
        // 导出期间用户仍可编辑搜索框；谓词必须来自开始导出时的游标快照，
        // 否则同一文件的前后批次会按两个不同的查询过滤。
        let query = crate::search::SearchQuery::new(
            &cursor.filter.search_text,
            cursor.filter.search_case_sensitive,
        );
        let mut iter = self.store.iter_after(cursor.last_id).peekable();
        let mut rows = Vec::new();
        let mut scanned = 0;
        let budget = scan_budget.max(1);
        while scanned < budget {
            let Some(item) = iter.peek() else {
                break;
            };
            if cursor.max_id.is_some_and(|max_id| item.id() > max_id) {
                break;
            }
            let Some(item) = iter.next() else {
                break;
            };
            scanned += 1;
            cursor.last_id = Some(item.id());
            if terminal_item_matches(item, &cursor.filter, &query) {
                rows.push(VisibleRow::from_item(item));
            }
        }
        let done = iter
            .peek()
            .is_none_or(|item| cursor.max_id.is_some_and(|max_id| item.id() > max_id));
        let (first, has_previous) = cursor.progress.begin();
        let exported = rows.len();
        cursor.progress.finish(done, exported);
        (
            render_terminal_export_chunk(
                format,
                &rows,
                cursor.filter.show_hex,
                cursor.filter.show_raw,
                first,
                has_previous,
                done,
            ),
            done,
            exported,
        )
    }

    pub fn port_names(&self) -> Vec<String> {
        self.store.port_names()
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        screen::terminal_ui(self, ui);
    }

    fn apply_render_outcome(
        &mut self,
        scroll_key: &str,
        outcome: RenderOutcome,
        scroll_delta_y: f32,
        ui: &egui::Ui,
    ) {
        if let Some(id) = outcome.pending_navigate_to_id {
            self.pending_navigate_to_id = Some(id);
        }
        self.auto_scroll.update(
            ui,
            scroll_key,
            outcome.inner_rect,
            outcome.content_height,
            outcome.offset_y,
            scroll_delta_y,
        );
    }

    fn push_event(&mut self, event: Event) {
        let port = event
            .metadata
            .get("port")
            .and_then(|value| value.as_str())
            .or_else(|| event.source.strip_prefix("serial:"))
            .unwrap_or("default")
            .to_owned();
        let bytes = payload_bytes(&event);
        if bytes.is_empty() {
            return;
        }

        self.assembler.idle_finalize_ms = self.merge_window_ms;
        let update: TerminalStoreUpdate =
            self.store
                .ingest(self.assembler, &event, port, bytes.as_ref());
        // 未封存的行会随接收增长，但**离屏**行高不在这里重置：用户在翻历史时不该因为
        // 后台接收而跳位置。行进入视口后由 layout 收敛到真实高度（`set_height`）。
        self.view_index.mark_changed(update.changed_ids);
        self.view_index
            .mark_removed(update.removed_ids.iter().copied());
        self.scrollback
            .note_trimmed(update.removed_ids.len(), self.store.len());
        // 全局上限裁掉的条目走与 set_max_entries 相同的清理路径。
        self.enforce_max_entries();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tool_application::service::terminal_store::{Continuation, TerminalRecord};
    use tool_core::Payload;
    use tool_databus::DataBus;

    fn port_items<'a>(panel: &'a TerminalPanel, port: &str) -> Vec<&'a TerminalItem> {
        panel
            .store
            .iter()
            .filter(|item| item.port() == port)
            .collect()
    }

    fn item_text(item: &TerminalItem) -> String {
        String::from_utf8_lossy(item.bytes()).into_owned()
    }

    /// 在 harness 中渲染终端面板。
    ///
    /// kittest 在构建 harness 时就会先跑一帧，而 `icon_only` 用到的具名字体族
    /// "material-icons" 必须在那一帧之前注册。因此第一帧只注册字体、不渲染面板。
    fn terminal_harness<'a>(
        panel: &'a std::cell::RefCell<TerminalPanel>,
        size: egui::Vec2,
    ) -> egui_kittest::Harness<'a> {
        let registered = std::cell::Cell::new(false);
        let mut harness = egui_kittest::Harness::builder()
            .with_size(size)
            .build_ui(move |ui| {
                if !registered.get() {
                    registered.set(true);
                    egui_material_icons::initialize(ui.ctx());
                    return;
                }
                panel.borrow_mut().ui(ui);
            });
        harness.run();
        harness
    }

    #[test]
    fn narrow_toolbar_keeps_the_clear_confirmation_on_one_row() {
        use egui_kittest::kittest::Queryable as _;

        let bus = DataBus::new();
        let panel = std::cell::RefCell::new(TerminalPanel::new(&bus));
        let mut harness = terminal_harness(&panel, egui::vec2(1200.0, 240.0));

        // 把面板收窄到「刚好放下一行工具栏」，这就是用户报的窄面板场景。
        let idle = harness.get_by_label_contains("清空").rect();
        let row_y = idle.min.y;
        harness.set_size(egui::vec2(idle.max.x + 32.0, 240.0));
        harness.run();
        assert_eq!(
            harness.get_by_label_contains("清空").rect().min.y,
            row_y,
            "前提：常态下工具栏正好放得下一行"
        );

        harness.get_by_label_contains("清空").click();
        harness.run();

        let armed = harness
            .query_by_label_contains("确认")
            .expect("首次点击进入确认态");
        assert_eq!(armed.rect().min.y, row_y, "确认态不得把工具栏折到下一行");
        assert!(
            harness.query_by_label_contains("取消").is_none(),
            "确认态不得插入额外控件"
        );
        // 测试环境没有中日韩字体，两个全角字走回退字形时会有几像素差异，
        // 因此只允许极小抖动——关键仍然是「不变宽」。
        assert!(
            armed.rect().width() <= idle.width() + 4.0,
            "确认态不得让按钮变宽：idle={} armed={}",
            idle.width(),
            armed.rect().width()
        );
    }

    #[test]
    fn clicking_clear_twice_empties_the_terminal() {
        use egui_kittest::kittest::Queryable as _;

        let bus = DataBus::new();
        let panel = std::cell::RefCell::new(TerminalPanel::new(&bus));
        bus.publish(
            Event::new(
                serial_topics::SERIAL_RX,
                "serial:COM1",
                Direction::Rx,
                Payload::Bytes(b"payload\n".to_vec()),
            )
            .with_metadata(serde_json::json!({ "port": "COM1" })),
        );
        panel.borrow_mut().ingest_all_pending();

        let mut harness = terminal_harness(&panel, egui::vec2(1200.0, 240.0));

        // 第一次点击只进入确认态，不能丢数据。
        harness.get_by_label_contains("清空").click();
        harness.run();
        assert_eq!(
            panel.borrow().store.iter().count(),
            1,
            "首次点击不得清空终端"
        );

        harness.get_by_label_contains("确认").click();
        harness.run();
        assert_eq!(
            panel.borrow().store.iter().count(),
            0,
            "第二次点击才真正清空"
        );
    }

    #[test]
    fn short_port_display_trims_ipv4_port_to_last_two_octets() {
        assert_eq!(short_port_display("192.168.1.100:7125"), "1.100");
        assert_eq!(short_port_display("10.0.0.5:7125"), "0.5");
        assert_eq!(short_port_display("192.168.100.250:4408"), "100.250");
    }

    #[test]
    fn short_port_display_keeps_other_port_names() {
        assert_eq!(short_port_display("COM3"), "COM3");
        assert_eq!(short_port_display("/dev/ttyUSB0"), "/dev/ttyUSB0");
        // 非 IPv4（含字母的主机名）不截断
        assert_eq!(
            short_port_display("klipper.local:7125"),
            "klipper.local:7125"
        );
    }

    #[test]
    fn port_display_name_prefers_alias() {
        let mut aliases = HashMap::new();
        aliases.insert("192.168.1.100:7125".to_owned(), "主控板".to_owned());
        assert_eq!(port_display_name("192.168.1.100:7125", &aliases), "主控板");
    }

    #[test]
    fn port_display_name_falls_back_to_short() {
        let aliases = HashMap::new();
        assert_eq!(port_display_name("192.168.1.100:7125", &aliases), "1.100");
        assert_eq!(port_display_name("COM3", &aliases), "COM3");
    }

    #[test]
    fn port_display_name_ignores_blank_alias() {
        let mut aliases = HashMap::new();
        aliases.insert("COM3".to_owned(), "  ".to_owned());
        assert_eq!(port_display_name("COM3", &aliases), "COM3");
    }

    #[test]
    fn ingest_serial_rx_keeps_received_entry() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);

        bus.publish(
            Event::new(
                serial_topics::SERIAL_RX,
                "serial:COM1",
                Direction::Rx,
                Payload::Bytes(b"hello".to_vec()),
            )
            .with_metadata(serde_json::json!({ "port": "COM1" })),
        );

        assert_eq!(panel.ingest_all_pending(), 1);

        let items = port_items(&panel, "COM1");
        assert_eq!(items.len(), 1);

        let item = items[0];
        assert_eq!(item.direction(), Direction::Rx);
        assert_eq!(item_text(item), "hello");
        assert!(item.is_live());
        assert_eq!(format_hex(item.bytes()), "68 65 6C 6C 6F");
    }

    #[test]
    fn merge_does_not_create_unbounded_visual_entry() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);
        let first = "a".repeat(MAX_TERMINAL_BLOCK_BYTES);

        for (timestamp, text) in [(1_000, first), (1_001, "b".to_owned())] {
            bus.publish(
                Event::with_timestamp(
                    timestamp,
                    serial_topics::SERIAL_RX,
                    "serial:COM1",
                    Direction::Rx,
                    Payload::Text(text),
                )
                .with_metadata(serde_json::json!({ "port": "COM1" })),
            );
        }

        assert_eq!(panel.ingest_all_pending(), 2);
        let items = port_items(&panel, "COM1");
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].bytes().len(), MAX_TERMINAL_BLOCK_BYTES);
        assert_eq!(item_text(items[1]), "b");
        assert!(!items[0].is_live());
        assert!(items[1].is_live());
    }

    /// 未封存的长行必须整段进 layout（换行折行显示），不再被压成"…" + 尾部。
    ///
    /// 第 61 轮删掉了 LiveTail 的单行压缩：从前未封存的行只保留最后一段、超出行宽就前缀
    /// `…`，于是"超过一行的数据"在接收区只显示一小截，而且在没有后续数据把它封存之前
    /// 一直保持那样。这里取的是**真正交给 layout 的 galley**（`build_row_galleys` 的产物）：
    /// 文本必须逐字完整、行高必须真的折成多行；压缩不管被写回哪一层，这条都会红。
    #[test]
    fn an_unsealed_long_line_is_laid_out_in_full() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);
        let long_line: String = "0123456789".repeat(20); // 200 字符，远超一行宽度
        bus.publish(Event::with_timestamp(
            1_000,
            serial_topics::SERIAL_RX,
            "serial:COM1",
            Direction::Rx,
            Payload::Bytes(long_line.clone().into_bytes()),
        ));
        assert_eq!(panel.ingest_all_pending(), 1);

        let rows = panel.collect_visible_rows();
        assert_eq!(rows.len(), 1);
        assert!(
            panel
                .store
                .get(rows[0].id)
                .is_some_and(|item| item.is_live()),
            "这一行必须还是未封存状态，否则本用例没在测 LiveTail 那一段"
        );

        let aliases = HashMap::new();
        let inputs = RowsViewInputs {
            scroll_key: "unsealed-long-line",
            height: 200.0,
            visible_ids_update: VisibleIdsUpdate::default(),
            scroll_to_row: None,
            show_hex: false,
            show_raw: false,
            stick_to_bottom: false,
            force_scroll_to_bottom: false,
            wheel_scroll_delta_y: 0.0,
            font_size: 13.0,
            port_aliases: &aliases,
            empty_title: "",
            empty_hint: "",
            navigate_highlight: None,
        };
        let font_id = egui::FontId::monospace(13.0);
        let widths = TerminalTableWidths {
            label: 120.0,
            hex: 300.0,
            preview: 0.0,
        };
        // 刻意不用 `egui::__run_test_ui`：它把字体清空以省 CPU，而"折成多行"这件事
        // 需要真实字宽。默认 `Context` 会装载内建字体，量得到真实折行。
        let ctx = egui::Context::default();
        let _ = ctx.run_ui(egui::RawInput::default(), |ui| {
            let measure = measure_rows(ui, &widths, &font_id, 18.0, &inputs);
            let rendered = build_row_galleys(ui, &rows[0], 0.0, &measure);
            assert_eq!(
                rendered.galley.text(),
                long_line,
                "未封存的长行必须整段进 layout，而不是只剩尾部 + 省略号"
            );
            assert!(
                rendered.entry_height > 18.0,
                "长行必须真的折成多行显示，实际行高 {}",
                rendered.entry_height
            );
        });
    }

    #[test]
    fn clear_drains_pending_serial_events() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);

        bus.publish(
            Event::new(
                serial_topics::SERIAL_RX,
                "serial:COM1",
                Direction::Rx,
                Payload::Bytes(b"stale".to_vec()),
            )
            .with_metadata(serde_json::json!({ "port": "COM1" })),
        );

        panel.clear();

        assert_eq!(panel.ingest_all_pending(), 0);
        assert!(panel.store.is_empty());
    }

    #[test]
    fn max_entries_is_global_across_ports_and_keeps_newest_events() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);
        panel.set_max_entries(100);

        for index in 0..120 {
            let port = if index % 2 == 0 { "COM1" } else { "COM2" };
            bus.publish(
                Event::with_timestamp(
                    1_000 + index,
                    serial_topics::SERIAL_RX,
                    format!("serial:{port}"),
                    Direction::Rx,
                    Payload::Text(format!("message-{index}\n")),
                )
                .with_metadata(serde_json::json!({ "port": port })),
            );
        }

        assert_eq!(panel.ingest_all_pending(), 120);
        let items: Vec<&TerminalItem> = panel.store.iter().collect();
        assert_eq!(items.len(), 100);
        assert!(items.iter().all(|item| item.first_event_id() > 20));
        let visible_ids: Vec<u64> = panel
            .collect_visible_rows()
            .into_iter()
            .map(|row| row.id)
            .collect();
        assert!(visible_ids.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(panel.truncated());
    }

    /// 截断提醒每轮「越界」只发生一次，不是每个被裁掉的事件都发生一次。
    ///
    /// 状态栏每帧消费 `truncated` 后把它复位；如果面板在满载期间（每条新事件都要裁掉
    /// 一条最旧条目）继续逐条置位，通知就会被逐帧重新推送、Toast 的截止时间被反复续期，
    /// 用户看到的是「清空数据后也一直弹截断」。`clear()` 还必须结束当前这轮，
    /// 否则清空后残留的标志会再报一次上一轮的截断。
    #[test]
    fn truncation_notice_fires_once_per_over_capacity_episode() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);
        panel.set_max_entries(100);
        let publish = |index: u64| {
            bus.publish(Event::with_timestamp(
                index,
                serial_topics::SERIAL_RX,
                "serial:COM1",
                Direction::Rx,
                Payload::Text(format!("message-{index}\n")),
            ));
        };

        // 恰好填满：还没裁掉任何条目，不该提醒。
        for index in 0..100 {
            publish(index);
        }
        assert_eq!(panel.ingest_all_pending(), 100);
        assert!(!panel.truncated(), "装满但未越界不应提醒截断");

        // 满载后每来一条裁一条；状态栏每帧消费并复位标志。
        let mut notices = 0;
        for index in 100..105 {
            publish(index);
            assert_eq!(panel.ingest_all_pending(), 1);
            if panel.truncated() {
                notices += 1;
                panel.clear_truncated();
            }
        }
        assert_eq!(notices, 1, "同一轮满载只应提醒一次，实际 {notices} 次");

        // 清空结束这一轮：后续未越界的数据不得再报截断。
        panel.clear();
        assert!(!panel.truncated(), "清空应复位待发提醒");
        publish(200);
        assert_eq!(panel.ingest_all_pending(), 1);
        assert!(!panel.truncated(), "清空后未越界不应提醒截断");

        // 再次越界属于新一轮，应重新提醒一次（闩锁会复位，不是一次性用完）。
        for index in 201..302 {
            publish(index);
        }
        panel.ingest_all_pending();
        assert!(panel.truncated(), "清空后再次越界应重新提醒截断");
    }

    /// 快速接收时丢包是持续状态：同一轮只上报一次，静默窗口过后才重新武装。
    ///
    /// 每帧都上报会让通知文本里的计数不断变化，Toast 无法按文本去重，
    /// 屏幕上会滚出一串红条（用户看到的「一直刷屏」）。
    #[test]
    fn data_loss_fires_once_per_drop_episode() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);
        let publish = |index: u64| {
            bus.publish(Event::with_timestamp(
                index,
                serial_topics::SERIAL_RX,
                "serial:COM1",
                Direction::Rx,
                Payload::Bytes(b"x".to_vec()),
            ));
        };

        // 不摄入：把订阅环灌满并多发布 1000 条。
        for index in 0..(crate::MESSAGE_EVENT_BUFFER_CAPACITY as u64 + 1_000) {
            publish(index);
        }
        assert_eq!(
            panel.take_dropped_events(1_000),
            1_000,
            "本轮第一次丢包要上报计数"
        );

        // 同一轮继续丢：不再上报。
        for index in 0..10 {
            publish(1_000_000 + index);
        }
        assert_eq!(
            panel.take_dropped_events(2_000),
            0,
            "持续丢包不应逐帧重复上报"
        );

        // 静默窗口走完，这一轮结束；新的丢包重新上报。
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

    #[test]
    fn lowering_max_entries_trims_immediately() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);
        for index in 0..120 {
            bus.publish(Event::with_timestamp(
                index,
                serial_topics::SERIAL_RX,
                "serial:COM1",
                Direction::Rx,
                Payload::Text(format!("message-{index}\n")),
            ));
        }
        panel.ingest_all_pending();

        panel.set_max_entries(100);

        let items = port_items(&panel, "COM1");
        assert_eq!(items.len(), 100);
        assert_eq!(items[0].first_event_id(), 21);
    }

    /// 分块导出逐字节钉死三种格式；并证明游标是快照边界：导出开始后收到的行不进流。
    #[test]
    fn cursor_export_pins_chunk_bytes_and_ignores_future_rows() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);
        for (index, payload) in [
            b"one".to_vec(),
            b"two".to_vec(),
            b"three".to_vec(),
            br#"hello,"world""#.to_vec(),
        ]
        .into_iter()
        .enumerate()
        {
            bus.publish(
                Event::with_timestamp(
                    1_000 + index as u64 * 10,
                    serial_topics::SERIAL_RX,
                    "serial:COM1",
                    Direction::Rx,
                    Payload::Bytes(payload),
                )
                .with_metadata(serde_json::json!({ "port": "COM1" })),
            );
        }
        assert_eq!(panel.ingest_all_pending(), 4);

        let collect = |panel: &TerminalPanel, format: TerminalExportFormat| {
            let mut cursor = panel.begin_export_cursor();
            let mut actual = String::new();
            loop {
                let (chunk, done, _) = panel.export_cursor_chunk(&mut cursor, format, 1);
                actual.push_str(&chunk);
                if done {
                    break;
                }
            }
            actual
        };

        // 字面量表：期望字节是在未改动树上、旧快照 oracle 等价用例仍绿时，从活的
        // 分块游标路径捕获的（第 35 轮）。时间列由 `fmt_ts` 按本地时间生成，所以只有
        // 时间标签做插值——表头、引号双写转义、顺序、换行与 JSON 框架全是字面量。
        let ts1 = format!("[{}]", fmt_ts(1_000));
        let ts2 = format!("[{}]", fmt_ts(1_010));
        let ts3 = format!("[{}]", fmt_ts(1_020));
        let ts4 = format!("[{}]", fmt_ts(1_030));
        let expected_txt = "one\ntwo\nthree\nhello,\"world\"\n";
        let expected_csv = format!(
            "time,port,direction,text\n\
             \"{ts1}\",\"COM1\",\"RX\",\"one\"\n\
             \"{ts2}\",\"COM1\",\"RX\",\"two\"\n\
             \"{ts3}\",\"COM1\",\"RX\",\"three\"\n\
             \"{ts4}\",\"COM1\",\"RX\",\"hello,\"\"world\"\"\"\n"
        );
        let expected_json = format!(
            "[{{\"direction\":\"RX\",\"port\":\"COM1\",\"text\":\"one\",\"time\":\"{ts1}\"}},\
              {{\"direction\":\"RX\",\"port\":\"COM1\",\"text\":\"two\",\"time\":\"{ts2}\"}},\
              {{\"direction\":\"RX\",\"port\":\"COM1\",\"text\":\"three\",\"time\":\"{ts3}\"}},\
              {{\"direction\":\"RX\",\"port\":\"COM1\",\"text\":\"hello,\\\"world\\\"\",\"time\":\"{ts4}\"}}]"
        );

        assert_eq!(
            collect(&panel, TerminalExportFormat::Txt),
            expected_txt,
            "TXT 分块导出字节与字面量不一致"
        );
        assert_eq!(
            collect(&panel, TerminalExportFormat::Csv),
            expected_csv,
            "CSV 分块导出字节与字面量不一致"
        );
        assert_eq!(
            collect(&panel, TerminalExportFormat::Json),
            expected_json,
            "JSON 分块导出字节与字面量不一致"
        );

        // HEX 模式：内容列名/JSON 字段翻成 `hex`，逐字节的十六进制文本也钉死。
        panel.show_hex = true;
        let expected_hex_csv = format!(
            "time,port,direction,hex\n\
             \"{ts1}\",\"COM1\",\"RX\",\"6F 6E 65\"\n\
             \"{ts2}\",\"COM1\",\"RX\",\"74 77 6F\"\n\
             \"{ts3}\",\"COM1\",\"RX\",\"74 68 72 65 65\"\n\
             \"{ts4}\",\"COM1\",\"RX\",\"68 65 6C 6C 6F 2C 22 77 6F 72 6C 64 22\"\n"
        );
        let expected_hex_json = format!(
            "[{{\"direction\":\"RX\",\"hex\":\"6F 6E 65\",\"port\":\"COM1\",\"time\":\"{ts1}\"}},\
              {{\"direction\":\"RX\",\"hex\":\"74 77 6F\",\"port\":\"COM1\",\"time\":\"{ts2}\"}},\
              {{\"direction\":\"RX\",\"hex\":\"74 68 72 65 65\",\"port\":\"COM1\",\"time\":\"{ts3}\"}},\
              {{\"direction\":\"RX\",\"hex\":\"68 65 6C 6C 6F 2C 22 77 6F 72 6C 64 22\",\"port\":\"COM1\",\"time\":\"{ts4}\"}}]"
        );
        assert_eq!(
            collect(&panel, TerminalExportFormat::Csv),
            expected_hex_csv,
            "HEX 模式 CSV 分块导出字节与字面量不一致"
        );
        assert_eq!(
            collect(&panel, TerminalExportFormat::Json),
            expected_hex_json,
            "HEX 模式 JSON 分块导出字节与字面量不一致"
        );
        panel.show_hex = false;

        // 方向开关同样作用于导出：关掉 TX 后，后补的 TX 行不进导出字节——
        // 期望值与默认模式的 CSV 字面量逐字节相同。
        bus.publish(
            Event::new(
                serial_topics::SERIAL_TX,
                "serial:COM1",
                Direction::Tx,
                Payload::Bytes(b"hidden tx".to_vec()),
            )
            .with_metadata(serde_json::json!({ "port": "COM1" })),
        );
        assert_eq!(panel.ingest_all_pending(), 1);
        panel.show_tx = false;
        assert_eq!(
            collect(&panel, TerminalExportFormat::Csv),
            expected_csv,
            "TX 关闭时导出字节应与不含 TX 行的字面量一致"
        );

        // The cursor is a snapshot boundary: data received after export
        // starts must not be appended to an already-running download.
        let mut cursor = panel.begin_export_cursor();
        bus.publish(
            Event::new(
                serial_topics::SERIAL_RX,
                "serial:COM1",
                Direction::Rx,
                Payload::Bytes(b"future".to_vec()),
            )
            .with_metadata(serde_json::json!({ "port": "COM1" })),
        );
        assert_eq!(panel.ingest_all_pending(), 1);
        let mut rows = 0;
        loop {
            let (_, done, exported) =
                panel.export_cursor_chunk(&mut cursor, TerminalExportFormat::Txt, 1);
            rows += exported;
            if done {
                break;
            }
        }
        assert_eq!(rows, 4);
    }

    #[test]
    fn export_cursor_freezes_the_search_filter_at_start() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);
        for (index, text) in ["alpha", "beta"].into_iter().enumerate() {
            bus.publish(
                Event::with_timestamp(
                    1_000 + index as u64,
                    serial_topics::SERIAL_RX,
                    "serial:COM1",
                    Direction::Rx,
                    Payload::Bytes(format!("{text}\n").into_bytes()),
                )
                .with_metadata(serde_json::json!({ "port": "COM1" })),
            );
        }
        assert_eq!(panel.ingest_all_pending(), 2);

        panel.search.text = "alpha".to_owned();
        let mut cursor = panel.begin_export_cursor();
        // 用户在第一块之后改了搜索词；导出仍应只包含开始时的匹配。
        panel.search.text = "beta".to_owned();

        let mut text = String::new();
        loop {
            let (chunk, done, _) =
                panel.export_cursor_chunk(&mut cursor, TerminalExportFormat::Txt, 1);
            text.push_str(&chunk);
            if done {
                break;
            }
        }
        assert_eq!(text, "alpha");
    }

    /// 新逻辑：按 \n 拆分行，同包内不合并，跨包只合并未完成行。
    /// event1 "(2.0000" 不以 \n 结尾 → 未完成行
    /// event2 "0)...\n" 以 \n 结尾 → 完整行，合并到 event1 的未完成行
    /// event3 "next" 不以 \n 结尾 → 未完成行，上条已完整故不合并
    #[test]
    fn ingest_merges_newline_terminated_tail_into_unfinished_rx_entry() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);

        for event in [
            Event::with_timestamp(
                1_000,
                serial_topics::SERIAL_RX,
                "serial:COM6",
                Direction::Rx,
                Payload::Bytes(b"(2.0000".to_vec()),
            ),
            Event::with_timestamp(
                1_001,
                serial_topics::SERIAL_RX,
                "serial:COM6",
                Direction::Rx,
                Payload::Bytes(b"0)echo:busy: processing*26\n".to_vec()),
            ),
            Event::with_timestamp(
                1_002,
                serial_topics::SERIAL_RX,
                "serial:COM6",
                Direction::Rx,
                Payload::Bytes(b"next".to_vec()),
            ),
        ] {
            bus.publish(event);
        }

        assert_eq!(panel.ingest_all_pending(), 3);

        let items = port_items(&panel, "COM6");
        assert_eq!(items.len(), 2);
        assert_eq!(item_text(items[0]), "(2.00000)echo:busy: processing*26\n");
        assert_eq!(item_text(items[1]), "next");
        assert!(!items[0].is_live());
        assert!(items[1].is_live());
    }

    /// event1 包含内部 \n，拆为两行：第一行完整，第二行未完成。
    /// event2 以 \n 结尾，合并到 event1 的第二行。
    #[test]
    fn ingest_merges_tail_when_previous_chunk_contains_an_earlier_newline() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);

        for event in [
            Event::with_timestamp(
                1_000,
                serial_topics::SERIAL_RX,
                "serial:COM6",
                Direction::Rx,
                Payload::Bytes(b"(2.00000)X first home. completed.*77\n(2.00000".to_vec()),
            ),
            Event::with_timestamp(
                1_001,
                serial_topics::SERIAL_RX,
                "serial:COM6",
                Direction::Rx,
                Payload::Bytes(b")X home. timeout = 20*16\n".to_vec()),
            ),
        ] {
            bus.publish(event);
        }

        assert_eq!(panel.ingest_all_pending(), 2);

        let items = port_items(&panel, "COM6");
        // event1 产生一条 sealed 行和一个 LiveTail，event2 封存尾行。
        assert_eq!(items.len(), 2);
        assert_eq!(
            item_text(items[0]),
            "(2.00000)X first home. completed.*77\n"
        );
        assert_eq!(item_text(items[1]), "(2.00000)X home. timeout = 20*16\n");
    }

    /// event1 "abc\ndef" → 拆为 "abc"(完整) + "def"(未完成)
    /// event2 "ghi\n" → "ghi"(完整)，合并到 event1 的 "def"
    #[test]
    fn ingest_carries_trailing_data_after_newline_into_next_chunk() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);

        for event in [
            Event::with_timestamp(
                1_000,
                serial_topics::SERIAL_RX,
                "serial:COM7",
                Direction::Rx,
                Payload::Bytes(b"abc\ndef".to_vec()),
            ),
            Event::with_timestamp(
                1_001,
                serial_topics::SERIAL_RX,
                "serial:COM7",
                Direction::Rx,
                Payload::Bytes(b"ghi\n".to_vec()),
            ),
        ] {
            bus.publish(event);
        }

        assert_eq!(panel.ingest_all_pending(), 2);

        let items = port_items(&panel, "COM7");
        assert_eq!(items.len(), 2);
        assert_eq!(item_text(items[0]), "abc\n");
        assert_eq!(item_text(items[1]), "defghi\n");
    }

    /// event1 "abc\ndef" → "abc"(完整) + "def"(未完成)
    /// event2 "ghi" 不以 \n 结尾 → "ghi"(未完成)，合并到 event1 的 "def"
    #[test]
    fn ingest_holds_unterminated_tail_until_next_chunk_arrives() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);

        for event in [
            Event::with_timestamp(
                1_000,
                serial_topics::SERIAL_RX,
                "serial:COM8",
                Direction::Rx,
                Payload::Bytes(b"abc\ndef".to_vec()),
            ),
            Event::with_timestamp(
                1_001,
                serial_topics::SERIAL_RX,
                "serial:COM8",
                Direction::Rx,
                Payload::Bytes(b"ghi".to_vec()),
            ),
        ] {
            bus.publish(event);
        }

        assert_eq!(panel.ingest_all_pending(), 2);
        let items = port_items(&panel, "COM8");
        assert_eq!(items.len(), 2);
        assert_eq!(item_text(items[0]), "abc\n");
        assert_eq!(item_text(items[1]), "defghi");
    }

    #[test]
    fn visible_row_hides_only_the_final_line_ending() {
        let row = VisibleRow {
            id: 1,
            port: Some(Cow::Borrowed("COM6")),
            timestamp_label: Cow::Borrowed("[10:00:39.580]"),
            direction: Direction::Rx,
            raw_text: Cow::Borrowed("first\r\nsecond\r\n"),
            display_text: Cow::Borrowed("first\nsecond\n"),
            hex_text: Cow::Borrowed("66 69 72 73 74 0D 0A"),
            preview_text: Cow::Borrowed("first\nsecond\n"),
        };

        assert_eq!(visible_row_content(&row, false, false), "first\nsecond");
        // 原始模式：转义所有控制字符（\r, \n 等）
        assert_eq!(
            visible_row_content(&row, false, true),
            "first\\r\\nsecond\\r\\n"
        );
        assert_eq!(
            visible_row_content(&row, true, false),
            "66 69 72 73 74 0D 0A"
        );
        assert_eq!(row.raw_text, "first\r\nsecond\r\n");
    }

    #[test]
    fn terminal_layout_key_changes_when_layout_inputs_change() {
        let base = terminal_layout_key(false, false, 13.0, 240, 0);
        assert_ne!(base, terminal_layout_key(false, false, 13.0, 180, 0));
        assert_ne!(base, terminal_layout_key(true, false, 13.0, 240, 0));
        assert_ne!(base, terminal_layout_key(false, true, 13.0, 240, 0));
        assert_ne!(base, terminal_layout_key(false, false, 14.0, 240, 0));
    }

    #[test]
    fn table_widths_do_not_exceed_available_width_when_narrow() {
        let widths = terminal_table_widths(96.0, 220.0, true);

        assert_eq!(widths.label, 96.0);
        assert_eq!(widths.hex, 0.0);
        assert_eq!(widths.preview, 0.0);
        assert!(widths.label + widths.hex + widths.preview <= 96.0);

        let widths = terminal_table_widths(180.0, 120.0, true);
        assert!(widths.label + widths.hex + widths.preview <= 180.0);
        assert!(widths.preview <= 60.0);
    }

    #[test]
    fn entries_map_one_to_one_visible_rows() {
        let item = TerminalItem::Sealed(TerminalRecord {
            id: 1,
            first_event_id: 1,
            last_event_id: 1,
            first_timestamp_ms: 0,
            last_timestamp_ms: 0,
            port: "COM6".to_owned(),
            direction: Direction::Rx,
            bytes: b"(42.0000)ok*29\n".to_vec(),
            continuation: Continuation::Complete,
        });

        let row = VisibleRow::from_item(&item);

        assert_eq!(row.port.as_deref(), Some("COM6"));
        assert_eq!(row.raw_text, "(42.0000)ok*29\n");
    }

    /// 换行是展示边界，同一个 packet 内的多行也分别封存。
    #[test]
    fn multiline_text_splits_into_independent_entries() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);

        bus.publish(Event::with_timestamp(
            1_000,
            serial_topics::SERIAL_TX,
            "serial:COM2",
            Direction::Tx,
            Payload::Bytes(b"111\n111\n".to_vec()),
        ));

        assert_eq!(panel.ingest_all_pending(), 1);
        let items = port_items(&panel, "COM2");
        assert_eq!(items.len(), 2);
        assert_eq!(item_text(items[0]), "111\n");
        assert_eq!(item_text(items[1]), "111\n");
    }

    /// 发送 "1\n" → raw_text="1\n"（保留 \n 供原始模式转义）
    #[test]
    fn single_line_preserves_newline_in_raw_text() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);

        bus.publish(Event::with_timestamp(
            1_000,
            serial_topics::SERIAL_TX,
            "serial:COM2",
            Direction::Tx,
            Payload::Bytes(b"1\n".to_vec()),
        ));

        assert_eq!(panel.ingest_all_pending(), 1);
        let items = port_items(&panel, "COM2");
        assert_eq!(items.len(), 1);
        assert_eq!(item_text(items[0]), "1\n");
    }

    /// 两次快速发送也保持每个换行分段，不再使用 5ms merge 定义记录。
    #[test]
    fn rapid_send_merges_unfinished_lines() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);

        bus.publish(Event::with_timestamp(
            1_000,
            serial_topics::SERIAL_TX,
            "serial:COM2",
            Direction::Tx,
            Payload::Bytes(b"111\n111\n".to_vec()),
        ));
        bus.publish(Event::with_timestamp(
            1_003,
            serial_topics::SERIAL_TX,
            "serial:COM2",
            Direction::Tx,
            Payload::Bytes(b"111\n111\n".to_vec()),
        ));

        assert_eq!(panel.ingest_all_pending(), 2);
        let items = port_items(&panel, "COM2");
        assert_eq!(items.len(), 4);
        assert!(items.iter().all(|item| item_text(item) == "111\n"));
    }

    /// 周期发送（3ms × 3次）：每个换行分段保持独立。
    #[test]
    fn periodic_send_merges_only_first_line_per_event() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);

        for ts in [1_000u64, 1_003, 1_006] {
            bus.publish(Event::with_timestamp(
                ts,
                serial_topics::SERIAL_TX,
                "serial:COM2",
                Direction::Tx,
                Payload::Bytes(b"111\n111\n".to_vec()),
            ));
        }

        assert_eq!(panel.ingest_all_pending(), 3);
        let items = port_items(&panel, "COM2");
        assert_eq!(items.len(), 6);
        assert!(items.iter().all(|item| item_text(item) == "111\n"));
    }

    /// 发送三行完整文本：得到三条 sealed record。
    #[test]
    fn three_line_send_all_complete() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);

        bus.publish(Event::with_timestamp(
            1_000,
            serial_topics::SERIAL_TX,
            "serial:COM2",
            Direction::Tx,
            Payload::Bytes(b"111\n111\n111\n".to_vec()),
        ));

        assert_eq!(panel.ingest_all_pending(), 1);
        let items = port_items(&panel, "COM2");
        assert_eq!(items.len(), 3);
        assert!(items.iter().all(|item| item_text(item) == "111\n"));
    }

    /// 发送两条完整行和一个未完成的 LiveTail。
    #[test]
    fn three_line_send_last_incomplete() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);

        bus.publish(Event::with_timestamp(
            1_000,
            serial_topics::SERIAL_TX,
            "serial:COM2",
            Direction::Tx,
            Payload::Bytes(b"111\n111\n111".to_vec()),
        ));

        assert_eq!(panel.ingest_all_pending(), 1);
        let items = port_items(&panel, "COM2");
        assert_eq!(items.len(), 3);
        assert_eq!(item_text(items[0]), "111\n");
        assert_eq!(item_text(items[1]), "111\n");
        assert_eq!(item_text(items[2]), "111");
        assert!(items[2].is_live());
    }

    /// 搜索应该能过滤出包含关键字的 entry。
    #[test]
    fn search_finds_matching_entry() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);

        for (ts, data) in [(1_000u64, "1"), (2_000, "2"), (3_000, "3")] {
            bus.publish(Event::with_timestamp(
                ts,
                serial_topics::SERIAL_TX,
                "serial:COM2",
                Direction::Tx,
                Payload::Bytes(data.as_bytes().to_vec()),
            ));
        }

        assert_eq!(panel.ingest_all_pending(), 3);

        panel.search.text = "2".to_owned();
        let rows = panel.collect_visible_rows();
        assert_eq!(rows.len(), 1, "search '2' should match exactly 1 entry");
        assert_eq!(rows[0].raw_text, "2");

        panel.search.text = "3".to_owned();
        let rows = panel.collect_visible_rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].raw_text, "3");
    }

    #[test]
    fn view_index_updates_only_the_changed_live_tail_for_active_search() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);

        bus.publish(Event::with_timestamp(
            1_000,
            serial_topics::SERIAL_RX,
            "serial:COM9",
            Direction::Rx,
            Payload::Bytes(b"prefix".to_vec()),
        ));
        assert_eq!(panel.ingest_all_pending(), 1);

        panel.search.text = "target".to_owned();
        assert!(panel.collect_visible_rows().is_empty());

        bus.publish(Event::with_timestamp(
            1_001,
            serial_topics::SERIAL_RX,
            "serial:COM9",
            Direction::Rx,
            Payload::Bytes(b"target\n".to_vec()),
        ));
        assert_eq!(panel.ingest_all_pending(), 1);

        let rows = panel.collect_visible_rows();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].raw_text, "prefixtarget\n");
    }

    #[test]
    fn view_index_marks_tail_growth_as_append_only() {
        let bus = DataBus::new();
        let mut panel = TerminalPanel::new(&bus);

        for (timestamp, text) in [(1_000, b"first".as_slice()), (2_000, b"second".as_slice())] {
            bus.publish(Event::with_timestamp(
                timestamp,
                serial_topics::SERIAL_RX,
                "serial:COM10",
                Direction::Rx,
                Payload::Bytes(text.to_vec()),
            ));
            assert_eq!(panel.ingest_all_pending(), 1);
            let _ = panel.collect_visible_rows();
        }

        let update = panel
            .view_index
            .sync(&panel.store, panel.current_view_filter());
        assert!(!update.changed);

        bus.publish(Event::with_timestamp(
            3_000,
            serial_topics::SERIAL_RX,
            "serial:COM10",
            Direction::Rx,
            Payload::Bytes(b"third".to_vec()),
        ));
        assert_eq!(panel.ingest_all_pending(), 1);
        let update = panel
            .view_index
            .sync(&panel.store, panel.current_view_filter());
        assert!(update.changed);
        assert!(update.append_only);
    }
}
