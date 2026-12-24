//! 日志面板行模型与缓冲状态。

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::rc::Rc;
use std::time::Instant;

use gpui::{Bounds, FocusHandle, FollowMode, ListState, Pixels};
use tool_core::LogLevel;

use crate::app::types::{LogFilter, new_follow_list, sync_variable_list};
use crate::config;
use crate::logs::menu::LogContextMenu;
use crate::terminal::search::SearchQuery;
use crate::terminal::search_history::SearchHistory;
use crate::terminal::selection::TerminalSelection;
use crate::terminal::text::TerminalTextSelection;

pub(crate) struct LogRow {
    pub(crate) id: u64,
    pub(crate) timestamp: String,
    pub(crate) level: LogLevel,
    pub(crate) source: String,
    pub(crate) message: String,
}

pub(crate) struct LogState {
    pub(crate) rows: VecDeque<LogRow>,
    pub(crate) visible: Vec<usize>,
    pub(crate) next_id: u64,
    pub(crate) filter: LogFilter,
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
    pub(crate) source_filter: Option<String>,
    pub(crate) source_menu: bool,
    pub(crate) source_menu_names: Vec<String>,
    pub(crate) nav_highlight: Option<(u64, Instant)>,
    pub(crate) list_height: Rc<Cell<f32>>,
    pub(crate) list_width: Rc<Cell<f32>>,
    pub(crate) list_top: Rc<Cell<f32>>,
    pub(crate) clear_armed_at: Option<Instant>,
    pub(crate) row_bounds: Rc<RefCell<HashMap<u64, Bounds<Pixels>>>>,
    pub(crate) selection: TerminalSelection,
    pub(crate) message_selection: TerminalTextSelection,
    pub(crate) focus: Option<FocusHandle>,
    pub(crate) ctx_menu: Option<LogContextMenu>,
    pub(crate) truncated_pending: bool,
    pub(crate) limit_episode_reported: bool,
}

impl Default for LogState {
    fn default() -> Self {
        Self {
            rows: VecDeque::new(),
            visible: Vec::new(),
            next_id: 1,
            filter: LogFilter::Info,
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
            source_filter: None,
            source_menu: false,
            source_menu_names: Vec::new(),
            nav_highlight: None,
            list_height: Rc::new(Cell::new(0.0)),
            list_width: Rc::new(Cell::new(0.0)),
            list_top: Rc::new(Cell::new(0.0)),
            clear_armed_at: None,
            row_bounds: Rc::new(RefCell::new(HashMap::new())),
            selection: TerminalSelection::default(),
            message_selection: TerminalTextSelection::default(),
            focus: None,
            ctx_menu: None,
            truncated_pending: false,
            limit_episode_reported: false,
        }
    }
}

impl LogState {
    pub(crate) fn push(&mut self, mut row: LogRow) -> bool {
        row.id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let mut removed = 0;
        while self.rows.len() >= self.max_rows.max(1) {
            self.rows.pop_front();
            removed += 1;
        }
        self.rows.push_back(row);
        self.note_trimmed(removed);
        self.dirty_visible = true;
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

    pub(crate) fn source_names(&self) -> Vec<String> {
        let mut names: Vec<String> = self.rows.iter().map(|row| row.source.clone()).collect();
        names.sort_unstable();
        names.dedup();
        names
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
            if !self.filter.accepts(row.level) {
                continue;
            }
            if self
                .source_filter
                .as_deref()
                .is_some_and(|source| row.source != source)
            {
                continue;
            }
            if !query.is_empty()
                && !query.matches(&row.message)
                && !query.matches(&row.source)
                && !query.matches(&row.timestamp)
            {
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
        self.message_selection.sync_rows(&keys);
        self.selection.sync_rows(keys);
        self.dirty_visible = false;
    }

    pub(crate) fn clear(&mut self) {
        self.scroll.reset(0);
        self.scroll.set_follow_mode(FollowMode::Tail);
        self.rows.clear();
        self.visible.clear();
        self.selection.clear();
        self.message_selection.clear();
        self.row_bounds.borrow_mut().clear();
        self.selection.sync_rows(Vec::new());
        self.nav_highlight = None;
        self.ctx_menu = None;
        self.truncated_pending = false;
        self.limit_episode_reported = false;
        self.auto_follow = true;
        self.follow_paused_by_scroll = false;
        self.center_pending = None;
        self.clear_armed_at = None;
        self.dirty_visible = false;
    }
}
