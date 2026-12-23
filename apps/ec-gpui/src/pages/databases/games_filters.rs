//! Filters above the games list of an opened database.

use super::widgets::{action_button, dimmed_text, focused};
use super::{
    DatabaseViewState, PositionFilter, chip_button, labeled_field, mini_button,
    outcome_cycle_label, sides_label,
};
use crate::Workspace;
use crate::i18n::text as t;
use crate::text_input::TextField;
use crate::theme;
use crate::ui::{card, icon, tooltip_owned};
use ec_db::Sides;
use gpui::{App, Context, Div, Entity, Role, Stateful, div, prelude::*, px};

impl Workspace {
    pub(super) fn games_filters(
        &self,
        view: &DatabaseViewState,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let summary = self.active_filters(view, cx).join(" · ");
        let filters = card()
            .id("db-games-filters")
            .debug_selector(|| "db-games-filters".into())
            .flex_none()
            .gap(px(6.))
            .p(px(8.))
            .child(filters_header(view.filters_open, &summary, cx));
        if !view.filters_open {
            return filters;
        }
        let body = div()
            .id("db-games-filters-body")
            .debug_selector(|| "db-games-filters-body".into())
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(self.game_filter_row(view, cx))
            .child(self.position_filter_row(cx));
        let editor_open = self.databases.position_editor.open;
        filters
            .max_h(px(480.))
            .overflow_y_scroll()
            .child(body)
            .when(editor_open, |d| d.child(self.position_editor_panel(cx)))
    }

