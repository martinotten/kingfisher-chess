//! Opening-name search held by the setup screen and its edits.

use gpui::{App, AppContext as _, Context, Entity, Focusable, KeyDownEvent, WeakEntity, Window};
use kingfisher_app::play_engine::SetupEdit;
use kingfisher_domain::name_opening::{OpeningSuggestion, search_by_name};

use super::PlayEngineView;
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

const MAX_SUGGESTIONS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OpeningDirection {
    Next,
    Previous,
}

pub(super) struct OpeningSearch {
    pub(super) input: Entity<TextInputView>,
    pub(super) results: Vec<OpeningSuggestion>,
    pub(super) selected: Option<usize>,
    pub(super) open: bool,
}

impl OpeningSearch {
    pub(super) fn new(cx: &mut Context<PlayEngineView>, weak: &WeakEntity<PlayEngineView>) -> Self {
        let language = Language::current(cx);
        let change_weak = weak.clone();
        let input = cx.new(|cx| {
            TextInputView::new(
                cx,
                tr!(language, "play.setup.start.opening_placeholder"),
                tr!(language, "play.setup.start.opening_label"),
                false,
            )
            .on_change(move |_, app| defer_opening_change(change_weak.clone(), app))
        });
        Self {
            input,
            results: Vec::new(),
            selected: None,
            open: false,
        }
    }

    fn search(&mut self, text: &str) {
        let mut results = if text.trim().is_empty() {
            Vec::new()
        } else {
            search_by_name(text)
        };
        results.truncate(MAX_SUGGESTIONS);
        self.open = !results.is_empty();
        self.results = results;
        self.selected = None;
    }

    fn step(&mut self, direction: OpeningDirection) -> bool {
        if !self.open {
            return false;
        }
        let len = self.results.len();
        let current = match (self.selected, direction) {
            (None, OpeningDirection::Next) => 0,
            (None, OpeningDirection::Previous) => len - 1,
            (Some(index), OpeningDirection::Next) => (index + 1) % len,
            (Some(index), OpeningDirection::Previous) => (index + len - 1) % len,
        };
        self.selected = Some(current);
        true
    }

    fn selected_index(&self) -> Option<usize> {
        self.selected.filter(|_| self.open)
    }

    fn close(&mut self) {
        self.open = false;
        self.selected = None;
    }
}

fn defer_opening_change(weak: WeakEntity<PlayEngineView>, app: &mut App) {
    app.defer(move |app| {
        let _ = weak
            .upgrade()
            .map(|view| view.update(app, |view, cx| view.opening_changed(cx)));
    });
}

impl PlayEngineView {
    pub(super) fn opening_changed(&mut self, cx: &mut Context<Self>) {
        let text = self.opening.input.read(cx).text();
        self.opening.search(&text);
        cx.notify();
    }

    pub(super) fn handle_opening_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.opening_focused(window, cx) {
            return false;
        }
        let key = event.keystroke.key.as_str();
        let handled = match key {
            "down" => self.opening.step(OpeningDirection::Next),
            "up" => self.opening.step(OpeningDirection::Previous),
            "escape" if self.opening.open => {
                self.opening.close();
                true
            }
            "enter" => {
                let Some(index) = self.opening.selected_index() else {
                    return false;
                };
                self.choose_opening(index, cx);
                true
            }
            _ => return false,
        };
        if handled {
            window.prevent_default();
            cx.stop_propagation();
            cx.notify();
        }
        handled
    }

    fn opening_focused(&self, window: &Window, cx: &App) -> bool {
        self.opening
            .input
            .read(cx)
            .focus_handle(cx)
            .contains_focused(window, cx)
    }

    pub(super) fn choose_opening(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(suggestion) = self.opening.results.get(index).cloned() else {
            return;
        };
        self.opening.close();
        let name = suggestion.name;
        self.opening
            .input
            .update(cx, |input, cx| input.set_text(name, cx));
        self.apply_edit(SetupEdit::UseOpening(suggestion), cx);
    }
}
