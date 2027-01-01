//! Drawing the list of sections and the settings of one or of a search.

use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};

use super::render_controls::render_control;
use super::{SettingChange, ShowSettingsView};
use crate::apply_theme::{Button, ButtonKind, ListRow, Theme};
use crate::describe_settings::{Row, Section};
use crate::translate_text::{Language, tr, tr_args};

type ShownSection = Section<SettingChange>;

impl ShowSettingsView {
    pub(super) fn render_chosen_section(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let language = Language::current(cx);
        let section = self.sections.iter().find(|entry| entry.id == self.selected);
        let mut content = settings_list(theme);
        if let Some(section) = section {
            let id = section.id;
            let reset = Button::new(
                format!("settings-reset-{id}"),
                tr!(language, "settings.reset_section"),
                ButtonKind::DangerQuiet,
            )
            .on_click(cx.listener(move |view, _, _, cx| view.reset(id, cx)));
            let reset = (!section.defaults.is_empty()).then(|| reset.render(cx));
            // Beside the heading, because a long list would hide it at its end.
            let top = div()
                .flex()
                .flex_none()
                .flex_wrap()
                .justify_between()
                .items_start()
                .gap(px(theme.spacing.lg))
                .child(heading(section, theme))
                .children(reset);
            content = content
                .child(top)
                .children(section.rows.iter().map(|row| render_row(row, theme, cx)));
        }
        body(theme)
            .child(self.render_list(theme, cx))
            .child(content)
    }

    fn render_list(&self, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let entries = self.sections.iter().map(|section| {
            let id = section.id;
            ListRow::new(
                format!("settings-section-{id}"),
                section.title,
                self.selected == id,
            )
            .on_click(cx.listener(move |view, _, _, cx| view.select(id, cx)))
            .render(cx)
        });
        let entries: Vec<_> = entries.collect();
        div()
            .id("settings-sections")
            .role(Role::Navigation)
            .aria_label(tr!(Language::current(cx), "settings.sections"))
            .flex()
            .flex_col()
            .flex_none()
            .gap(px(theme.spacing.xs))
            .w(px(Theme::current(cx).grow(200.0)))
            .children(entries)
    }

    pub(super) fn render_found(&self, theme: Theme, cx: &mut Context<Self>) -> Div {
        let mut content = settings_list(theme);
        let mut found_any = false;
        for section in &self.sections {
            let rows = section.find(&self.query);
            if rows.is_empty() {
                continue;
            }
            found_any = true;
            content = content
                .child(heading(section, theme))
                .children(rows.into_iter().map(|row| render_row(row, theme, cx)));
        }
        if !found_any {
            let language = Language::current(cx);
            content = content.child(
                div()
                    .id("settings-nothing-found")
                    .debug_selector(|| "settings-nothing-found".to_owned())
                    .text_color(theme.palette.muted_text)
                    .child(
                        tr_args!(language, "settings.no_results", "query" => self.query.as_str()),
                    ),
            );
        }
        body(theme).child(content)
    }
}

/// Room a title and its explanation need; with less, the controls go below them.
const NARROWEST_TEXT: f32 = 180.0;

fn body(theme: Theme) -> Div {
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .gap(px(theme.spacing.lg))
}

fn settings_list(theme: Theme) -> Stateful<Div> {
    div()
        .id("settings-content")
        .debug_selector(|| "settings-content".to_owned())
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .overflow_y_scroll()
        .gap(px(theme.spacing.md))
        .p(px(theme.spacing.lg))
        .rounded(px(theme.radius.md))
        .border_1()
        .border_color(theme.palette.border)
        .bg(theme.palette.panel)
}

fn heading(section: &ShownSection, theme: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .max_w_full()
        .gap(px(theme.spacing.xs))
        .child(div().text_size(px(theme.text.lg)).child(section.title))
        .child(
            div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(section.description),
        )
}

fn render_row(
    row: &Row<SettingChange>,
    theme: Theme,
    cx: &mut Context<ShowSettingsView>,
) -> Stateful<Div> {
    let selector = format!("settings-row-{}", row.id);
    div()
        .id(selector.clone())
        .debug_selector(move || selector)
        .role(Role::Group)
        .aria_label(row.title)
        .flex()
        .flex_none()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x(px(theme.spacing.lg))
        .gap_y(px(theme.spacing.xs))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(px(theme.grow(NARROWEST_TEXT)))
                .child(row.title)
                .child(
                    div()
                        .text_size(px(theme.text.sm))
                        .text_color(theme.palette.muted_text)
                        .child(row.description),
                ),
        )
        .child(render_control(row, theme, cx))
}
