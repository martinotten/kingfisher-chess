//! Plain text editing state with grapheme-aware editing and undo history.

use std::ops::Range;

use super::read_positions::{
    clamp_offset, grapheme_count, next_grapheme, previous_grapheme, sanitize_insert,
    truncate_graphemes,
};

const MAX_UNDO: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Snapshot {
    pub(super) text: String,
    pub(super) anchor: usize,
    pub(super) focus: usize,
}

/// The plain editing state behind a single- or multi-line text field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEditor {
    pub(super) text: String,
    pub(super) anchor: usize,
    pub(super) focus: usize,
    pub(super) marked: Option<Range<usize>>,
    pub(super) multiline: bool,
    pub(super) max_length: Option<usize>,
    pub(super) disabled: bool,
    pub(super) undo_stack: Vec<Snapshot>,
    pub(super) redo_stack: Vec<Snapshot>,
}

pub(super) fn clamp_range(text: &str, range: Range<usize>) -> Range<usize> {
    let first = clamp_offset(text, range.start);
    let second = clamp_offset(text, range.end);
    if first <= second {
        first..second
    } else {
        second..first
    }
}

fn splice(text: &str, range: &Range<usize>, insertion: &str) -> String {
    let mut result = String::with_capacity(text.len() + insertion.len());
    result.push_str(text.get(..range.start).unwrap_or(""));
    result.push_str(insertion);
    result.push_str(text.get(range.end..).unwrap_or(""));
    result
}

fn normalize_range(first: usize, second: usize) -> Range<usize> {
    if first <= second {
        first..second
    } else {
        second..first
    }
}

impl TextEditor {
    /// Creates an empty editor; `multiline` allows line breaks.
    pub fn new(multiline: bool) -> Self {
        Self {
            text: String::new(),
            anchor: 0,
            focus: 0,
            marked: None,
            multiline,
            max_length: None,
            disabled: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
        }
    }

    /// Sets a maximum grapheme count, truncating existing text if needed.
    pub fn with_max_length(mut self, max: usize) -> Self {
        self.set_max_length(Some(max));
        self
    }

    /// Marks the editor disabled without changing its text.
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Sets a maximum grapheme count, truncating and clearing history.
    pub fn set_max_length(&mut self, max: Option<usize>) {
        self.max_length = max;
        if let Some(limit) = max {
            self.text = truncate_graphemes(&self.text, limit);
        }
        self.anchor = clamp_offset(&self.text, self.anchor);
        self.focus = clamp_offset(&self.text, self.focus);
        self.marked = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    /// The current maximum grapheme count.
    pub fn max_length(&self) -> Option<usize> {
        self.max_length
    }

    /// Enables or disables editing.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
    }

    /// Whether editing is disabled.
    pub fn is_disabled(&self) -> bool {
        self.disabled
    }

    /// Whether line breaks are accepted.
    pub fn is_multiline(&self) -> bool {
        self.multiline
    }

    /// The current text.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Replaces the text without recording undo history.
    pub fn set_text(&mut self, text: &str) {
        let sanitized = sanitize_insert(text, self.multiline);
        self.text = match self.max_length {
            Some(limit) => truncate_graphemes(&sanitized, limit),
            None => sanitized,
        };
        let end = self.text.len();
        self.anchor = end;
        self.focus = end;
        self.marked = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
    }

    /// The ordered selection byte range.
    pub fn selection(&self) -> Range<usize> {
        normalize_range(self.anchor, self.focus)
    }

    /// Whether the focus end is before the anchor end.
    pub fn selection_reversed(&self) -> bool {
        self.focus < self.anchor
    }

    /// The active cursor byte offset.
    pub fn cursor(&self) -> usize {
        self.focus
    }

    /// Moves the focus offset, keeping or moving the anchor.
    pub fn select_to(&mut self, offset: usize, extend: bool) {
        let offset = clamp_offset(&self.text, offset);
        self.focus = offset;
        if !extend {
            self.anchor = offset;
        }
        self.marked = None;
    }

    fn selected_text(&self) -> String {
        self.text.get(self.selection()).unwrap_or("").to_owned()
    }

