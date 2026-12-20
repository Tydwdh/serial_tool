//! Undo/redo history for `TextInput`, kept independent from GPUI for tests.

use std::collections::VecDeque;
use std::ops::Range;

const MAX_HISTORY_ENTRIES: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TextSnapshot {
    pub(super) content: String,
    pub(super) selected_range: Range<usize>,
    pub(super) selection_reversed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EditKind {
    Insert,
    DeleteBackward,
    DeleteForward,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CoalesceKind {
    Insert,
    DeleteBackward,
    DeleteForward,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LastEdit {
    kind: CoalesceKind,
    boundary: usize,
}

#[derive(Debug, Default)]
pub(super) struct EditHistory {
    undo: VecDeque<TextSnapshot>,
    redo: Vec<TextSnapshot>,
    last_edit: Option<LastEdit>,
}

impl EditHistory {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.last_edit = None;
    }

    pub(super) fn break_coalescing(&mut self) {
        self.last_edit = None;
    }

    /// Record the state before an edit. Consecutive typed characters and adjacent
    /// backspaces/forward-deletes fold into one undo step until another action or
    /// whitespace breaks the run.
    pub(super) fn record(
        &mut self,
        before: TextSnapshot,
        kind: EditKind,
        range: &Range<usize>,
        new_text: &str,
    ) {
        let coalesce = self.should_coalesce(kind, range, new_text);
        self.redo.clear();
        self.last_edit = self.next_last_edit(kind, range, new_text);
        if !coalesce && !self.undo.back().is_some_and(|top| top == &before) {
            self.undo.push_back(before);
            if self.undo.len() > MAX_HISTORY_ENTRIES {
                self.undo.pop_front();
            }
        }
    }

    pub(super) fn undo(&mut self, current: TextSnapshot) -> Option<TextSnapshot> {
        let previous = self.undo.pop_back()?;
        self.redo.push(current);
        if self.redo.len() > MAX_HISTORY_ENTRIES {
            self.redo.remove(0);
        }
        self.last_edit = None;
        Some(previous)
    }

    pub(super) fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub(super) fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub(super) fn redo(&mut self, current: TextSnapshot) -> Option<TextSnapshot> {
        let next = self.redo.pop()?;
        self.undo.push_back(current);
        if self.undo.len() > MAX_HISTORY_ENTRIES {
            self.undo.pop_front();
        }
        self.last_edit = None;
        Some(next)
    }

    fn should_coalesce(&self, kind: EditKind, range: &Range<usize>, new_text: &str) -> bool {
        match kind {
            EditKind::Insert => {
                range.is_empty()
                    && !new_text.is_empty()
                    && !contains_whitespace(new_text)
                    && matches!(
                        self.last_edit,
                        Some(LastEdit {
                            kind: CoalesceKind::Insert,
                            boundary,
                        }) if boundary == range.start
                    )
            }
            EditKind::DeleteBackward => matches!(
                self.last_edit,
                Some(LastEdit {
                    kind: CoalesceKind::DeleteBackward,
                    boundary,
                }) if boundary == range.end
            ),
            EditKind::DeleteForward => matches!(
                self.last_edit,
                Some(LastEdit {
                    kind: CoalesceKind::DeleteForward,
                    boundary,
                }) if boundary == range.end
            ),
            EditKind::Other => false,
        }
    }

    fn next_last_edit(
        &self,
        kind: EditKind,
        range: &Range<usize>,
        new_text: &str,
    ) -> Option<LastEdit> {
        match kind {
            EditKind::Insert => {
                if range.is_empty() && !new_text.is_empty() && !contains_whitespace(new_text) {
                    Some(LastEdit {
                        kind: CoalesceKind::Insert,
                        boundary: range.start + new_text.len(),
                    })
                } else {
                    None
                }
            }
            EditKind::DeleteBackward => Some(LastEdit {
                kind: CoalesceKind::DeleteBackward,
                boundary: range.start,
            }),
            EditKind::DeleteForward => Some(LastEdit {
                kind: CoalesceKind::DeleteForward,
                boundary: range.end,
            }),
            EditKind::Other => None,
        }
    }
}

fn contains_whitespace(text: &str) -> bool {
    text.chars().any(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot(content: &str, cursor: usize) -> TextSnapshot {
        TextSnapshot {
            content: content.to_owned(),
            selected_range: cursor..cursor,
            selection_reversed: false,
        }
    }

    #[test]
    fn undo_and_redo_restore_content_and_selection() {
        let mut history = EditHistory::new();
        let before = TextSnapshot {
            content: "ab".to_owned(),
            selected_range: 1..2,
            selection_reversed: true,
        };
        history.record(before.clone(), EditKind::Other, &(1..2), "x");
        let after = snapshot("ax", 2);
        assert_eq!(history.undo(after.clone()), Some(before.clone()));
        assert_eq!(history.undo(after.clone()), None);
        assert_eq!(history.redo(before.clone()), Some(after.clone()));
        assert_eq!(history.redo(after.clone()), None);
        assert_eq!(history.undo(after), Some(before));
    }

    #[test]
    fn contiguous_insertions_coalesce_and_whitespace_splits_them() {
        let mut history = EditHistory::new();
        history.record(snapshot("", 0), EditKind::Insert, &(0..0), "a");
        history.record(snapshot("a", 1), EditKind::Insert, &(1..1), "b");
        history.record(snapshot("ab", 2), EditKind::Insert, &(2..2), " ");
        history.record(snapshot("ab ", 3), EditKind::Insert, &(3..3), "c");
        history.record(snapshot("ab c", 4), EditKind::Insert, &(4..4), "d");
        assert_eq!(history.undo(snapshot("ab cd", 5)), Some(snapshot("ab ", 3)));
        assert_eq!(history.undo(snapshot("ab ", 3)), Some(snapshot("ab", 2)));
        assert_eq!(history.undo(snapshot("ab", 2)), Some(snapshot("", 0)));
    }

    #[test]
    fn typing_undoes_as_one_run() {
        let mut history = EditHistory::new();
        history.record(snapshot("", 0), EditKind::Insert, &(0..0), "h");
        history.record(snapshot("h", 1), EditKind::Insert, &(1..1), "i");
        history.record(snapshot("hi", 2), EditKind::Insert, &(2..2), "!");
        assert_eq!(history.undo(snapshot("hi!", 3)), Some(snapshot("", 0)));
    }

    #[test]
    fn contiguous_backspaces_and_forward_deletes_coalesce() {
        let mut history = EditHistory::new();
        history.record(snapshot("abc", 3), EditKind::DeleteBackward, &(2..3), "");
        history.record(snapshot("ab", 2), EditKind::DeleteBackward, &(1..2), "");
        assert_eq!(history.undo(snapshot("a", 1)), Some(snapshot("abc", 3)));

        let mut history = EditHistory::new();
        history.record(snapshot("abc", 0), EditKind::DeleteForward, &(0..1), "");
        history.record(snapshot("bc", 0), EditKind::DeleteForward, &(0..1), "");
        assert_eq!(history.undo(snapshot("c", 0)), Some(snapshot("abc", 0)));
    }

    #[test]
    fn new_edit_after_undo_clears_redo() {
        let mut history = EditHistory::new();
        history.record(snapshot("", 0), EditKind::Insert, &(0..0), "a");
        assert_eq!(history.undo(snapshot("a", 1)), Some(snapshot("", 0)));
        history.record(snapshot("", 0), EditKind::Insert, &(0..0), "b");
        assert_eq!(history.redo(snapshot("b", 1)), None);
        assert_eq!(history.undo(snapshot("b", 1)), Some(snapshot("", 0)));
    }

    #[test]
    fn selection_replacement_is_its_own_step() {
        let mut history = EditHistory::new();
        let before = TextSnapshot {
            content: "abc".to_owned(),
            selected_range: 0..3,
            selection_reversed: false,
        };
        history.record(before.clone(), EditKind::Other, &(0..3), "x");
        assert_eq!(history.undo(snapshot("x", 1)), Some(before));
    }

    #[test]
    fn break_coalescing_starts_a_new_undo_group() {
        let mut history = EditHistory::new();
        history.record(snapshot("", 0), EditKind::Insert, &(0..0), "a");
        history.break_coalescing();
        history.record(snapshot("a", 1), EditKind::Insert, &(1..1), "b");
        assert_eq!(history.undo(snapshot("ab", 2)), Some(snapshot("a", 1)));
        assert_eq!(history.undo(snapshot("a", 1)), Some(snapshot("", 0)));
    }
}
