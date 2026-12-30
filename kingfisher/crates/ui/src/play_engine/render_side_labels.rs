//! Labels, buttons and small helpers of one setup side card.

use gpui::{Context, Div, SharedString, Stateful, div, prelude::*, px};
use kingfisher_app::play_engine::{
    ClockMode, PlayerForm, SetupEdit, SetupError, SetupField, SideSlot, StrengthKind,
};

use super::PlayEngineView;
use super::render_setup::{Choice, edit_choice};
use super::render_side_form::SideView;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr};

pub(super) fn side_heading_row(
    language: Language,
    slot: SideSlot,
    slug: &'static str,
    theme: Theme,
) -> Stateful<Div> {
    let heading = side_heading(language, slot);
    div()
        .id(SharedString::from(format!("play-side-heading-{slug}")))
        .role(gpui::Role::Heading)
        .aria_level(3)
        .aria_label(heading)
        .text_size(px(theme.text.md))
        .text_color(theme.palette.text)
        .child(heading)
}

pub(super) fn player_buttons(
    view: &SideView<'_>,
    theme: Theme,
    language: Language,
    cx: &mut Context<PlayEngineView>,
) -> Div {
    let _ = theme;
    let slug = view.slug();
    let engine = matches!(view.side.player, PlayerForm::Engine { .. });
    div()
        .flex()
        .flex_wrap()
        .gap(px(theme.spacing.xs))
        .child(edit_choice(
            cx,
            Choice::new(
                format!("play-{slug}-person"),
                tr!(language, "play.setup.player.person"),
                !engine,
            ),
            SetupEdit::UsePerson(view.slot),
        ))
        .child(edit_choice(
            cx,
            Choice::new(
                format!("play-{slug}-engine"),
                tr!(language, "play.setup.player.engine"),
                engine,
            ),
            SetupEdit::UseEngine {
                side: view.slot,
                binary: view.engines.first().map(|item| item.binary.clone()),
            },
        ))
}

pub(super) fn clock_buttons(slot: SideSlot, timed: bool, cx: &mut Context<PlayEngineView>) -> Div {
    let language = Language::current(cx);
    let slug = side_slug(slot);
    div()
        .flex()
        .flex_wrap()
        .gap(px(Theme::current(cx).spacing.xs))
        .child(edit_choice(
            cx,
            Choice::new(
                format!("play-{slug}-clock-timed"),
                tr!(language, "play.setup.clock.timed"),
                timed,
            ),
            SetupEdit::SetClockMode(slot, ClockMode::Timed),
        ))
        .child(edit_choice(
            cx,
            Choice::new(
                format!("play-{slug}-clock-unlimited"),
                tr!(language, "play.setup.clock.unlimited"),
                !timed,
            ),
            SetupEdit::SetClockMode(slot, ClockMode::Unlimited),
        ))
}

pub(super) fn side_heading(language: Language, slot: SideSlot) -> &'static str {
    match slot {
        SideSlot::First => tr!(language, "play.setup.first_side"),
        SideSlot::Second => tr!(language, "play.setup.second_side"),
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

pub(super) fn problem_at(problems: &[SetupError], field: SetupField) -> Option<&SetupError> {
    problems.iter().find(|error| error.field == field)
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
        StrengthKind::TimeControl | StrengthKind::Depth => {
            tr!(language, "play.setup.strength.depth_label")
        }
        StrengthKind::Nodes => tr!(language, "play.setup.strength.nodes_label"),
        StrengthKind::MoveTime => tr!(language, "play.setup.strength.move_time_label"),
    }
}