    pub(super) fn prepare_insertion(&self, range: &Range<usize>, raw: &str) -> Option<String> {
        if raw.is_empty() {
            return (!range.is_empty()).then(String::new);
        }
        let sanitized = sanitize_insert(raw, self.multiline);
        if sanitized.is_empty() {
            return None;
        }
        let Some(limit) = self.max_length else {
            return Some(sanitized);
        };
        let before = self.text.get(..range.start).unwrap_or("");
        let after = self.text.get(range.end..).unwrap_or("");
        let outside = grapheme_count(before) + grapheme_count(after);
        let available = limit.saturating_sub(outside);
        if available == 0 {
            return None;
        }
        Some(truncate_graphemes(&sanitized, available))
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            text: self.text.clone(),
            anchor: self.anchor,
            focus: self.focus,
        }
    }

    pub(super) fn push_undo(&mut self) {
        self.undo_stack.push(self.snapshot());
        if self.undo_stack.len() > MAX_UNDO {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.text = snapshot.text;
        self.anchor = clamp_offset(&self.text, snapshot.anchor);
        self.focus = clamp_offset(&self.text, snapshot.focus);
        self.marked = None;
    }

    pub(super) fn apply_replace(&mut self, range: Range<usize>, raw: &str) -> bool {
        if self.disabled {
            return false;
        }
        let range = clamp_range(&self.text, range);
        let Some(insertion) = self.prepare_insertion(&range, raw) else {
            return false;
        };
        self.push_undo();
        self.text = splice(&self.text, &range, &insertion);
        let cursor = range.start + insertion.len();
        self.anchor = cursor;
        self.focus = cursor;
        self.marked = None;
        true
    }

    /// Replaces a byte range with sanitized, length-limited text.
    pub fn replace_range(&mut self, range: Range<usize>, text: &str) -> bool {
        self.apply_replace(range, text)
    }

    /// Inserts text at the current selection.
    pub fn insert(&mut self, text: &str) -> bool {
        let range = self.selection();
        self.apply_replace(range, text)
    }

    /// Pasting behaves like inserting sanitized text.
    pub fn paste(&mut self, text: &str) -> bool {
        self.insert(text)
    }

    /// Deletes the selection or the previous grapheme.
    pub fn backspace(&mut self) -> bool {
        if self.disabled {
            return false;
        }
        let selection = self.selection();
        if !selection.is_empty() {
            return self.apply_replace(selection, "");
        }
        let cursor = clamp_offset(&self.text, self.focus);
        if cursor == 0 {
            return false;
        }
        let start = previous_grapheme(&self.text, cursor);
        self.apply_replace(start..cursor, "")
    }

    /// Deletes the selection or the next grapheme.
    pub fn delete(&mut self) -> bool {
        if self.disabled {
            return false;
        }
        let selection = self.selection();
        if !selection.is_empty() {
            return self.apply_replace(selection, "");
        }
        let cursor = clamp_offset(&self.text, self.focus);
        let end = next_grapheme(&self.text, cursor);
        if end == cursor {
            return false;
        }
        self.apply_replace(cursor..end, "")
    }

    /// Copies the selected text without removing it.
    pub fn copy(&self) -> Option<String> {
        let selection = self.selection();
        if selection.is_empty() {
            return None;
        }
        Some(self.selected_text())
    }

    /// Removes and returns the selected text.
    pub fn cut(&mut self) -> Option<String> {
        if self.disabled {
            return None;
        }
        let selection = self.selection();
        if selection.is_empty() {
            return None;
        }
        let text = self.selected_text();
        self.apply_replace(selection, "");
        Some(text)
    }

    /// Whether an undo step is available.
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Whether a redo step is available.
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Restores the previous text and selection.
    pub fn undo(&mut self) -> bool {
        if self.disabled {
            return false;
        }
        let Some(snapshot) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(self.snapshot());
        self.restore(snapshot);
        true
    }

    /// Reapplies the last undone edit.
    pub fn redo(&mut self) -> bool {
        if self.disabled {
            return false;
        }
        let Some(snapshot) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(self.snapshot());
        self.restore(snapshot);
        true
    }
}
