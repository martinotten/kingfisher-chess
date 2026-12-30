//! Clock presets, shared or separate clocks, and the minutes/seconds fields.

use gpui::{App, Context, Div, Stateful, WeakEntity, div, prelude::*, px};
use kingfisher_app::play_engine::{ClockForm, ClockPreset, SetupEdit, SideSlot};

use super::PlayEngineView;
use super::render_clock_parts::{clock_fields, preset_rows, side_title};
use super::render_field_feedback::field_feedback;
use super::render_setup::{Choice, SetupState, edit_choice, section_card};
use crate::apply_theme::{Checkbox, Theme};
use crate::translate_text::{Language, tr};

impl PlayEngineView {
    pub(super) fn render_clock_section(
        &self,
        state: &SetupState<'_>,
        weak: &WeakEntity<PlayEngineView>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let different = state.form.different_clocks;
        let weak_toggle = weak.clone();
        let toggle = Checkbox::new(
            "play-different-clocks",
            tr!(language, "play.setup.clock.different"),
            different,
        )
        .on_toggle(move |next, _, app| set_different_clocks(&weak_toggle, next, app))
        .render(cx);
        let mut card =
            section_card(theme, "play-clock", tr!(language, "play.setup.clock")).child(toggle);
        if different {
            let first = self.clock_block(SideSlot::First, state, cx);
            let second = self.clock_block(SideSlot::Second, state, cx);
            card = card.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(px(theme.spacing.md))
                    .w_full()
                    .child(first)
                    .child(second),
            );
        } else {
            card = card.child(self.clock_block(SideSlot::First, state, cx));
        }
        card
    }

    pub(super) fn clock_block(
        &self,
        slot: SideSlot,
        state: &SetupState<'_>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let clock = &state.form.side(slot).clock;
        let timed = matches!(clock, ClockForm::Timed { .. });
        let mut block = div()
            .id(match slot {
                SideSlot::First => "play-clock-first",
                SideSlot::Second => "play-clock-second",
            })
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .flex_1()
            .min_w(px(220.0));
        if state.form.different_clocks {
            block = block.child(side_title(language, theme, slot, state.form.colours));
        }
        block = block.child(preset_rows(slot, state, cx));
        if timed {
            block = block.child(clock_fields(self, slot, cx));
        }
        let clock_field = super::render_side_labels::clock_field(slot);
        block.child(field_feedback(language, theme, clock_field, state))
    }
}

fn set_different_clocks(weak: &WeakEntity<PlayEngineView>, next: bool, app: &mut App) {
    if let Some(view) = weak.upgrade() {
        view.update(app, |view, cx| {
            view.apply_edit(SetupEdit::SetDifferentClocks(next), cx);
        });
    }
}

/// All preset choices for one clock slot.
pub(super) fn presets() -> [Option<ClockPreset>; 6] {
    [
        None,
        Some(ClockPreset::OneZero),
        Some(ClockPreset::ThreeTwo),
        Some(ClockPreset::FiveZero),
        Some(ClockPreset::TenFive),
        Some(ClockPreset::FifteenTen),
    ]
}

/// Stable slug of a preset button.
pub(super) fn preset_slug(preset: Option<ClockPreset>) -> &'static str {
    match preset {
        None => "none",
        Some(ClockPreset::OneZero) => "1-0",
        Some(ClockPreset::ThreeTwo) => "3-2",
        Some(ClockPreset::FiveZero) => "5-0",
        Some(ClockPreset::TenFive) => "10-5",
        Some(ClockPreset::FifteenTen) => "15-10",
    }
}

/// One preset button for a clock slot.
pub(super) fn preset_button(
    slot: SideSlot,
    preset: Option<ClockPreset>,
    selected: bool,
    cx: &mut Context<PlayEngineView>,
) -> Stateful<Div> {
    let language = Language::current(cx);
    let slug = preset_slug(preset);
    let label = super::render_clock_parts::preset_label(language, preset);
    let prefix = super::render_side_labels::side_slug(slot);
    edit_choice(
        cx,
        Choice::new(
            format!("play-clock-{prefix}-preset-{slug}"),
            label,
            selected,
        ),
        SetupEdit::SetClockPreset { side: slot, preset },
    )
}

/// Returns whether a clock form matches a preset.
pub(super) fn matches_preset(clock: &ClockForm, preset: Option<ClockPreset>) -> bool {
    match (clock, preset) {
        (ClockForm::Unlimited, None) => true,
        (
            ClockForm::Timed {
                initial_minutes,
                increment_seconds,
            },
            Some(preset),
        ) => {
            initial_minutes.trim() == preset.minutes().to_string()
                && increment_seconds.trim() == preset.increment_seconds().to_string()
        }
        _ => false,
    }
}
