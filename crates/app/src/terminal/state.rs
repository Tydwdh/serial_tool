//! 接收终端行模型与缓冲状态。

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::time::Instant;

use gpui::{Bounds, FocusHandle, FollowMode, ListState, Pixels};
use tool_core::Direction;

use crate::app::helpers::format_hex;
use crate::app::types::{TermFilter, TerminalMode, new_follow_list, sync_variable_list};
use crate::config;
use crate::terminal::hex_view::HexHoverTarget;
use crate::terminal::search::SearchQuery;
use crate::terminal::search_history::SearchHistory;
use crate::terminal::selection::{TerminalContextMenu, TerminalSelection};
use crate::terminal::text::TerminalTextSelection;

pub(crate) type HexColumnBoundsMap = Rc<RefCell<HashMap<u64, (Bounds<Pixels>, Bounds<Pixels>)>>>;

pub(crate) struct TermRow {
    pub(crate) id: u64,
    pub(crate) timestamp: String,
    pub(crate) port: String,
    pub(crate) direction: Direction,
    pub(crate) text: String,
    pub(crate) hex: String,
}

pub(crate) struct TerminalState {
    pub(crate) rows: VecDeque<TermRow>,
    pub(crate) visible: Vec<usize>,
    pub(crate) next_id: u64,
    pub(crate) filter: TermFilter,
    pub(crate) view_mode: TerminalMode,
    pub(crate) auto_follow: bool,
    pub(crate) follow_paused_by_scroll: bool,
    pub(crate) scroll: ListState,
    pub(crate) dirty_visible: bool,
    pub(crate) max_rows: usize,
    pub(crate) query: String,
    pub(crate) case_sensitive: bool,
    pub(crate) invalid_regex: bool,
    pub(crate) search_escape_seen: u64,
    pub(crate) search_up_seen: u64,
    pub(crate) search_down_seen: u64,
    pub(crate) search_history: SearchHistory,
    pub(crate) center_pending: Option<u64>,
    pub(crate) list_height: Rc<Cell<f32>>,
    pub(crate) list_width: Rc<Cell<f32>>,
    pub(crate) list_left: Rc<Cell<f32>>,
    pub(crate) list_top: Rc<Cell<f32>>,
    pub(crate) char_width: Rc<Cell<f32>>,
    pub(crate) row_bounds: Rc<RefCell<HashMap<u64, Bounds<Pixels>>>>,
    pub(crate) hex_col_bounds: HexColumnBoundsMap,
    pub(crate) hovered_hex: Option<HexHoverTarget>,
    pub(crate) selection: TerminalSelection,
    pub(crate) text_selection: TerminalTextSelection,
    pub(crate) ctx_menu: Option<TerminalContextMenu>,
    pub(crate) nav_highlight: Option<(u64, Instant)>,
    pub(crate) focus: Option<FocusHandle>,
    pub(crate) clear_armed_at: Option<Instant>,
    pub(crate) truncated_pending: bool,
    pub(crate) limit_episode_reported: bool,
}

impl Default for TerminalState {
    fn default() -> Self {
        Self {
            rows: VecDeque::new(),
            visible: Vec::new(),
            next_id: 1,
            filter: TermFilter::All,
            view_mode: TerminalMode::Text,
            auto_follow: true,
            follow_paused_by_scroll: false,
            scroll: new_follow_list(),
            dirty_visible: true,
            max_rows: config::DEFAULT_MAX_ENTRIES,
            query: String::new(),
            case_sensitive: false,
            invalid_regex: false,
            search_escape_seen: 0,
            search_up_seen: 0,
            search_down_seen: 0,
            search_history: Default::default(),
            center_pending: None,
            list_height: Rc::new(Cell::new(0.0)),
            list_width: Rc::new(Cell::new(0.0)),
            list_left: Rc::new(Cell::new(0.0)),
            list_top: Rc::new(Cell::new(0.0)),
            char_width: Rc::new(Cell::new(0.0)),
            row_bounds: Rc::new(RefCell::new(HashMap::new())),
            hex_col_bounds: Rc::new(RefCell::new(HashMap::new())),
            hovered_hex: None,
            selection: TerminalSelection::default(),
            text_selection: TerminalTextSelection::default(),
            ctx_menu: None,
            nav_highlight: None,
            focus: None,
            clear_armed_at: None,
            truncated_pending: false,
            limit_episode_reported: false,
        }
    }
}

