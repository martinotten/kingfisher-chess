//! The Settings page: searching and changing the settings of all owners.
//!
//! The page owns no value. Its owner passes the sections in and carries out
//! the changes that come back.

mod collect_sections;
mod list_shortcuts;
mod render_controls;
mod render_sections;

use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Div, Entity, FocusHandle, Focusable, Render, Role, Window, div,
    prelude::*, px,
};

use crate::apply_theme::Theme;
use crate::describe_settings::Section;
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

pub use self::collect_sections::{SettingChange, SettingValues, collect_sections};
pub use self::list_shortcuts::all_commands;

type ChangeHandler = Rc<dyn Fn(SettingChange, &mut App)>;

/// The Settings page.
pub struct ShowSettingsView {
    sections: Vec<Section<SettingChange>>,
    selected: &'static str,
    query: String,
    search: Entity<TextInputView>,
    handler: Option<ChangeHandler>,
}

impl ShowSettingsView {
    /// Creates a page without sections.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            sections: Vec::new(),
            selected: "appearance",
            query: String::new(),
            search: search_field(cx),
            handler: None,
        }
    }

    /// Sets the callback that carries out changes.
    pub fn set_change_handler(&mut self, handler: impl Fn(SettingChange, &mut App) + 'static) {
        self.handler = Some(Rc::new(handler));
    }

    /// Replaces everything shown, after any value or the language changed.
    pub fn show(&mut self, sections: Vec<Section<SettingChange>>, cx: &mut Context<Self>) {
        self.sections = sections;
        let language = Language::current(cx);
        self.search.update(cx, |input, cx| {
            input.set_label(tr!(language, "settings.search"), cx);
        });
        cx.notify();
    }

    /// The text one row shows as its value.
    #[cfg(test)]
    pub(crate) fn shown_value(&self, row: &str) -> String {
        use crate::describe_settings::Control;

        let mut rows = self.sections.iter().flat_map(|section| &section.rows);
        match rows.find(|entry| entry.id == row).map(|row| &row.control) {
            Some(Control::Buttons { value, .. } | Control::Text(value)) => value.clone(),
            other => panic!("{row}: {other:?}"),
        }
    }

    fn search_for(&mut self, text: &str, cx: &mut Context<Self>) {
        self.query = text.trim().to_lowercase();
        cx.notify();
    }

    fn select(&mut self, section: &'static str, cx: &mut Context<Self>) {
        self.selected = section;
        cx.notify();
    }

    fn change(&self, change: SettingChange, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(change, cx);
        }
    }

    /// Restores the defaults of one section.
    fn reset(&self, section: &'static str, cx: &mut App) {
        let found = self.sections.iter().find(|entry| entry.id == section);
        for change in found.iter().flat_map(|section| &section.defaults) {
            self.change(*change, cx);
        }
    }
}

fn search_field(cx: &mut Context<ShowSettingsView>) -> Entity<TextInputView> {
    let language = Language::current(cx);
    let label = tr!(language, "settings.search");
    let weak = cx.weak_entity();
    cx.new(|cx| {
        TextInputView::new(cx, label, label, false).on_change(move |text, cx| {
            drop(weak.update(cx, |view, cx| view.search_for(&text, cx)));
        })
    })
}

impl Focusable for ShowSettingsView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.search.read(cx).focus_handle(cx)
    }
}

impl Render for ShowSettingsView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let body: Div = if self.query.is_empty() {
            self.render_chosen_section(theme, cx)
        } else {
            self.render_found(theme, cx)
        };
        div()
            .id("settings-page")
            .debug_selector(|| "settings-page".to_owned())
            .role(Role::Group)
            .aria_label(tr!(Language::current(cx), "page.settings"))
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
            .p(px(theme.spacing.lg))
            .child(
                div()
                    .flex_none()
                    .w_full()
                    .max_w(px(420.0))
                    .child(self.search.clone()),
            )
            .child(body)
    }
}

#[cfg(test)]
mod tests;
