//! EntityInputHandler implementation wiring IME requests to the editor.

use std::ops::Range;

use gpui::{Bounds, Context, EntityInputHandler, Pixels, Point, UTF16Selection, Window, point};

use super::read_positions::clamp_offset;
use super::render_text_input::TextInputView;

impl EntityInputHandler for TextInputView {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        adjusted_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.editor.range_from_utf16(&range_utf16);
        adjusted_range.replace(self.editor.range_to_utf16(&range));
        Some(self.editor.text_for_utf16_range(range_utf16))
    }

    fn selected_text_range(
        &mut self,
        ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        if self.editor.is_disabled() && !ignore_disabled_input {
            return None;
        }
        Some(UTF16Selection {
            range: self.editor.range_to_utf16(&self.editor.selection()),
            reversed: self.editor.selection_reversed(),
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.editor.is_disabled() {
            return;
        }
        let range = self.editor.range_from_utf16(&range_utf16);
        self.editor.set_selection(range.start, range.end);
        self.after_selection(window, cx);
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.editor
            .marked_range()
            .as_ref()
            .map(|range| self.editor.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.unmark();
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed = self.editor.replace_utf16_range(range_utf16, new_text);
        if changed {
            self.notify_text_changed(window, cx);
        } else {
            cx.notify();
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let changed =
            self.editor
                .replace_and_mark_utf16(range_utf16, new_text, new_selected_range_utf16);
        if changed {
            self.notify_text_changed(window, cx);
        } else {
            cx.notify();
        }
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let cache = self.last_layout.as_ref()?;
        if cache.placeholder || cache.text != self.editor.text() {
            return None;
        }
        let range = self.editor.range_from_utf16(&range_utf16);
        let start = cache
            .layout
            .position_for_index(range.start.min(self.editor.text().len()))?;
        let end = cache
            .layout
            .position_for_index(range.end.min(self.editor.text().len()))?;
        let line_height = cache.layout.line_height();
        Some(Bounds::from_corners(
            start,
            point(end.x, start.y + line_height),
        ))
    }

    fn selection_bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        element_bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range_utf16, element_bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let cache = self.last_layout.as_ref()?;
        if cache.placeholder || cache.text != self.editor.text() {
            return if self.editor.text().is_empty() {
                Some(0)
            } else {
                None
            };
        }
        let index = match cache.layout.index_for_position(point) {
            Ok(index) | Err(index) => index,
        };
        let byte = clamp_offset(self.editor.text(), index.min(self.editor.text().len()));
        Some(self.editor.to_utf16(byte))
    }
}
