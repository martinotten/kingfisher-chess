//! One configured side of the setup form: name, player, strength and clock.

use gpui::{Context, Div, SharedString, Stateful, div, prelude::*, px};
use kingfisher_app::play_engine::{
    ClockForm, EngineChoice, PlayerForm, SetupEdit, SetupError, SideForm, SideSlot, StrengthKind,
};

use super::PlayEngineView;
use super::render_setup::{Choice, edit_choice, field_error, input_wrap};
use super::render_side_labels::{
    clock_buttons, clock_field, clock_increment_id, clock_initial_id, field_label, name_input_id,
    player_buttons, problem_at, side_field, side_heading, side_heading_row, side_slug,
    strength_kind_label, strength_slug, strength_value_label,
};
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr};

/// Everything one side card needs from its snapshot.
#[derive(Clone, Copy)]
pub(super) struct SideView<'a> {
    pub(super) slot: SideSlot,
    pub(super) side: &'a SideForm,
    pub(super) problems: &'a [SetupError],
    pub(super) engines: &'a [EngineChoice],
}

impl SideView<'_> {
    pub(super) fn slug(&self) -> &'static str {
        side_slug(self.slot)
    }
}

impl PlayEngineView {
    pub(super) fn render_side_form(
        &self,
        view: SideView<'_>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let slug = view.slug();
        let heading = side_heading(language, view.slot);
        let debug_id = format!("play-side-{slug}");
        let mut card = div()
            .id(SharedString::from(debug_id.clone()))
            .debug_selector(move || debug_id)
            .role(gpui::Role::Group)
            .aria_label(heading)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .flex_1()
            .min_w(px(280.0))
            .px(px(theme.spacing.sm))
            .py(px(theme.spacing.xs))
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(side_heading_row(language, view.slot, slug, theme))
            .child(input_wrap(
                theme,
                name_input_id(view.slot),
                tr!(language, "play.setup.name"),
                self.inputs.side(view.slot).name.clone(),
            ));
        card = self.side_player(card, &view, cx);
        if let Some(error) = problem_at(view.problems, side_field(view.slot)) {
            card = card.child(field_error(language, theme, side_field(view.slot), error));
        }
        card = self.side_clock(card, &view, cx);
        if let Some(error) = problem_at(view.problems, clock_field(view.slot)) {
            card = card.child(field_error(language, theme, clock_field(view.slot), error));
        }
        card
    }

    fn side_player(
        &self,
        mut card: Stateful<Div>,
        view: &SideView<'_>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        card = card.child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .child(field_label(theme, tr!(language, "play.setup.player")))
                .child(player_buttons(view, theme, language, cx)),
        );
        let PlayerForm::Engine {
            binary, strength, ..
        } = &view.side.player
        else {
            return card;
        };
        card = card.child(self.side_engines(view, binary.as_ref(), cx));
        card.child(self.side_strength(view.slot, strength, cx))
    }

    fn side_engines(
        &self,
        view: &SideView<'_>,
        binary: Option<&kingfisher_app::run_engine::EngineBinary>,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let slug = view.slug();
        if view.engines.is_empty() {
            let none = tr!(language, "play.setup.engine.none");
            return div().flex().flex_col().child(
                div()
                    .id(SharedString::from(format!("play-{slug}-engine-none")))
                    .role(gpui::Role::Label)
                    .aria_label(none)
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(none),
            );
        }
        let mut chips = div()
            .flex()
            .flex_wrap()
            .gap(px(theme.spacing.xs))
            .child(field_label(theme, tr!(language, "play.setup.engine")));
        for (index, choice) in view.engines.iter().enumerate() {
            chips = chips.child(edit_choice(
                cx,
                Choice::new(
                    format!("play-{slug}-engine-{index}"),
                    choice.name.clone(),
                    binary == Some(&choice.binary),
                ),
                SetupEdit::UseEngine {
                    side: view.slot,
                    binary: Some(choice.binary.clone()),
                },
            ));
        }
        chips
    }

    fn side_strength(
        &self,
        slot: SideSlot,
        strength: &kingfisher_app::play_engine::StrengthForm,
        cx: &mut Context<Self>,
    ) -> Div {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let slug = side_slug(slot);
        let mut choices = div().flex().flex_wrap().gap(px(theme.spacing.xs));
        for kind in [
            StrengthKind::TimeControl,
            StrengthKind::Depth,
            StrengthKind::Nodes,
            StrengthKind::MoveTime,
        ] {
            choices = choices.child(edit_choice(
                cx,
                Choice::new(
                    format!("play-{slug}-strength-{}", strength_slug(kind)),
                    strength_kind_label(language, kind),
                    strength.kind == kind,
                ),
                SetupEdit::SetStrengthKind(slot, kind),
            ));
        }
        let mut area = div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .child(field_label(theme, tr!(language, "play.setup.strength")))
            .child(choices);
        if strength.kind != StrengthKind::TimeControl {
            area = area.child(input_wrap(
                theme,
                match slot {
                    SideSlot::First => "play-first-strength",
                    SideSlot::Second => "play-second-strength",
                },
                strength_value_label(language, strength.kind),
                self.inputs.side(slot).strength.clone(),
            ));
        }
        area
    }

    fn side_clock(
        &self,
        mut card: Stateful<Div>,
        view: &SideView<'_>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let timed = matches!(view.side.clock, ClockForm::Timed { .. });
        card = card.child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .child(field_label(theme, tr!(language, "play.setup.clock")))
                .child(clock_buttons(view.slot, timed, cx)),
        );
        if timed {
            card = card.child(self.clock_fields(view.slot, cx));
        }
        card
    }

    fn clock_fields(&self, slot: SideSlot, cx: &mut Context<Self>) -> Div {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let side = self.inputs.side(slot);
        div()
            .flex()
            .flex_row()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w(px(0.0))
            .child(input_wrap(
                theme,
                clock_initial_id(slot),
                tr!(language, "play.setup.clock.initial"),
                side.clock_initial.clone(),
            ))
            .child(input_wrap(
                theme,
                clock_increment_id(slot),
                tr!(language, "play.setup.clock.increment"),
                side.clock_increment.clone(),
            ))
    }
}
