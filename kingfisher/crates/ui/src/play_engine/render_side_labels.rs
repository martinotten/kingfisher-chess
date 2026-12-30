//! Labels and small helpers of one setup side card.

use gpui::{Div, SharedString, Stateful, div, prelude::*, px};
use kingfisher_app::play_engine::{ColourChoice, SetupField, SideSlot, StrengthKind};

use super::translate_errors::colour_name;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr};

pub(super) fn side_heading_row(
    language: Language,
    slot: SideSlot,
    colours: ColourChoice,
    theme: Theme,
) -> Stateful<Div> {
    let slug = side_slug(slot);
    let heading = side_heading(language, slot, colours);
    div()
        .id(SharedString::from(format!("play-side-heading-{slug}")))
        .role(gpui::Role::Heading)
        .aria_level(3)
        .aria_label(heading)
        .text_size(px(theme.text.md))
        .text_color(theme.palette.text)
        .child(heading)
}

pub(super) fn side_heading(
    language: Language,
    slot: SideSlot,
    colours: ColourChoice,
) -> &'static str {
    match (colours, slot) {
        (ColourChoice::FirstWhite, SideSlot::First)
        | (ColourChoice::FirstBlack, SideSlot::Second) => {
            colour_name(language, shakmaty::Color::White)
        }
        (ColourChoice::FirstBlack, SideSlot::First)
        | (ColourChoice::FirstWhite, SideSlot::Second) => {
            colour_name(language, shakmaty::Color::Black)
        }
        (ColourChoice::Random, SideSlot::First) => tr!(language, "play.setup.player_one"),
        (ColourChoice::Random, SideSlot::Second) => tr!(language, "play.setup.player_two"),
    }
}

pub(super) fn name_input_id(slot: SideSlot) -> &'static str {
    match slot {
        SideSlot::First => "play-first-name",
        SideSlot::Second => "play-second-name",
    }
}

pub(super) fn clock_initial_id(slot: SideSlot) -> &'static str {
    match slot {
        SideSlot::First => "play-first-clock-initial",
        SideSlot::Second => "play-second-clock-initial",
    }
}

pub(super) fn clock_increment_id(slot: SideSlot) -> &'static str {
    match slot {
        SideSlot::First => "play-first-clock-increment",
        SideSlot::Second => "play-second-clock-increment",
    }
}

pub(super) fn field_label(theme: Theme, text: &'static str) -> Div {
    div()
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.muted_text)
        .child(text)
}

pub(super) fn side_slug(slot: SideSlot) -> &'static str {
    match slot {
        SideSlot::First => "first",
        SideSlot::Second => "second",
    }
}

pub(super) fn side_field(slot: SideSlot) -> SetupField {
    match slot {
        SideSlot::First => SetupField::FirstPlayer,
        SideSlot::Second => SetupField::SecondPlayer,
    }
}

pub(super) fn clock_field(slot: SideSlot) -> SetupField {
    match slot {
        SideSlot::First => SetupField::FirstClock,
        SideSlot::Second => SetupField::SecondClock,
    }
}

pub(super) fn strength_slug(kind: StrengthKind) -> &'static str {
    match kind {
        StrengthKind::TimeControl => "time",
        StrengthKind::Depth => "depth",
        StrengthKind::Nodes => "nodes",
        StrengthKind::MoveTime => "time-per-move",
    }
}

pub(super) fn strength_kind_label(language: Language, kind: StrengthKind) -> &'static str {
    match kind {
        StrengthKind::TimeControl => tr!(language, "play.setup.strength.time_control"),
        StrengthKind::Depth => tr!(language, "play.setup.strength.depth"),
        StrengthKind::Nodes => tr!(language, "play.setup.strength.nodes"),
        StrengthKind::MoveTime => tr!(language, "play.setup.strength.move_time"),
    }
}

pub(super) fn strength_value_label(language: Language, kind: StrengthKind) -> &'static str {
    match kind {
        StrengthKind::TimeControl => tr!(language, "play.setup.strength.depth_label"),
        StrengthKind::Depth => tr!(language, "play.setup.strength.depth_label"),
        StrengthKind::Nodes => tr!(language, "play.setup.strength.nodes_label"),
        StrengthKind::MoveTime => tr!(language, "play.setup.strength.move_time_seconds_label"),
    }
}
