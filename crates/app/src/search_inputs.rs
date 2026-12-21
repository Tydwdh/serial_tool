//! Polling search inputs for query, Escape, and Up/Down match navigation.

use super::*;

fn navigation_steps(up: u64, down: u64, seen_up: &mut u64, seen_down: &mut u64) -> i32 {
    let mut steps: i32 = 0;
    if up != *seen_up {
        *seen_up = up;
        steps -= 1;
    }
    if down != *seen_down {
        *seen_down = down;
        steps += 1;
    }
    steps.signum()
}

impl Showcase {
    pub(crate) fn sync_search_inputs(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = self.sync_terminal_search_input(cx);
        changed |= self.sync_log_search_input(cx);
        changed |= self.sync_sender_history_escape(cx);
        changed
    }

    fn sync_terminal_search_input(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        let escape = self.term_search.read(cx).escape_count();
        if escape != self.terminal.search_escape_seen {
            self.terminal.search_escape_seen = escape;
            if !self.terminal.query.is_empty() {
                self.terminal.query.clear();
                self.terminal.invalid_regex = false;
                self.terminal.dirty_visible = true;
                changed = true;
            }
            self.term_search
                .update(cx, |input, cx| input.set_text_silent("", cx));
        }
        let query = self.term_search.read(cx).value().to_owned();
        if query != self.terminal.query {
            self.terminal.set_query(query);
            self.terminal.clear_armed_at = None;
            self.terminal.text_selection.clear();
            changed = true;
        }
        let steps = navigation_steps(
            self.term_search.read(cx).history_up_count(),
            self.term_search.read(cx).history_down_count(),
            &mut self.terminal.search_up_seen,
            &mut self.terminal.search_down_seen,
        );
        if steps != 0 {
            self.terminal_step_search_match(steps, cx);
            changed = true;
        }
        changed
    }

    fn sync_log_search_input(&mut self, cx: &mut Context<Self>) -> bool {
        let mut changed = false;
        let escape = self.log_search.read(cx).escape_count();
        if escape != self.logs.search_escape_seen {
            self.logs.search_escape_seen = escape;
            if !self.logs.query.is_empty() {
                self.logs.query.clear();
                self.logs.invalid_regex = false;
                self.logs.dirty_visible = true;
                changed = true;
            }
            self.log_search
                .update(cx, |input, cx| input.set_text_silent("", cx));
        }
        let query = self.log_search.read(cx).value().to_owned();
        if query != self.logs.query {
            self.logs.set_query(query);
            self.logs.clear_armed_at = None;
            self.log_export_menu = false;
            self.logs.source_menu = false;
            changed = true;
        }
        let steps = navigation_steps(
            self.log_search.read(cx).history_up_count(),
            self.log_search.read(cx).history_down_count(),
            &mut self.logs.search_up_seen,
            &mut self.logs.search_down_seen,
        );
        if steps != 0 {
            self.logs_step_search_match(steps, cx);
            changed = true;
        }
        changed
    }

    fn sync_sender_history_escape(&mut self, cx: &mut Context<Self>) -> bool {
        let escape = self.sender_history_search.read(cx).escape_count();
        if escape == self.sender.search_escape_seen {
            return false;
        }
        self.sender.search_escape_seen = escape;
        if self.sender.show_history {
            self.close_sender_history(cx);
            true
        } else {
            false
        }
    }
}
