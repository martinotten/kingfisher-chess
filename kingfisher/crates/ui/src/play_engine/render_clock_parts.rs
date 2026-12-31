//! Pieces of the clock section: presets, fields and side titles.

use gpui::{Context, Div, div, prelude::*, px};
use kingfisher_app::play_engine::SideSlot;

use super::PlayEngineView;
use super::render_clock::{matches_preset, preset_button, presets};
use super::render_setup::{SetupState, input_wrap};
use super::render_side_labels::{clock_increment_id, clock_initial_id, side_heading};
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr};

pub(super) fn side_title(
    language: Language,
    theme: Theme,
    slot: SideSlot,
    colours: kingfisher_app::play_engine::ColourChoice,
) -> Div {
    div()
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.text)
        .child(side_heading(language, slot, colours))
}

pub(super) fn preset_rows(
    slot: SideSlot,
    state: &SetupState<'_>,
    cx: &mut Context<PlayEngineView>,
) -> Div {
    let theme = Theme::current(cx);
    let clock = &state.form.side(slot).clock;
    let mut row = div().flex().flex_wrap().gap(px(theme.spacing.xs));
    for preset in presets() {
        row = row.child(preset_button(
            slot,
            preset,
            matches_preset(clock, preset),
            cx,
        ));
    }
    row
}

pub(super) fn preset_label(
    language: Language,
    preset: Option<kingfisher_app::play_engine::ClockPreset>,
) -> &'static str {
    use kingfisher_app::play_engine::ClockPreset;
    match preset {
        None => tr!(language, "play.setup.clock.none_preset"),
        Some(ClockPreset::OneZero) => tr!(language, "play.setup.clock.preset_1_0"),
        Some(ClockPreset::ThreeTwo) => tr!(language, "play.setup.clock.preset_3_2"),
        Some(ClockPreset::FiveZero) => tr!(language, "play.setup.clock.preset_5_0"),
        Some(ClockPreset::TenFive) => tr!(language, "play.setup.clock.preset_10_5"),
        Some(ClockPreset::FifteenTen) => tr!(language, "play.setup.clock.preset_15_10"),
    }
}

pub(super) fn clock_fields(
    view: &PlayEngineView,
    slot: SideSlot,
    cx: &mut Context<PlayEngineView>,
) -> Div {
    let theme = Theme::current(cx);
    let language = Language::current(cx);
    let side = view.inputs.side(slot);
    div()
        .flex()
        .flex_row()
        .gap(px(theme.spacing.sm))
        .w_full()
        .min_w(px(0.0))
        .child(input_wrap(
            theme,
            clock_initial_id(slot),
            tr!(language, "play.setup.clock.minutes"),
            side.clock_initial.clone(),
        ))
        .child(input_wrap(
            theme,
            clock_increment_id(slot),
            tr!(language, "play.setup.clock.increment_seconds"),
            side.clock_increment.clone(),
        ))
}
