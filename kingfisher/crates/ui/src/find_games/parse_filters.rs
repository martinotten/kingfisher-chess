use gpui::Context;
use kingfisher_app::filter_games::{BoardCondition, GameFilter, PartialDate};
use kingfisher_app::find_games::PositionMatch;

use self::parse_filter_parts::{
    Draft, FilterValues, apply_validation, build_filter, clear_chip_filter, next_colour,
    parse_condition, parse_date, parse_position, parse_rating, search_value,
};
use super::describe_chips::ChipAction;

mod parse_filter_parts;
pub(super) use self::parse_filter_parts::format_date;
use super::{FilterField, FindGamesEvent, FindGamesView};
use crate::translate_text::{Language, tr};

impl FindGamesView {
    pub(super) fn on_input_changed(
        &mut self,
        field: FilterField,
        _text: String,
        cx: &mut Context<Self>,
    ) {
        if field == FilterField::Condition {
            self.validate_condition_input(cx);
        }
        self.emit_filter(cx, false);
    }

    pub(super) fn submit_inputs(&mut self, cx: &mut Context<Self>) {
        self.emit_filter(cx, true);
    }

    pub(super) fn note_search_event(&mut self, event: FindGamesEvent, cx: &mut Context<Self>) {
        match &event {
            FindGamesEvent::PlayerSearch(text) => {
                self.pending_player_echo = Some(search_value(text));
            }
            FindGamesEvent::TournamentSearch(text) => {
                self.pending_tournament_echo = Some(search_value(text));
            }
            _ => {}
        }
        self.emit(event, cx);
    }

    fn validate_condition_input(&self, cx: &mut Context<Self>) {
        let text = self.condition_input.read(cx).text();
        let language = Language::current(cx);
        let validation = if text.trim().is_empty() {
            None
        } else if parse_position(text.trim()).is_err() {
            Some(tr!(language, "find.filter.invalid_condition").to_owned())
        } else {
            None
        };
        apply_validation(&self.condition_input, validation, cx);
    }

    fn read_draft(&self, cx: &Context<Self>) -> Draft {
        Draft {
            player: self.player_input.read(cx).text().trim().to_owned(),
            min: self.min_elo_input.read(cx).text().trim().to_owned(),
            max: self.max_elo_input.read(cx).text().trim().to_owned(),
            from: self.date_from_input.read(cx).text().trim().to_owned(),
            to: self.date_to_input.read(cx).text().trim().to_owned(),
            event: self.event_input.read(cx).text().trim().to_owned(),
            text: self.text_input.read(cx).text().trim().to_owned(),
            condition: self.condition_input.read(cx).text().trim().to_owned(),
        }
    }