    /// A label for each filter that is set.
    fn active_filters(&self, view: &DatabaseViewState, cx: &App) -> Vec<String> {
        let fields = &self.databases.game_filter_fields;
        let text = |field: &Entity<TextField>| field.read(cx).text().trim().to_string();
        let value = |label: &str, field| {
            let value = text(field);
            (!value.is_empty()).then(|| format!("{label}: {value}"))
        };
        let range = |label: &str, min, max| {
            let (min, max) = (text(min), text(max));
            (!min.is_empty() || !max.is_empty()).then(|| format!("{label}: {min}–{max}"))
        };
        let position = self.databases.filter_position.as_ref();
        [
            value(t("Player 1"), &fields.player1),
            value(t("Player 2"), &fields.player2),
            range("Elo 1", &fields.elo1_min, &fields.elo1_max),
            range("Elo 2", &fields.elo2_min, &fields.elo2_max),
            value(t("Event"), &fields.event),
            range(t("Date"), &fields.from, &fields.to),
            sides_active(view).then(|| sides_text(view)),
            view.filter_outcome.as_ref().map(|_| result_text(view)),
            position.map(|_| t("Position FEN").to_string()),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn game_filter_row(&self, view: &DatabaseViewState, cx: &mut Context<Self>) -> Div {
        let fields = &self.databases.game_filter_fields;
        let sides = chip_button("db-filter-sides", sides_text(view), sides_active(view))
            .debug_selector(|| "db-filter-sides".into())
            .on_click(cx.listener(focused(Self::database_cycle_sides)));
        let result_active = view.filter_outcome.is_some();
        let result = chip_button("db-filter-result", result_text(view), result_active)
            .debug_selector(|| "db-filter-result".into())
            .on_click(cx.listener(focused(Self::database_cycle_outcome)));
        let inputs = [
            ("Player 1", &fields.player1, 132.),
            ("Player 2", &fields.player2, 132.),
            ("Elo 1 min", &fields.elo1_min, 72.),
            ("Elo 1 max", &fields.elo1_max, 72.),
            ("Elo 2 min", &fields.elo2_min, 72.),
            ("Elo 2 max", &fields.elo2_max, 72.),
            ("Event", &fields.event, 136.),
            ("From", &fields.from, 86.),
            ("To", &fields.to, 86.),
        ]
        .map(|(label, field, width)| labeled_field(label, field.clone(), width));
        filter_row().children(inputs).child(sides).child(result)
    }

    fn position_filter_row(&self, cx: &mut Context<Self>) -> Div {
        let filter = self.databases.filter_position.as_ref();
        let editor_open = self.databases.position_editor.open;
        let editor_label = if editor_open {
            t("Hide board")
        } else {
            t("Edit board")
        };
        let editor = chip_button(
            "db-position-editor-toggle",
            editor_label.into(),
            editor_open,
        )
        .debug_selector(|| "db-position-editor-toggle".into())
        .on_click(cx.listener(focused(Self::database_toggle_position_editor)));
        let searching = matches!(filter, Some(PositionFilter::Scoutfish(_)));
        let (search_id, search_label) = if searching {
            ("db-scoutfish-active", t("Advanced search active"))
        } else {
            ("db-advanced-search", t("Advanced Search"))
        };
        let search = chip_button(search_id, search_label.into(), searching)
            .debug_selector(move || search_id.into())
            .on_click(cx.listener(focused(Self::database_open_scoutfish_modal)));
        let position = self.databases.game_filter_fields.position.clone();
        filter_row()
            .flex_none()
            .child(labeled_field("Position FEN", position, 490.))
            .child(editor)
            .child(search)
            .when(filter.is_some(), |d| d.child(clear_position_button(cx)))
    }
}

fn sides_active(view: &DatabaseViewState) -> bool {
    view.filter_sides != Sides::WhiteBlack
}

fn sides_text(view: &DatabaseViewState) -> String {
    format!("{}: {}", t("Sides"), t(sides_label(&view.filter_sides)))
}

fn result_text(view: &DatabaseViewState) -> String {
    let result = outcome_cycle_label(&view.filter_outcome);
    format!("{}: {result}", t("Result"))
}

fn filter_row() -> Div {
    div()
        .flex()
        .flex_wrap()
        .content_start()
        .items_end()
        .gap(px(6.))
}

fn clear_position_button(cx: &mut Context<Workspace>) -> Stateful<Div> {
    let label = t("Clear position").to_string();
    mini_button(label, "db-clear-position".into(), false, true)
        .on_click(cx.listener(|view, _, _, cx| view.database_clear_position_filter(cx)))
}

/// The part of the filters that stays visible when they are collapsed.
fn filters_header(open: bool, summary: &str, cx: &mut Context<Workspace>) -> Div {
    let apply = Workspace::database_apply_filters;
    let clear = Workspace::database_clear_filters;
    let summary = if summary.is_empty() {
        div().flex_1().into_any_element()
    } else {
        let summary = format!("{}: {summary}", t("Active filters"));
        dimmed_text(summary.clone())
            .id("db-filter-summary")
            .debug_selector(|| "db-filter-summary".into())
            .flex_1()
            .min_w(px(80.))
            .truncate()
            .tooltip(tooltip_owned(summary))
            .into_any_element()
    };
    div()
        .flex()
        .items_center()
        .flex_wrap()
        .content_start()
        .gap(px(6.))
        .w_full()
        .min_w_0()
        .child(filters_toggle(open, cx))
        .child(summary)
        .child(action_button("Apply", "db-apply-filters", cx, apply))
        .child(action_button(
            "Clear filters",
            "db-clear-filters",
            cx,
            clear,
        ))
}

fn filters_toggle(open: bool, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let (label, arrow) = if open {
        (t("Hide filters"), "chevron-down")
    } else {
        (t("More filters"), "chevron-right")
    };
    let (color, border, background) = if open {
        (
            theme::primary_light_text(),
            theme::primary(),
            theme::primary_light(),
        )
    } else {
        (theme::text(), theme::border(), theme::surface())
    };
    div()
        .id("db-filters-toggle")
        .debug_selector(|| "db-filters-toggle".into())
        .role(Role::Button)
        .aria_label(label)
        .aria_expanded(open)
        .tab_index(0)
        .focus(|s| s.border_color(theme::focus_ring()))
        .flex()
        .items_center()
        .gap(px(6.))
        .h(px(30.))
        .px(px(9.))
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .border_color(border)
        .bg(background)
        .cursor_pointer()
        .hover(|s| s.bg(theme::surface_hover()))
        .text_size(px(theme::scaled_font(theme::FONT_XS)))
        .text_color(color)
        .child(icon("filter", 14., color))
        .child(label)
        .child(icon(arrow, 14., theme::dimmed()))
        .on_click(cx.listener(focused(Workspace::database_toggle_filters)))
}
