use gpui::{ClickEvent, Context, Entity, Stateful, div, prelude::*, px};
use kingfisher_app::filter_games::PlayerColour;
use kingfisher_app::find_games::FindGamesState;

use super::FindGamesView;
use super::describe_chips::{chips, outcome_label};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

impl FindGamesView {
    fn render_filter_field(
        &self,
        _language: Language,
        theme: Theme,
        id: &'static str,
        label: &str,
        input: &Entity<TextInputView>,
    ) -> Stateful<gpui::Div> {
        div()
            .id(id)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w(px(124.0))
            .flex_none()
            .child(
                div()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(label.to_owned()),
            )
            .child(input.clone())
    }

    pub(super) fn render_filter_bar(
        &self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let colour = state
            .filter()
            .players
            .first()
            .map_or(PlayerColour::Either, |item| item.colour);
        let colour_label = match colour {
            PlayerColour::Either => tr!(language, "find.filter.colour_either"),
            PlayerColour::White => tr!(language, "find.filter.colour_white"),
            PlayerColour::Black => tr!(language, "find.filter.colour_black"),
        };
        let colour_enabled = !state.filter().players.is_empty();
        let colour_button = Button::new("find-filter-colour", colour_label, ButtonKind::Secondary)
            .disabled(!colour_enabled)
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.cycle_colour(cx)))
            .render(cx);
        let result_label = state.filter().result.map_or_else(
            || tr!(language, "find.filter.result_any"),
            |result| outcome_label(result, language),
        );
        let result_button = Button::new("find-filter-result", result_label, ButtonKind::Secondary)
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.cycle_result(cx)))
            .render(cx);
        let mut bar = div()
            .id("find-filter-bar")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_end()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .child(self.render_filter_field(
                language,
                theme,
                "find-field-player",
                tr!(language, "find.filter.player"),
                &self.player_input,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.xs))
                    .child(
                        div()
                            .text_size(px(theme.text.xs))
                            .text_color(theme.palette.muted_text)
                            .child(tr!(language, "find.filter.colour")),
                    )
                    .child(colour_button),
            )
            .child(self.render_filter_field(
                language,
                theme,
                "find-field-min-elo",
                tr!(language, "find.filter.min_elo"),
                &self.min_elo_input,
            ))
            .child(self.render_filter_field(
                language,
                theme,
                "find-field-max-elo",
                tr!(language, "find.filter.max_elo"),
                &self.max_elo_input,
            ))
            .child(self.render_filter_field(
                language,
                theme,
                "find-field-date-from",
                tr!(language, "find.filter.date_from"),
                &self.date_from_input,
            ))
            .child(self.render_filter_field(
                language,
                theme,
                "find-field-date-to",
                tr!(language, "find.filter.date_to"),
                &self.date_to_input,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.xs))
                    .child(
                        div()
                            .text_size(px(theme.text.xs))
                            .text_color(theme.palette.muted_text)
                            .child(tr!(language, "find.filter.result")),
                    )
                    .child(result_button),
            )
            .child(self.render_filter_field(
                language,
                theme,
                "find-field-event",
                tr!(language, "find.filter.event"),
                &self.event_input,
            ))
            .child(self.render_filter_field(
                language,
                theme,
                "find-field-text",
                tr!(language, "find.filter.text"),
                &self.text_input,
            ))
            .child(self.render_filter_field(
                language,
                theme,
                "find-field-condition",
                tr!(language, "find.filter.condition"),
                &self.condition_input,
            ));
        let active = chips(state, language);
        if !active.is_empty() {
            let mut chip_row = div()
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
                chip_row = chip_row.child(button);
            }
            let clear = Button::new(
                "find-chips-clear",
                tr!(language, "find.filter.clear_all"),
                ButtonKind::Quiet,
            )
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| view.clear_all(cx)))
            .render(cx);
            bar = bar.child(chip_row.child(clear));
        }
        bar
    }
}
