//! Receiver terminal state construction.

use super::*;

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
