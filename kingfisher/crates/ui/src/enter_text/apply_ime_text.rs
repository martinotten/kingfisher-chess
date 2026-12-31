//! UTF-16 range replacement and IME marking for [`TextEditor`].

use std::ops::Range;

use super::edit_field::{TextEditor, clamp_range};
use super::read_positions::{clamp_offset, utf16_to_utf8};

impl TextEditor {
    /// The marked composition range in bytes.
    pub fn marked_range(&self) -> Option<Range<usize>> {
        self.marked.clone()
    }

    fn target_range(&self, range_utf16: Option<Range<usize>>) -> Range<usize> {
        if let Some(range) = range_utf16 {
            self.range_from_utf16(&range)
        } else if let Some(marked) = self.marked.clone() {
            marked
        } else {
            self.selection()
        }
    }

    /// Replaces a UTF-16 range or the marked/selection range.
    pub fn replace_utf16_range(&mut self, range_utf16: Option<Range<usize>>, text: &str) -> bool {
        let range = self.target_range(range_utf16);
        self.apply_replace(range, text)
    }

    /// Replaces or marks IME composition text using UTF-16 offsets.
    pub fn replace_and_mark_utf16(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_utf16: Option<Range<usize>>,
    ) -> bool {
        if self.disabled {
            return false;
        }
        let range = clamp_range(&self.text, self.target_range(range_utf16));
        let Some(insertion) = self.prepare_insertion(&range, new_text) else {
            return false;
        };
        self.push_undo();
        let mut new_text_value = String::with_capacity(self.text.len() + insertion.len());
        new_text_value.push_str(self.text.get(..range.start).unwrap_or(""));
        new_text_value.push_str(&insertion);
        new_text_value.push_str(self.text.get(range.end..).unwrap_or(""));
        self.text = new_text_value;
        let start = range.start;
        let end = start + insertion.len();
        self.marked = if insertion.is_empty() {
            None
        } else {
            Some(start..end)
        };
        let selection = match new_selected_utf16 {
            Some(selected) => {
                let first = start + utf16_to_utf8(&insertion, selected.start).min(insertion.len());
                let second = start + utf16_to_utf8(&insertion, selected.end).min(insertion.len());
                if first <= second {
                    first..second
                } else {
                    second..first
                }
            }
            None => end..end,
        };
        self.anchor = clamp_offset(&self.text, selection.start);
        self.focus = clamp_offset(&self.text, selection.end);
        true
    }

    /// Clears the marked composition range.
    pub fn unmark(&mut self) {
        self.marked = None;
    }
}
