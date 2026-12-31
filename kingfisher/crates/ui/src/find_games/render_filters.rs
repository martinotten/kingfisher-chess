use gpui::{ClickEvent, Context, Entity, Stateful, div, prelude::*, px};
use kingfisher_app::filter_games::PlayerColour;
use kingfisher_app::find_games::FindGamesState;

use super::describe_chips::chips;
use super::{FindGamesEvent, FindGamesView};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

struct FieldSpec<'a> {
    id: &'static str,
    label: String,
    input: &'a Entity<TextInputView>,
}

fn render_field(language: Language, theme: Theme, spec: FieldSpec<'_>) -> Stateful<gpui::Div> {
    let _ = language;
    div()
        .id(spec.id)
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w(px(124.0))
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

fn field_specs<'a>(view: &'a FindGamesView, language: Language) -> [FieldSpec<'a>; 8] {
    [
        FieldSpec {
            id: "find-field-player",
            label: tr!(language, "find.filter.player").to_owned(),
            input: &view.player_input,
        },
        FieldSpec {
            id: "find-field-min-elo",
            label: tr!(language, "find.filter.min_elo").to_owned(),
            input: &view.min_elo_input,
        },
        FieldSpec {
            id: "find-field-max-elo",
            label: tr!(language, "find.filter.max_elo").to_owned(),
            input: &view.max_elo_input,
        },
        FieldSpec {
            id: "find-field-date-from",
            label: tr!(language, "find.filter.date_from").to_owned(),
            input: &view.date_from_input,
        },
        FieldSpec {
            id: "find-field-date-to",
            label: tr!(language, "find.filter.date_to").to_owned(),
            input: &view.date_to_input,
        },
        FieldSpec {
            id: "find-field-event",
            label: tr!(language, "find.filter.event").to_owned(),
            input: &view.event_input,
        },
        FieldSpec {
            id: "find-field-text",
            label: tr!(language, "find.filter.text").to_owned(),
            input: &view.text_input,
        },
        FieldSpec {
            id: "find-field-condition",
            label: tr!(language, "find.filter.condition").to_owned(),
            input: &view.condition_input,
        },
    ]
}

impl FindGamesView {
    pub(super) fn render_filter_bar(
        &self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let mut bar = filter_bar_box(theme)
            .child(self.render_fields(language, theme))
            .child(self.render_colour_control(theme, state, cx))
            .child(self.render_result_control(language, theme))
            .child(self.render_position_controls(theme, language, cx));
        if let Some(chips) = self.render_chips(state, cx) {
            bar = bar.child(chips);
        }
        bar
    }

    fn render_fields(&self, language: Language, theme: Theme) -> gpui::Div {
        let fields = field_specs(self, language);
        let mut row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(px(theme.spacing.sm));
        for spec in fields {
            row = row.child(render_field(language, theme, spec));
        }
        row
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
            let button = Button::new(chip.id, chip.label, ButtonKind::Quiet)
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
