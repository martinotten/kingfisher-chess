use gpui::Context;
use kingfisher_app::filter_games::{
    BoardCondition, GameFilter, PartialDate, PlayerColour, PlayerFilter, RatingRange,
};
use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess};

use super::describe_chips::ChipAction;
use super::{FilterField, FindGamesEvent, FindGamesView};
use crate::translate_text::{Language, tr};
use kingfisher_domain::game_tree::Outcome;

impl FindGamesView {
    pub(super) fn on_input_changed(
        &mut self,
        field: FilterField,
        _text: String,
        cx: &mut Context<Self>,
    ) {
        if field == FilterField::Condition {
            let input = self.condition_input.read(cx).text();
            if !input.trim().is_empty() {
                let ok = parse_condition(input.trim()).is_ok();
                self.condition_input.update(cx, |input, cx| {
                    input.set_validation(
                        (!ok).then(|| {
                            gpui::SharedString::from(tr!(
                                Language::current(cx),
                                "find.filter.invalid_condition"
                            ))
                        }),
                        cx,
                    );
                });
            } else {
                self.condition_input.update(cx, |input, cx| {
                    input.set_validation(None, cx);
                });
            }
        }
        self.emit_inputs(cx);
    }

    fn parse_and_clear(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(GameFilter, Option<BoardCondition>)> {
        let language = Language::current(cx);
        let player = self.player_input.read(cx).text().trim().to_owned();
        let min_text = self.min_elo_input.read(cx).text().trim().to_owned();
        let max_text = self.max_elo_input.read(cx).text().trim().to_owned();
        let from_text = self.date_from_input.read(cx).text().trim().to_owned();
        let to_text = self.date_to_input.read(cx).text().trim().to_owned();
        let event = self.event_input.read(cx).text().trim().to_owned();
        let text = self.text_input.read(cx).text().trim().to_owned();
        let condition_text = self.condition_input.read(cx).text().trim().to_owned();
        let state = self.state.as_ref()?;
        let base = state.request().clone();
        let colour = base
            .filter
            .players
            .first()
            .map_or(PlayerColour::Either, |item| item.colour);
        let result = base.filter.result;

        let parse_rating = |value: &str| -> Result<Option<u16>, ()> {
            if value.is_empty() {
                Ok(None)
            } else {
                value.parse::<u16>().map(Some).map_err(|_| ())
            }
        };
        let min = match parse_rating(&min_text) {
            Ok(value) => value,
            Err(()) => {
                self.max_elo_input.update(cx, |_, cx| cx.notify());
                self.min_elo_input.update(cx, |input, cx| {
                    input.set_validation(
                        Some(gpui::SharedString::from(tr!(
                            language,
                            "find.filter.invalid_rating"
                        ))),
                        cx,
                    );
                });
                return None;
            }
        };
        let max = match parse_rating(&max_text) {
            Ok(value) => value,
            Err(()) => {
                self.max_elo_input.update(cx, |input, cx| {
                    input.set_validation(
                        Some(gpui::SharedString::from(tr!(
                            language,
                            "find.filter.invalid_rating"
                        ))),
                        cx,
                    );
                });
                return None;
            }
        };
        if let (Some(low), Some(high)) = (min, max)
            && low > high
        {
            self.max_elo_input.update(cx, |input, cx| {
                input.set_validation(
                    Some(gpui::SharedString::from(tr!(
                        language,
                        "find.filter.invalid_rating"
                    ))),
                    cx,
                );
            });
            return None;
        }
        self.min_elo_input
            .update(cx, |input, cx| input.set_validation(None, cx));
        self.max_elo_input
            .update(cx, |input, cx| input.set_validation(None, cx));

        let parse_date = |value: &str| -> Result<Option<PartialDate>, ()> {
            if value.is_empty() {
                Ok(None)
            } else {
                PartialDate::parse(value).map(Some).map_err(|_| ())
            }
        };
        let date_from = match parse_date(&from_text) {
            Ok(value) => value,
            Err(()) => {
                self.date_from_input.update(cx, |input, cx| {
                    input.set_validation(
                        Some(gpui::SharedString::from(tr!(
                            language,
                            "find.filter.invalid_date"
                        ))),
                        cx,
                    );
                });
                return None;
            }
        };
        let date_to = match parse_date(&to_text) {
            Ok(value) => value,
            Err(()) => {
                self.date_to_input.update(cx, |input, cx| {
                    input.set_validation(
                        Some(gpui::SharedString::from(tr!(
                            language,
                            "find.filter.invalid_date"
                        ))),
                        cx,
                    );
                });
                return None;
            }
        };
        self.date_from_input
            .update(cx, |input, cx| input.set_validation(None, cx));
        self.date_to_input
            .update(cx, |input, cx| input.set_validation(None, cx));

        let condition = if condition_text.is_empty() {
            self.condition_input
                .update(cx, |input, cx| input.set_validation(None, cx));
            None
        } else {
            match parse_condition(&condition_text) {
                Ok(condition) => {
                    self.condition_input
                        .update(cx, |input, cx| input.set_validation(None, cx));
                    condition
                }
                Err(()) => {
                    self.condition_input.update(cx, |input, cx| {
                        input.set_validation(
                            Some(gpui::SharedString::from(tr!(
                                language,
                                "find.filter.invalid_condition"
                            ))),
                            cx,
                        );
                    });
                    return None;
                }
            }
        };

        let mut filter = GameFilter {
            result,
            date_from,
            date_to,
            event: (!event.is_empty()).then_some(event),
            text: (!text.is_empty()).then_some(text),
            ..GameFilter::default()
        };
        let rating = match (min, max) {
            (None, None) => None,
            (low, high) => Some(RatingRange {
                min: low.unwrap_or(0),
                max: high.unwrap_or(u16::MAX),
            }),
        };
        if !player.is_empty() || rating.is_some() {
            filter.players.push(PlayerFilter {
                name: (!player.is_empty()).then_some(player),
                colour,
                rating,
            });
        }
        Some((filter, condition))
    }

    pub(super) fn emit_inputs(&mut self, cx: &mut Context<Self>) {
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
        self.emit(FindGamesEvent::Query(request), cx);
    }

    pub(super) fn cycle_colour(&mut self, cx: &mut Context<Self>) {
        let Some((mut filter, condition)) = self.parse_and_clear(cx) else {
            return;
        };
        let Some(first) = filter.players.first_mut() else {
            return;
        };
        first.colour = match first.colour {
            PlayerColour::Either => PlayerColour::White,
            PlayerColour::White => PlayerColour::Black,
            PlayerColour::Black => PlayerColour::Either,
        };
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let mut request = state.request().clone();
        request.filter = filter;
        request.condition = condition;
        request.after = None;
        self.emit(FindGamesEvent::Query(request), cx);
    }

    pub(super) fn cycle_result(&mut self, cx: &mut Context<Self>) {
        let Some((mut filter, condition)) = self.parse_and_clear(cx) else {
            return;
        };
        filter.result = match filter.result {
            None => Some(Outcome::WhiteWins),
            Some(Outcome::WhiteWins) => Some(Outcome::BlackWins),
            Some(Outcome::BlackWins) => Some(Outcome::Draw),
            Some(Outcome::Draw) => Some(Outcome::Unknown),
            Some(Outcome::Unknown) => None,
        };
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let mut request = state.request().clone();
        request.filter = filter;
        request.condition = condition;
        request.after = None;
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
        self.condition_input
            .update(cx, |input, cx| input.set_text("", cx));
        self.emit(FindGamesEvent::Query(request), cx);
    }

    pub(super) fn clear_chip(&mut self, action: ChipAction, cx: &mut Context<Self>) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let mut request = state.request().clone();
        match action {
            ChipAction::Player(index) => {
                if index < request.filter.players.len() {
                    request.filter.players.remove(index);
                }
            }
            ChipAction::Colour(index) => {
                if let Some(player) = request.filter.players.get_mut(index) {
                    player.colour = PlayerColour::Either;
                }
            }
            ChipAction::Rating(index) => {
                if let Some(player) = request.filter.players.get_mut(index) {
                    player.rating = None;
                    if player.name.is_none() {
                        request.filter.players.remove(index);
                    }
                }
            }
            ChipAction::DateFrom => request.filter.date_from = None,
            ChipAction::DateTo => request.filter.date_to = None,
            ChipAction::Result => request.filter.result = None,
            ChipAction::Event => request.filter.event = None,
            ChipAction::Text => request.filter.text = None,
            ChipAction::Condition => {
                request.condition = None;
                self.condition_input
                    .update(cx, |input, cx| input.set_text("", cx));
            }
        }
        request.after = None;
        self.emit(FindGamesEvent::Query(request), cx);
    }
}

pub(super) fn format_date(date: PartialDate) -> String {
    let year = date
        .year
        .map_or_else(|| "????".to_owned(), |value| format!("{value:04}"));
    let month = date
        .month
        .map_or_else(|| "??".to_owned(), |value| format!("{value:02}"));
    let day = date
        .day
        .map_or_else(|| "??".to_owned(), |value| format!("{value:02}"));
    format!("{year}.{month}.{day}")
}

fn parse_condition(text: &str) -> Result<Option<BoardCondition>, ()> {
    let fen = Fen::from_ascii(text.as_bytes()).map_err(|_| ())?;
    let position = fen
        .into_position::<Chess>(CastlingMode::Standard)
        .map_err(|_| ())?;
    Ok(Some(BoardCondition::Exact(position)))
}
