use std::time::{Duration, Instant};

const MAX_SEARCH_HISTORY: usize = 32;
const SEARCH_HISTORY_SETTLE: Duration = Duration::from_millis(650);

#[derive(Default)]
pub(crate) struct SearchHistory {
    entries: Vec<String>,
    cursor: Option<usize>,
    draft: Option<String>,
    pending: String,
    pending_since: Option<Instant>,
    seen_submit: u64,
}

impl SearchHistory {
    pub(crate) fn observe(&mut self, query: &str, submit_count: u64, now: Instant) {
        if submit_count != self.seen_submit {
            self.seen_submit = submit_count;
            self.commit(query);
            return;
        }
        if let Some(index) = self.cursor {
            if self.entries.get(index).is_some_and(|entry| entry == query) {
                return;
            }
            self.cursor = None;
            self.draft = None;
        }
        if query.trim().is_empty() {
            self.pending.clear();
            self.pending_since = None;
            return;
        }
        if self.pending != query {
            self.pending.clear();
            self.pending.push_str(query);
            self.pending_since = Some(now);
            return;
        }
        if self
            .pending_since
            .is_some_and(|since| now.duration_since(since) >= SEARCH_HISTORY_SETTLE)
        {
            self.commit(query);
        }
    }

    fn commit(&mut self, query: &str) {
        self.cursor = None;
        self.draft = None;
        self.pending.clear();
        self.pending_since = None;
        if query.trim().is_empty() || self.entries.last().is_some_and(|entry| entry == query) {
            return;
        }
        if self.entries.len() >= MAX_SEARCH_HISTORY {
            self.entries.remove(0);
        }
        self.entries.push(query.to_owned());
    }

    pub(crate) fn step(&mut self, current: &str, direction: i32) -> Option<String> {
        if self.entries.is_empty() || direction == 0 {
            return None;
        }
        if direction < 0 {
            let next = match self.cursor {
                None if self.entries.last().is_some_and(|entry| entry == current) => {
                    if self.entries.len() < 2 {
                        return None;
                    }
                    self.entries.len() - 2
                }
                None => self.entries.len() - 1,
                Some(index) => index.saturating_sub(1),
            };
            if self.cursor.is_none() {
                self.draft = Some(current.to_owned());
            }
            self.cursor = Some(next);
            return self.entries.get(next).cloned();
        }
        let index = self.cursor?;
        if index + 1 < self.entries.len() {
            self.cursor = Some(index + 1);
            return self.entries.get(index + 1).cloned();
        }
        self.cursor = None;
        Some(self.draft.take().unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_history_steps_older_newer_and_restores_draft() {
        let mut history = SearchHistory::default();
        history.commit("row 0");
        history.commit("row 5");
        assert_eq!(history.step("draft", -1).as_deref(), Some("row 5"));
        assert_eq!(history.step("row 5", -1).as_deref(), Some("row 0"));
        assert_eq!(history.step("row 0", -1).as_deref(), Some("row 0"));
        assert_eq!(history.step("row 0", 1).as_deref(), Some("row 5"));
        assert_eq!(history.step("row 5", 1).as_deref(), Some("draft"));
        assert_eq!(history.step("draft", 1), None);
    }

    #[test]
    fn search_history_commits_on_submit_and_debounce_without_duplicates() {
        let mut history = SearchHistory::default();
        let now = Instant::now();
        history.observe("row", 0, now);
        assert_eq!(history.step("row", -1), None);
        history.observe("row", 0, now + Duration::from_millis(700));
        assert_eq!(history.step("row", -1), None);
        history.observe("row 1", 1, now);
        assert_eq!(history.step("row 1", -1).as_deref(), Some("row"));
        assert_eq!(history.step("row", 1).as_deref(), Some("row 1"));
    }
}
