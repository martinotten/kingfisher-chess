//! The Settings page: sections supplied by the modules that own the settings.

mod keyboard;
mod render;
mod render_controls;
mod sections;

use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, Render, Window, div, prelude::*,
    px,
};

use crate::describe_settings::Section;
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

pub use self::sections::collect_sections;

/// One action or reset request emitted by the Settings page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingsEvent {
    /// Stable action identifier owned by the receiving module.
    pub action: &'static str,
    /// Optional chosen value, such as an option id or section id.
    pub value: Option<String>,
}

impl SettingsEvent {
    /// Creates an event without a value.
    pub fn action(action: &'static str) -> Self {
        Self {
            action,
            value: None,
        }
    }

    /// Creates an event carrying a value.
    pub fn value(action: &'static str, value: impl Into<String>) -> Self {
        Self {
            action,
            value: Some(value.into()),
        }
    }
}

type EventHandler = Rc<dyn Fn(SettingsEvent, &mut App)>;

/// The fully composed Settings page view.
pub struct ShowSettingsView {
    sections: Vec<Section>,
    selected: String,
    query: String,
    search: Entity<TextInputView>,
    root_focus: FocusHandle,
    handler: Option<EventHandler>,
}

impl ShowSettingsView {
    /// Creates the page with fresh sections from the owning modules.
    pub fn new(cx: &mut Context<Self>) -> Self {
        let language = Language::current(cx);
        let placeholder = tr!(language, "settings.search.placeholder");
        let label = tr!(language, "settings.search.label");
        let weak = cx.weak_entity();
        let search = cx.new(move |cx| {
            let mut input = TextInputView::new(cx, placeholder, label, false);
            let change_weak = weak;
            input = input.on_change(move |text, cx| {
                drop(change_weak.update(cx, |view, cx| view.set_query(text, cx)));
            });
            input
        });
        let sections = collect_sections(cx);
        let selected = sections
            .first()
            .map(|section| section.id.to_owned())
            .unwrap_or_default();
        Self {
            sections,
            selected,
            query: String::new(),
            search,
            root_focus: cx.focus_handle().tab_stop(true),
            handler: None,
        }
    }

    /// Sets the callback receiving row actions and resets.
    pub fn set_event_handler(&mut self, handler: impl Fn(SettingsEvent, &mut App) + 'static) {
        self.handler = Some(Rc::new(handler));
    }

    /// Rebuilds the sections from the current settings.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.sections = collect_sections(cx);
        if !self.sections.iter().any(|section| section.id == self.selected) {
            self.selected = self
                .sections
                .first()
                .map(|section| section.id.to_owned())
                .unwrap_or_default();
        }
        cx.notify();
    }

    /// The currently composed sections.
    pub fn sections(&self) -> &[Section] {
        &self.sections
    }

    /// The selected section id.
    pub fn selected_section_id(&self) -> &str {
        &self.selected
    }

    /// The current search text.
    pub fn query(&self) -> &str {
        &self.query
    }

    /// Replaces the search text quietly, used by tests and callers.
    pub fn set_search_text(&mut self, text: &str, cx: &mut Context<Self>) {
        self.search
            .update(cx, |input, cx| input.set_text(text, cx));
        self.set_query(text.to_owned(), cx);
    }

    pub(super) fn set_query(&mut self, text: String, cx: &mut Context<Self>) {
        self.query = text.trim().to_lowercase();
        cx.notify();
    }

    /// Focuses the search field.
    pub fn focus_search(&self, window: &mut Window, cx: &mut App) {
        self.search
            .update(cx, |input, cx| input.focus(window, cx));
    }

    /// Focuses the page root.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.root_focus, cx);
    }

    pub(super) fn select_section(&mut self, id: String, cx: &mut Context<Self>) {
        if self.sections.iter().any(|section| section.id == id) {
            self.selected = id;
            cx.notify();
        }
    }

    pub(super) fn emit(&self, event: SettingsEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }

    pub(super) fn request_reset(&self, section_id: &'static str, cx: &mut App) {
        self.emit(SettingsEvent::value("reset", section_id), cx);
    }
}

impl Focusable for ShowSettingsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.root_focus.clone()
    }
}

impl Render for ShowSettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = Language::current(cx);
        div()
            .id("settings-page")
            .debug_selector(|| "settings-page".to_owned())
            .role(gpui::Role::Group)
            .aria_label(tr!(language, "page.settings"))
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .track_focus(&self.root_focus)
            .child(self.render_search(cx))
            .child(render::render_body(cx))
    }
}

fn search_box(
    cx: &mut Context<ShowSettingsView>,
    search: Entity<TextInputView>,
) -> gpui::Stateful<gpui::Div> {
    let theme = crate::apply_theme::Theme::current(cx);
    div()
        .id("settings-search")
        .debug_selector(|| "settings-search".to_owned())
        .w_full()
        .max_w(px(420.0))
        .child(search)
        .bg(theme.palette.panel)
}

impl ShowSettingsView {
    fn render_search(&mut self, cx: &mut Context<Self>) -> gpui::Div {
        let theme = crate::apply_theme::Theme::current(cx);
        let search = search_box(cx, self.search.clone());
        div()
            .flex()
            .items_center()
            .px(px(theme.spacing.md))
            .pt(px(theme.spacing.md))
            .pb(px(theme.spacing.sm))
            .flex_none()
            .child(search)
    }
}
