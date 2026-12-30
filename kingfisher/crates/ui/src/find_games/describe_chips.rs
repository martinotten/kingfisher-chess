use kingfisher_app::filter_games::{GameFilter, PlayerColour, PlayerFilter};
use kingfisher_app::find_games::FindGamesState;
use kingfisher_domain::game_tree::Outcome;

use super::parse_filters::format_date;
use crate::translate_text::{Language, format_integer, tr, tr_args};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ChipAction {
    Player(usize),
    Colour(usize),
    Rating(usize),
    DateFrom,
    DateTo,
    Result,
    Event,
    Text,
    Condition,
}

pub(super) struct Chip {
    pub(super) id: String,
    pub(super) label: String,
    pub(super) action: ChipAction,
}

pub(super) fn chips(state: &FindGamesState, language: Language) -> Vec<Chip> {
    let mut out = Vec::new();
    for (index, player) in state.filter().players.iter().enumerate() {
        push_player_chips(player, index, language, &mut out);
    }
    push_filter_chips(state.filter(), language, &mut out);
    if state.request().condition.is_some() {
        out.push(Chip {
            id: "find-chip-condition".into(),
            label: tr!(language, "find.chip.condition").to_owned(),
            action: ChipAction::Condition,
        });
    }
    out
}

fn push_player_chips(player: &PlayerFilter, index: usize, language: Language, out: &mut Vec<Chip>) {
    if let Some(name) = &player.name {
        out.push(Chip {
            id: format!("find-chip-player-{index}"),
            label: tr_args!(language, "find.chip.player", "value" => name.clone()),
            action: ChipAction::Player(index),
        });
    }
    if player.colour != PlayerColour::Either {
        let colour = if player.colour == PlayerColour::Black {
            tr!(language, "find.filter.colour_black")
        } else {
            tr!(language, "find.filter.colour_white")
        };
        out.push(Chip {
            id: format!("find-chip-colour-{index}"),
            label: tr_args!(language, "find.chip.colour", "value" => colour),
            action: ChipAction::Colour(index),
        });
    }
    if let Some(range) = player.rating {
        out.push(Chip {
            id: format!("find-chip-rating-{index}"),
            label: rating_label(language, range.min, range.max),
            action: ChipAction::Rating(index),
        });
    }
}

fn rating_label(language: Language, min: u16, max: u16) -> String {
    let min = format_integer(language, i64::from(min));
    let max = format_integer(language, i64::from(max));
    tr_args!(language, "find.chip.rating", "min" => min, "max" => max)
}

fn push_filter_chips(filter: &GameFilter, language: Language, out: &mut Vec<Chip>) {
    if let Some(date) = filter.date_from {
        out.push(Chip {
            id: "find-chip-date-from".into(),
            label: tr_args!(language, "find.chip.date_from", "value" => format_date(date)),
            action: ChipAction::DateFrom,
        });
    }
    if let Some(date) = filter.date_to {
        out.push(Chip {
            id: "find-chip-date-to".into(),
            label: tr_args!(language, "find.chip.date_to", "value" => format_date(date)),
            action: ChipAction::DateTo,
        });
    }
    if let Some(result) = filter.result {
        out.push(Chip {
            id: "find-chip-result".into(),
            label: tr_args!(
                language,
                "find.chip.result",
                "value" => outcome_label(result, language)
            ),
            action: ChipAction::Result,
        });
    }
    if let Some(event) = &filter.event {
        out.push(Chip {
            id: "find-chip-event".into(),
            label: tr_args!(language, "find.chip.event", "value" => event.clone()),
            action: ChipAction::Event,
        });
    }
    if let Some(text) = &filter.text {
        out.push(Chip {
            id: "find-chip-text".into(),
            label: tr_args!(language, "find.chip.text", "value" => text.clone()),
            action: ChipAction::Text,
        });
    }
}

pub(super) fn outcome_label(outcome: Outcome, language: Language) -> &'static str {
    match outcome {
        Outcome::WhiteWins => "1-0",
        Outcome::BlackWins => "0-1",
        Outcome::Draw => "½-½",
        Outcome::Unknown => tr!(language, "find.result.unknown"),
    }
}

pub(super) fn player_text(
    name: &Option<String>,
    title: &Option<String>,
    rating: &Option<i32>,
) -> String {
    let name = name.as_deref().unwrap_or("?");
    let title = title
        .as_deref()
        .map_or(String::new(), |value| format!("{value} "));
    match rating {
        Some(rating) => format!("{title}{name} ({rating})"),
        None => format!("{title}{name}"),
    }
}
