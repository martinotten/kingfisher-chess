use gpui::{Context, Entity, SharedString};
use kingfisher_app::filter_games::{
    BoardCondition, GameFilter, PartialDate, PlayerColour, PlayerFilter, RatingRange,
};
use kingfisher_app::find_games::PositionMatch;
use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess};

use super::super::FindGamesView;
use super::super::describe_chips::ChipAction;
use crate::enter_text::TextInputView;

pub(super) struct Draft {
    pub(super) player: String,
    pub(super) min: String,
    pub(super) max: String,
    pub(super) from: String,
    pub(super) to: String,
    pub(super) event: String,
    pub(super) text: String,
    pub(super) condition: String,
}

#[derive(Clone, Copy)]
pub(super) struct FilterValues {
    pub(super) min: Option<u16>,
    pub(super) max: Option<u16>,
    pub(super) date_from: Option<PartialDate>,
    pub(super) date_to: Option<PartialDate>,
}

pub(super) fn apply_validation(
    entity: &Entity<TextInputView>,
    validation: Option<String>,
    cx: &mut Context<FindGamesView>,
) {
    entity.update(cx, |input, cx| {
        input.set_validation(validation.map(SharedString::from), cx);
    });
}

pub(super) fn parse_rating(value: &str) -> Result<Option<u16>, ()> {
    if value.is_empty() {
        Ok(None)
    } else {
        value.parse::<u16>().map(Some).map_err(|_| ())
    }
}

pub(super) fn parse_date(value: &str) -> Result<Option<PartialDate>, ()> {
    if value.is_empty() {
        Ok(None)
    } else {
        PartialDate::parse(value).map(Some).map_err(|_| ())
    }
}

pub(super) fn build_filter(base: &GameFilter, draft: &Draft, values: FilterValues) -> GameFilter {
    let mut filter = GameFilter {
        result: base.result,
        date_from: values.date_from,
        date_to: values.date_to,
        event: (!draft.event.is_empty()).then(|| draft.event.clone()),
        text: (!draft.text.is_empty()).then(|| draft.text.clone()),
        ..GameFilter::default()
    };
    let rating = match (values.min, values.max) {
        (None, None) => None,
        (low, high) => Some(RatingRange {
            min: low.unwrap_or(0),
            max: high.unwrap_or(u16::MAX),
        }),
    };
    if !draft.player.is_empty() || rating.is_some() {
        let colour = base
            .players
            .first()
            .map_or(PlayerColour::Either, |item| item.colour);
        filter.players.push(PlayerFilter {
            name: (!draft.player.is_empty()).then(|| draft.player.clone()),
            colour,
            rating,
        });
    }
    filter
}

pub(super) fn next_colour(colour: PlayerColour) -> PlayerColour {
    match colour {
        PlayerColour::Either => PlayerColour::White,
        PlayerColour::White => PlayerColour::Black,
        PlayerColour::Black => PlayerColour::Either,
    }
}

pub(super) fn clear_chip_filter(
    request: &mut kingfisher_app::find_games::FindGamesRequest,
    action: ChipAction,
) {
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
        ChipAction::Rating(index) => clear_rating(&mut request.filter, index),
        ChipAction::DateFrom => request.filter.date_from = None,
        ChipAction::DateTo => request.filter.date_to = None,
        ChipAction::Result => request.filter.result = None,
        ChipAction::Event => request.filter.event = None,
        ChipAction::Text => request.filter.text = None,
        ChipAction::Condition => request.condition = None,
    }
}

fn clear_rating(filter: &mut GameFilter, index: usize) {
    let Some(player) = filter.players.get_mut(index) else {
        return;
    };
    player.rating = None;
    if player.name.is_none() {
        filter.players.remove(index);
    }
}

pub(super) fn search_value(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_owned())
}

pub(crate) fn format_date(date: PartialDate) -> String {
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

pub(super) fn parse_position(text: &str) -> Result<Chess, ()> {
    let fen = Fen::from_ascii(text.as_bytes()).map_err(|_| ())?;
    fen.into_position::<Chess>(CastlingMode::Standard)
        .map_err(|_| ())
}

pub(super) fn parse_condition(
    text: &str,
    match_mode: PositionMatch,
) -> Result<Option<BoardCondition>, ()> {
    Ok(Some(match_mode.condition(&parse_position(text)?)))
}
