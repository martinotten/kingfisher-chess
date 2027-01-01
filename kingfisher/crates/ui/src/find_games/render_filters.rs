use gpui::{ClickEvent, Context, Entity, Stateful, div, prelude::*, px};
use kingfisher_app::filter_games::PlayerColour;
use kingfisher_app::find_games::FindGamesState;

use super::describe_chips::chips;
use super::{FilterField, FindGamesEvent, FindGamesView};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, format_integer, tr, tr_args};

struct FieldSpec<'a> {
    id: &'static str,
    label: String,
    input: &'a Entity<TextInputView>,
}

fn render_field(theme: Theme, spec: FieldSpec<'_>) -> Stateful<gpui::Div> {
    let debug_id = spec.id;
    div()
        .id(spec.id)
        .debug_selector(move || debug_id.to_owned())
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w(px(theme.grow(124.0)))
        .flex_none()
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(spec.label),
        )
        .child(spec.input.clone())
}

fn filter_bar_box(theme: Theme) -> Stateful<gpui::Div> {
    div()
        .id("find-filter-bar")
        .debug_selector(|| "find-filter-bar".to_owned())
        .flex()
        .flex_col()
        .gap(px(theme.spacing.sm))
        .w_full()
        .min_w_0()
}

fn controls_row(theme: Theme) -> gpui::Div {
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .items_end()
        .gap(px(theme.spacing.sm))
        .w_full()
        .min_w_0()
}

fn labelled_group(theme: Theme, label: gpui::Div, control: impl IntoElement) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .child(label)
        .child(control)
}

fn group_label(text: String, theme: Theme) -> gpui::Div {
    div()
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.muted_text)
        .child(text)
}

fn field_spec<'a>(
    view: &'a FindGamesView,
    language: Language,
    field: FilterField,
) -> FieldSpec<'a> {
    let (id, label, input) = match field {
        FilterField::Player => (
            "find-field-player",
            tr!(language, "find.filter.player"),
            &view.player_input,
        ),
        FilterField::MinElo => (
            "find-field-min-elo",
            tr!(language, "find.filter.min_elo"),
            &view.min_elo_input,
        ),
        FilterField::MaxElo => (
            "find-field-max-elo",
            tr!(language, "find.filter.max_elo"),
            &view.max_elo_input,
        ),
        FilterField::DateFrom => (
            "find-field-date-from",
            tr!(language, "find.filter.date_from"),
            &view.date_from_input,
        ),
        FilterField::DateTo => (
            "find-field-date-to",
            tr!(language, "find.filter.date_to"),
            &view.date_to_input,
        ),
        FilterField::Event => (
            "find-field-event",
            tr!(language, "find.filter.event"),
            &view.event_input,
        ),
        FilterField::Text => (
            "find-field-text",
            tr!(language, "find.filter.text"),
            &view.text_input,
        ),
        FilterField::Condition => (
            "find-field-condition",
            tr!(language, "find.filter.condition"),
            &view.condition_input,
        ),
    };
    FieldSpec {
        id,
        label: label.to_owned(),
        input,
    }
}

pub(super) fn hidden_filter_count(state: &FindGamesState) -> usize {
    let filter = state.filter();
    let mut count = 0;
    if filter
        .players
        .iter()
        .any(|player| player.colour != PlayerColour::Either)
    {
        count += 1;
    }
    if filter.event.is_some() {
        count += 1;
    }
    if filter.text.is_some() {
        count += 1;
    }
    if state.request().condition.is_some() {
        count += 1;
    }
    count
}

pub(super) fn more_filters_label(language: Language, count: usize) -> String {
    if count == 0 {
        tr!(language, "find.filter.more").to_owned()
    } else {
        tr_args!(
            language,
            "find.filter.more_count",
            "count" => format_integer(language, count.min(i64::MAX as usize) as i64)
        )
    }
}

pub(super) fn chip_button_label(label: &str) -> String {
    format!("{label} ×")
}

