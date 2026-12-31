//! Rendering sections, rows and their controls for the Settings page.

use gpui::{AnyElement, Context, Div, IntoElement, Role, Stateful, div, prelude::*, px};

use super::ShowSettingsView;
use crate::apply_theme::{Button, ButtonKind, ListRow, Theme};
use super::render_controls::render_control;
use crate::describe_settings::{Row, Section};
use crate::translate_text::{Language, tr, tr_args};

fn section_body(cx: &mut Context<ShowSettingsView>) -> Stateful<Div> {
    let theme = Theme::current(cx);
    div()
        .id("settings-content")
        .debug_selector(|| "settings-content".to_owned())
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(theme.spacing.lg))
        .gap(px(theme.spacing.md))
}

pub(super) fn render_body(cx: &mut Context<ShowSettingsView>) -> AnyElement {
    let theme = Theme::current(cx);
    let query = cx.entity().read(cx).query().to_owned();
    let body = if query.is_empty() {
        render_section_page(cx, theme).into_any_element()
    } else {
        render_search_results(cx, theme, &query).into_any_element()
    };
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .child(body)
        .into_any_element()
}

fn render_section_page(cx: &mut Context<ShowSettingsView>, theme: Theme) -> Div {
    let (sections, selected) = {
        let view = cx.entity().read(cx);
        (view.sections().to_vec(), view.selected_section_id().to_owned())
    };
    let rail = render_rail(cx, &sections, &selected, theme);
    let current = sections.iter().find(|section| section.id == selected).cloned();
    let content = render_selected(cx, current, theme);
    div()
        .flex()
        .flex_1()
        .min_w_0()
        .min_h_0()
        .child(rail)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .min_h_0()
                .px(px(theme.spacing.md))
                .pb(px(theme.spacing.md))
                .child(content),
        )
}

fn render_rail(
    cx: &mut Context<ShowSettingsView>,
    sections: &[Section],
    selected: &str,
    theme: Theme,
) -> Div {
    let mut rail = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w(px(210.0))
        .flex_none()
        .h_full()
        .p(px(theme.spacing.sm))
        .border_r_1()
        .border_color(theme.palette.border);
    for section in sections {
        let id = section.id;
        let selector = format!("settings-section-{id}");
        let active = selected == id;
        let row = ListRow::new(selector, section.title.clone(), active).on_click(cx.listener(
            move |view, _, _, cx| view.select_section(id.to_owned(), cx),
        ));
        rail = rail.child(row.render(cx));
    }
    rail
}

fn render_selected(
    cx: &mut Context<ShowSettingsView>,
    section: Option<Section>,
    theme: Theme,
) -> Stateful<Div> {
    let mut card = section_body(cx)
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(theme.palette.border)
        .bg(theme.palette.background);
    let Some(section) = section else {
        return card;
    };
    let language = Language::current(cx);
    card = card
        .child(section_heading(&section, language, theme))
        .children(section.rows.clone().into_iter().map(|row| render_row(cx, row)));
    if section.resettable {
        let id = section.id;
        let reset = Button::new(
            format!("settings-reset-{id}"),
            tr!(language, "settings.reset_section"),
            ButtonKind::DangerQuiet,
        )
        .on_click(cx.listener(move |view, _, _, cx| view.request_reset(id, cx)))
        .render(cx);
        card = card.child(div().flex().justify_end().child(reset));
    }
    card
}

fn section_heading(section: &Section, _language: Language, theme: Theme) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .child(
            div()
                .text_size(px(theme.text.lg))
                .text_color(theme.palette.text)
                .child(section.title.clone()),
        )
        .child(
            div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(section.description.clone()),
        )
}

fn rows_for_query(section: &Section, query: &str) -> Vec<Row> {
    let whole = section.matches(query) && section.rows.iter().all(|row| row.matches(query));
    let section_only = section.title.to_lowercase().contains(query)
        || section
            .search_words
            .iter()
            .any(|word| word.to_lowercase().contains(query));
    section
        .rows
        .iter()
        .filter(|row| section_only || row.matches(query) || whole)
        .cloned()
        .collect()
}

fn render_search_results(
    cx: &mut Context<ShowSettingsView>,
    theme: Theme,
    query: &str,
) -> Stateful<Div> {
    let sections = cx.entity().read(cx).sections().to_vec();
    let language = Language::current(cx);
    let mut card = section_body(cx)
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(theme.palette.border)
        .bg(theme.palette.background);
    let mut matches = false;
    for section in sections {
        let rows = rows_for_query(&section, query);
        if rows.is_empty() {
            continue;
        }
        matches = true;
        card = card
            .child(section_heading(&section, language, theme))
            .children(rows.into_iter().map(|row| render_row(cx, row)));
    }
    if matches {
        return card;
    }
    card.child(
        div()
            .flex()
            .justify_center()
            .py(px(theme.spacing.xl))
            .text_size(px(theme.text.sm))
            .text_color(theme.palette.muted_text)
            .child(tr_args!(language, "settings.no_results", "query" => query)),
    )
}

fn render_row(cx: &mut Context<ShowSettingsView>, row: Row) -> Stateful<Div> {
    let theme = Theme::current(cx);
    let selector = format!("settings-row-{}", row.id);
    let left = div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_size(px(theme.text.md))
                .text_color(theme.palette.text)
                .child(row.title.clone()),
        )
        .child(
            div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.muted_text)
                .child(row.description.clone()),
        );
    let control = render_control(cx, &row.id, &row.title, row.control, theme);
    div()
        .id(selector.clone())
        .debug_selector(move || selector)
        .role(Role::Group)
        .aria_label(row.title)
        .flex()
        .items_start()
        .justify_between()
        .gap(px(theme.spacing.md))
        .py(px(theme.spacing.xs))
        .child(left)
        .child(control)
}