    fn parse_and_clear(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(GameFilter, Option<BoardCondition>)> {
        let draft = self.read_draft(cx);
        let language = Language::current(cx);
        let base = self.state.as_ref()?.request().clone();
        let (min, max) = self.parse_ratings(&draft, language, cx)?;
        let (date_from, date_to) = self.parse_dates(&draft, language, cx)?;
        let condition = self.parse_condition_field(&draft, language, cx)?;
        let values = FilterValues {
            min,
            max,
            date_from,
            date_to,
        };
        Some((build_filter(&base.filter, &draft, values), condition))
    }

    fn parse_ratings(
        &self,
        draft: &Draft,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Option<(Option<u16>, Option<u16>)> {
        let min = match parse_rating(&draft.min) {
            Ok(value) => value,
            Err(()) => {
                apply_validation(
                    &self.min_elo_input,
                    Some(tr!(language, "find.filter.invalid_rating").to_owned()),
                    cx,
                );
                return None;
            }
        };
        let max = match parse_rating(&draft.max) {
            Ok(value) => value,
            Err(()) => {
                apply_validation(
                    &self.max_elo_input,
                    Some(tr!(language, "find.filter.invalid_rating").to_owned()),
                    cx,
                );
                return None;
            }
        };
        if let (Some(low), Some(high)) = (min, max)
            && low > high
        {
            apply_validation(
                &self.max_elo_input,
                Some(tr!(language, "find.filter.invalid_rating").to_owned()),
                cx,
            );
            return None;
        }
        apply_validation(&self.min_elo_input, None, cx);
        apply_validation(&self.max_elo_input, None, cx);
        Some((min, max))
    }

    fn parse_dates(
        &self,
        draft: &Draft,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Option<(Option<PartialDate>, Option<PartialDate>)> {
        let from = match parse_date(&draft.from) {
            Ok(value) => value,
            Err(()) => {
                apply_validation(
                    &self.date_from_input,
                    Some(tr!(language, "find.filter.invalid_date").to_owned()),
                    cx,
                );
                return None;
            }
        };
        let to = match parse_date(&draft.to) {
            Ok(value) => value,
            Err(()) => {
                apply_validation(
                    &self.date_to_input,
                    Some(tr!(language, "find.filter.invalid_date").to_owned()),
                    cx,
                );
                return None;
            }
        };
        apply_validation(&self.date_from_input, None, cx);
        apply_validation(&self.date_to_input, None, cx);
        Some((from, to))
    }

    fn parse_condition_field(
        &self,
        draft: &Draft,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Option<Option<BoardCondition>> {
        if draft.condition.is_empty() {
            apply_validation(&self.condition_input, None, cx);
            return Some(None);
        }
        match parse_condition(&draft.condition, self.position_match) {
            Ok(condition) => {
                apply_validation(&self.condition_input, None, cx);
                Some(condition)
            }
            Err(()) => {
                apply_validation(
                    &self.condition_input,
                    Some(tr!(language, "find.filter.invalid_condition").to_owned()),
                    cx,
                );
                None
            }
        }
    }

    pub(super) fn emit_filter(&mut self, cx: &mut Context<Self>, immediate: bool) {
        let Some((filter, condition)) = self.parse_and_clear(cx) else {
            return;
        };
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let mut request = state.request().clone();
        request.filter = filter;
        request.condition = condition;
        request.after = None;
        if immediate {
            self.pending_filter_echo = None;
            self.emit(FindGamesEvent::Query(request), cx);
        } else {
            let key = super::FilterKey::new(state.database(), &request);
            self.pending_filter_echo = Some(key);
            self.emit(FindGamesEvent::FilterEdited(request), cx);
        }
    }

    pub(super) fn choose_result(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some((mut filter, condition)) = self.parse_and_clear(cx) else {
            return;
        };
        filter.result = super::create_view::choice_for_result(index);
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let mut request = state.request().clone();
        request.filter = filter;
        request.condition = condition;
        request.after = None;
        self.pending_filter_echo = None;
        self.emit(FindGamesEvent::Query(request), cx);
    }

    pub(super) fn choose_position(&mut self, index: usize, cx: &mut Context<Self>) {
        self.position_match = if index == 1 {
            PositionMatch::Contained
        } else {
            PositionMatch::Exact
        };
        self.emit_filter(cx, true);
    }

    pub(super) fn cycle_colour(&mut self, cx: &mut Context<Self>) {
        let Some((mut filter, condition)) = self.parse_and_clear(cx) else {
            return;
        };
        let Some(first) = filter.players.first_mut() else {
            return;
        };
        first.colour = next_colour(first.colour);
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let mut request = state.request().clone();
        request.filter = filter;
        request.condition = condition;
        request.after = None;
        self.pending_filter_echo = None;
        self.emit(FindGamesEvent::Query(request), cx);
    }

    pub(super) fn clear_all(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let mut request = state.request().clone();
        request.filter = GameFilter::default();
        request.condition = None;
        request.after = None;
        self.pending_filter_echo = None;
        self.condition_input
            .update(cx, |input, cx| input.set_text("", cx));
        self.emit(FindGamesEvent::Query(request), cx);
    }

    pub(super) fn clear_chip(&mut self, action: ChipAction, cx: &mut Context<Self>) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let mut request = state.request().clone();
        clear_chip_filter(&mut request, action);
        if action == ChipAction::Condition {
            self.condition_input
                .update(cx, |input, cx| input.set_text("", cx));
        }
        request.after = None;
        self.pending_filter_echo = None;
        self.emit(FindGamesEvent::Query(request), cx);
    }
}