impl FindGamesView {
    pub(super) fn render_filter_bar(
        &self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let controls = controls_row(theme)
            .child(render_field(
                theme,
                field_spec(self, language, FilterField::Player),
            ))
            .child(render_field(
                theme,
                field_spec(self, language, FilterField::MinElo),
            ))
            .child(render_field(
                theme,
                field_spec(self, language, FilterField::MaxElo),
            ))
            .child(render_field(
                theme,
                field_spec(self, language, FilterField::DateFrom),
            ))
            .child(render_field(
                theme,
                field_spec(self, language, FilterField::DateTo),
            ))
            .child(self.render_result_control(language, theme))
            .child(self.render_more_button(language, state, cx));
        let mut bar = filter_bar_box(theme).child(controls);
        if self.filters_expanded {
            bar = bar.child(self.render_more_controls(state, cx));
        }
        if let Some(chips) = self.render_chips(state, cx) {
            bar = bar.child(chips);
        }
        bar
    }

    fn render_more_button(
        &self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let count = hidden_filter_count(state);
        Button::new(
            "find-more-filters",
            more_filters_label(language, count),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.filters_expanded = !view.filters_expanded;
            cx.notify();
        }))
        .render(cx)
    }

    fn render_more_controls(&self, state: &FindGamesState, cx: &mut Context<Self>) -> gpui::Div {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        controls_row(theme)
            .child(self.render_colour_control(theme, state, cx))
            .child(render_field(
                theme,
                field_spec(self, language, FilterField::Event),
            ))
            .child(render_field(
                theme,
                field_spec(self, language, FilterField::Text),
            ))
            .child(render_field(
                theme,
                field_spec(self, language, FilterField::Condition),
            ))
            .child(self.render_position_controls(theme, language, cx))
    }

    fn render_colour_control(
        &self,
        theme: Theme,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let language = Language::current(cx);
        let colour = state
            .filter()
            .players
            .first()
            .map_or(PlayerColour::Either, |item| item.colour);
        let label = match colour {
            PlayerColour::Either => tr!(language, "find.filter.colour_either"),
            PlayerColour::White => tr!(language, "find.filter.colour_white"),
            PlayerColour::Black => tr!(language, "find.filter.colour_black"),
        };
        let button = Button::new("find-filter-colour", label, ButtonKind::Secondary)
            .disabled(state.filter().players.is_empty())
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.cycle_colour(cx)))
            .render(cx);
        labelled_group(
            theme,
            group_label(tr!(language, "find.filter.colour").to_owned(), theme),
            button,
        )
    }

    fn render_result_control(&self, language: Language, theme: Theme) -> gpui::Div {
        labelled_group(
            theme,
            group_label(tr!(language, "find.filter.result").to_owned(), theme),
            self.result_select.clone(),
        )
    }

    fn render_position_controls(
        &self,
        theme: Theme,
        language: Language,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let button = Button::new(
            "find-use-board-position",
            tr!(language, "find.filter.use_board_position"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit(FindGamesEvent::UseBoardPosition(view.position_match), cx);
        }))
        .render(cx);
        labelled_group(
            theme,
            group_label(
                tr!(language, "find.filter.position_match").to_owned(),
                theme,
            ),
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(theme.spacing.xs))
                .child(self.position_select.clone())
                .child(button),
        )
    }

    fn render_chips(
        &self,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let active = chips(state, language);
        if active.is_empty() {
            return None;
        }
        let mut row = div()
            .id("find-chips")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0();
        for chip in active {
            let action = chip.action;
            let button = Button::new(chip.id, chip_button_label(&chip.label), ButtonKind::Quiet)
                .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                    view.clear_chip(action, cx);
                }))
                .render(cx);
            row = row.child(button);
        }
        let clear = Button::new(
            "find-chips-clear",
            tr!(language, "find.filter.clear_all"),
            ButtonKind::Quiet,
        )
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.clear_all(cx)))
        .render(cx);
        Some(row.child(clear))
    }
}