impl TerminalState {
    pub(crate) fn push(&mut self, mut row: TermRow) -> u64 {
        row.id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let id = row.id;
        let mut removed = 0;
        while self.rows.len() >= self.max_rows.max(1) {
            self.rows.pop_front();
            removed += 1;
        }
        self.rows.push_back(row);
        self.note_trimmed(removed);
        self.dirty_visible = true;
        id
    }

    pub(crate) fn append_row(&mut self, id: u64, bytes: &[u8], ending: &str) -> bool {
        let Some(row) = self.rows.iter_mut().rev().find(|row| row.id == id) else {
            return false;
        };
        row.text.push_str(&String::from_utf8_lossy(bytes));
        row.text.push_str(ending);
        let mut combined = Vec::with_capacity(bytes.len() + ending.len());
        combined.extend_from_slice(bytes);
        combined.extend_from_slice(ending.as_bytes());
        let appended = format_hex(&combined);
        if !row.hex.is_empty() && !appended.is_empty() {
            row.hex.push(' ');
        }
        row.hex.push_str(&appended);
        self.dirty_visible = true;
        if let Some(position) = self
            .visible
            .iter()
            .position(|index| self.rows.get(*index).is_some_and(|row| row.id == id))
        {
            self.scroll.remeasure_items(position..position + 1);
        }
        true
    }

    fn note_trimmed(&mut self, removed: usize) {
        if removed > 0 && !self.limit_episode_reported {
            self.limit_episode_reported = true;
            self.truncated_pending = true;
        }
        if self.rows.len() < self.max_rows {
            self.limit_episode_reported = false;
        }
    }

    pub(crate) fn take_truncated(&mut self) -> bool {
        std::mem::take(&mut self.truncated_pending)
    }

    pub(crate) fn set_limits(&mut self, max_rows: usize) {
        if self.max_rows != max_rows {
            self.max_rows = max_rows.max(1);
            let mut removed = 0;
            while self.rows.len() > self.max_rows {
                self.rows.pop_front();
                removed += 1;
            }
            self.note_trimmed(removed);
            self.dirty_visible = true;
        }
    }

    pub(crate) fn set_query(&mut self, query: String) {
        if self.query != query {
            self.query = query;
            self.dirty_visible = true;
            self.center_pending = None;
            self.nav_highlight = None;
        }
    }

    pub(crate) fn rebuild_visible(&mut self) {
        if !self.dirty_visible {
            return;
        }
        let old_keys = self.selection.row_keys.clone();
        self.visible.clear();
        let query = SearchQuery::new(&self.query, self.case_sensitive);
        self.invalid_regex = query.used_invalid_regex_fallback();
        for (index, row) in self.rows.iter().enumerate() {
            if !self.filter.accepts(row.direction) {
                continue;
            }
            if !query.is_empty() && !query.matches(&row.text) && !query.matches(&row.hex) {
                continue;
            }
            self.visible.push(index);
        }
        let keys: Vec<u64> = self
            .visible
            .iter()
            .filter_map(|index| self.rows.get(*index).map(|row| row.id))
            .collect();
        sync_variable_list(&self.scroll, &old_keys, &keys, self.auto_follow);
        self.selection.sync_rows(keys.clone());
        self.text_selection.sync_rows(&keys);
        self.dirty_visible = false;
    }

    pub(crate) fn clear(&mut self) {
        self.rows.clear();
        self.scroll.reset(0);
        self.scroll.set_follow_mode(FollowMode::Tail);
        self.follow_paused_by_scroll = false;
        self.visible.clear();
        self.selection.clear();
        self.selection.sync_rows(Vec::new());
        self.text_selection.clear();
        self.row_bounds.borrow_mut().clear();
        self.hex_col_bounds.borrow_mut().clear();
        self.hovered_hex = None;
        self.ctx_menu = None;
        self.nav_highlight = None;
        self.truncated_pending = false;
        self.limit_episode_reported = false;
        self.auto_follow = true;
        self.follow_paused_by_scroll = false;
        self.center_pending = None;
        self.clear_armed_at = None;
        self.dirty_visible = false;
    }
}
