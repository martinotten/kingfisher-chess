//! Selection, movement and UTF-16 offset methods for [`TextEditor`].

use std::ops::Range;

use super::edit_field::{TextEditor, clamp_range};
use super::read_positions::{
    clamp_offset, line_end, line_start, next_grapheme, next_word, previous_grapheme, previous_word,
    utf8_to_utf16, utf16_to_utf8, vertical_offset,
};

impl TextEditor {
    /// Selects a range clamped to char boundaries.
    pub fn select_range(&mut self, range: Range<usize>) {
        let range = clamp_range(&self.text, range);
        self.anchor = range.start;
        self.focus = range.end;
        self.marked = None;
    }

    /// Selects the whole text.
    pub fn select_all(&mut self) {
        self.anchor = 0;
        self.focus = self.text.len();
        self.marked = None;
    }

    /// Sets the anchor and focus offsets directly.
    pub fn set_selection(&mut self, anchor: usize, focus: usize) {
        self.anchor = clamp_offset(&self.text, anchor);
        self.focus = clamp_offset(&self.text, focus);
        self.marked = None;
    }

    fn move_to(&mut self, target: usize, extend: bool) {
        let target = clamp_offset(&self.text, target);
        self.focus = target;
        if !extend {
            self.anchor = target;
        }
    }

    /// Moves left by one grapheme or collapses to the selection start.
    pub fn move_left(&mut self, extend: bool) {
        let selection = self.selection();
        let target = if !extend && !selection.is_empty() {
            selection.start
        } else {
            previous_grapheme(&self.text, self.focus)
        };
        self.move_to(target, extend);
    }

    /// Moves right by one grapheme or collapses to the selection end.
    pub fn move_right(&mut self, extend: bool) {
        let selection = self.selection();
        let target = if !extend && !selection.is_empty() {
            selection.end
        } else {
            next_grapheme(&self.text, self.focus)
        };
        self.move_to(target, extend);
    }

    /// Moves left by one word or collapses to the selection start.
    pub fn move_word_left(&mut self, extend: bool) {
        let selection = self.selection();
        let target = if !extend && !selection.is_empty() {
            selection.start
        } else {
            previous_word(&self.text, self.focus)
        };
        self.move_to(target, extend);
    }

    /// Moves right by one word or collapses to the selection end.
    pub fn move_word_right(&mut self, extend: bool) {
        let selection = self.selection();
        let target = if !extend && !selection.is_empty() {
            selection.end
        } else {
            next_word(&self.text, self.focus)
        };
        self.move_to(target, extend);
    }

    /// Moves to the start of the current line.
    pub fn move_home(&mut self, extend: bool) {
        let target = line_start(&self.text, self.focus);
        self.move_to(target, extend);
    }

    /// Moves to the end of the current line.
    pub fn move_end(&mut self, extend: bool) {
        let target = line_end(&self.text, self.focus);
        self.move_to(target, extend);
    }

    /// Moves one line up or down.
    pub fn move_vertical(&mut self, up: bool, extend: bool) {
        let target = vertical_offset(&self.text, self.focus, up);
        self.move_to(target, extend);
    }

    /// Converts a UTF-8 byte offset to a UTF-16 code unit offset.
    pub fn to_utf16(&self, utf8: usize) -> usize {
        utf8_to_utf16(&self.text, utf8)
    }

    /// Converts a UTF-16 code unit offset to a UTF-8 byte offset.
    pub fn from_utf16(&self, utf16: usize) -> usize {
        utf16_to_utf8(&self.text, utf16)
    }

    /// Converts a byte range to a UTF-16 range.
    pub fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.to_utf16(range.start)..self.to_utf16(range.end)
    }

    /// Converts a UTF-16 range to a byte range.
    pub fn range_from_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.from_utf16(range.start)..self.from_utf16(range.end)
    }

    /// Returns the text in a UTF-16 range.
    pub fn text_for_utf16_range(&self, range: Range<usize>) -> String {
        let bytes = clamp_range(&self.text, self.range_from_utf16(&range));
        self.text.get(bytes).unwrap_or("").to_owned()
    }
}
