//! Opening-name search field shared by the play setup and the position editor.
//!
//! The field owns its text draft, debounces nothing beyond the input event,
//! shows ranked suggestions, navigates them with arrow keys and reports the
//! chosen opening to its host.

use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Div, Entity, Focusable, KeyDownEvent, Render, Role,
    SharedString, Stateful, WeakEntity, Window, div, prelude::*, px,
};
use kingfisher_domain::name_opening::{OpeningSuggestion, search_by_name};

use crate::apply_theme::Theme;
use crate::enter_text::TextInputView;
use crate::translate_text::Words;

const MAX_SUGGESTIONS: usize = 8;

type ChooseHandler = Rc<dyn Fn(OpeningSuggestion, &mut App)>;

/// Visible labels and stable debug prefix of an opening search field.
pub struct OpeningSearchLabels {
    placeholder: Words,
    label: Words,
    prefix: &'static str,
}

impl OpeningSearchLabels {
    /// Creates the labels and stable element id prefix.
    pub fn new(
        placeholder: impl Into<Words>,
        label: impl Into<Words>,
        prefix: &'static str,
    ) -> Self {
        Self {
            placeholder: placeholder.into(),
            label: label.into(),
            prefix,
        }
    }
}

fn defer_search(weak: WeakEntity<OpeningSearchView>, text: String, app: &mut App) {
    app.defer(move |app| {
        drop(weak.update(app, |view, cx| view.search(&text, cx)));
    });
}

/// The opening-name field as a reusable GPUI view.
pub struct OpeningSearchView {
    input: Entity<TextInputView>,
    results: Vec<OpeningSuggestion>,
    selected: Option<usize>,
    open: bool,
    prefix: &'static str,
    label: Words,
    on_choose: ChooseHandler,
}

impl OpeningSearchView {
    /// Creates the field with its visible labels and choice callback.
    pub fn new(
        cx: &mut Context<Self>,
        labels: OpeningSearchLabels,
        on_choose: impl Fn(OpeningSuggestion, &mut App) + 'static,
    ) -> Self {
        let OpeningSearchLabels {
            placeholder,
            label,
            prefix,
        } = labels;
        let weak = cx.weak_entity();
        let input = cx.new(|cx| {
            TextInputView::new(cx, placeholder, label.clone(), false)
                .on_change(move |text, app| defer_search(weak.clone(), text, app))
        });
        Self {
            input,
            results: Vec::new(),
            selected: None,
            open: false,
            prefix,
            label,
            on_choose: Rc::new(on_choose),
        }
    }

    /// Whether the suggestion list is visible.
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Clears the query, suggestions and selection.
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.close();
        self.results.clear();
        self.input.update(cx, |input, cx| input.set_text("", cx));
        cx.notify();
    }

    /// Handles navigation keys while the field has focus.
    pub fn handle_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.focused(window, cx) {
            return false;
        }
        let handled = match event.keystroke.key.as_str() {
            "down" => self.step(true),
            "up" => self.step(false),
            "escape" if self.open => {
                self.close();
                true
            }
            "enter" => {
                let Some(index) = self.selected_index() else {
                    return false;
                };
                self.choose(index, cx);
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

    fn focused(&self, window: &Window, cx: &App) -> bool {
        self.input
            .read(cx)
            .focus_handle(cx)
            .contains_focused(window, cx)
    }

    fn search(&mut self, text: &str, cx: &mut Context<Self>) {
        let mut results = if text.trim().is_empty() {
            Vec::new()
        } else {
            search_by_name(text)
        };
        results.truncate(MAX_SUGGESTIONS);
        self.open = !results.is_empty();
        self.results = results;
        self.selected = None;
        cx.notify();
    }

    fn step(&mut self, forward: bool) -> bool {
        if !self.open || self.results.is_empty() {
            return false;
        }
        let len = self.results.len();
        let current = match (self.selected, forward) {
            (None, true) => 0,
            (None, false) => len - 1,
            (Some(index), true) => (index + 1) % len,
            (Some(index), false) => (index + len - 1) % len,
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

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(suggestion) = self.results.get(index).cloned() else {
            return;
        };
        self.close();
        let name = suggestion.name;
        self.input.update(cx, |input, cx| input.set_text(name, cx));
        let on_choose = Rc::clone(&self.on_choose);
        cx.defer(move |app| on_choose(suggestion, app));
    }

    fn render_field(&self, theme: Theme, cx: &App) -> Stateful<Div> {
        let debug_id = format!("{}-opening-wrap", self.prefix);
        div()
            .id(format!("{}-opening-wrap", self.prefix))
            .debug_selector(move || debug_id)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .min_w(px(0.0))
            .flex_1()
            .child(
                div()
                    .id(format!("{}-opening-label", self.prefix))
                    .role(Role::Label)
                    .aria_label(self.label.text(cx))
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(self.label.text(cx)),
            )
            .child(self.input.clone())
    }

    fn render_options(&self, theme: Theme, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if !self.open || self.results.is_empty() {
            return None;
        }
        let debug_id = format!("{}-opening-options", self.prefix);
        let mut menu = div()
            .id(debug_id.clone())
            .debug_selector(move || debug_id)
            .role(Role::Menu)
            .aria_label(self.label.text(cx))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .p(px(theme.spacing.xs))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel);
        for (index, suggestion) in self.results.iter().enumerate() {
            menu = menu.child(self.render_option(index, suggestion, cx));
        }
        Some(menu)
    }

    fn render_option(
        &self,
        index: usize,
        suggestion: &OpeningSuggestion,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let selected = self.selected == Some(index);
        let name = SharedString::from(option_label(suggestion));
        let debug_id = format!("{}-opening-option-{index}", self.prefix);
        div()
            .id(SharedString::from(debug_id.clone()))
            .debug_selector(move || debug_id)
            .role(Role::MenuItem)
            .aria_label(name.clone())
            .aria_selected(selected)
            .tab_index(0)
            .flex()
            .items_center()
            .min_h(px(32.0))
            .px(px(theme.spacing.sm))
            .rounded(px(theme.radius.xs))
            .cursor_pointer()
            .text_size(px(theme.text.sm))
            .text_color(if selected {
                theme.palette.selection_text
            } else {
                theme.palette.text
            })
            .when(selected, |option| option.bg(theme.palette.selection))
            .hover(crate::apply_theme::hover_choice(theme, selected))
            .child(name)
            .on_click(cx.listener(move |view, _, _, cx| view.choose(index, cx)))
    }
}

fn option_label(suggestion: &OpeningSuggestion) -> String {
    match suggestion.eco {
        Some(eco) => format!("{eco} {}", suggestion.name),
        None => suggestion.name.to_owned(),
    }
}

impl Render for OpeningSearchView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let debug_id = format!("{}-opening-section", self.prefix);
        let field = self.render_field(theme, cx);
        let options = self.render_options(theme, cx);
        div()
            .id(debug_id.clone())
            .debug_selector(move || debug_id)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w(px(0.0))
            .child(field)
            .children(options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_opening_without_eco_code_shows_only_its_name() {
        let mut suggestion = OpeningSuggestion {
            eco: None,
            name: "Starting Position",
            position: shakmaty::Setup::default(),
        };
        assert_eq!(option_label(&suggestion), "Starting Position");
        suggestion.eco = Some("X00");
        assert_eq!(option_label(&suggestion), "X00 Starting Position");
    }
}
