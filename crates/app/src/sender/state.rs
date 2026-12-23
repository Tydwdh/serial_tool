//! 底部发送器运行状态。

use std::time::Instant;

use gpui::Entity;
use tool_core::LineEnding;
use tool_ui::TextInput;

pub(crate) struct SenderState {
    pub(crate) input: Entity<TextInput>,
    pub(crate) hex_mode: bool,
    pub(crate) hex_strict: bool,
    pub(crate) line_ending: LineEnding,
    pub(crate) periodic_enabled: bool,
    pub(crate) periodic_count: u64,
    pub(crate) periodic_next: Option<Instant>,
    pub(crate) show_history: bool,
    pub(crate) last_submit_count: u64,
    pub(crate) last_input: String,
    pub(crate) history_index: Option<usize>,
    pub(crate) history_saved_input: String,
    pub(crate) history_recalled_text: Option<String>,
    pub(crate) seen_history_up: u64,
    pub(crate) seen_history_down: u64,
    pub(crate) search_escape_seen: u64,
}
