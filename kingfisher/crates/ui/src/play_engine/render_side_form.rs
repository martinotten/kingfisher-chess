//! One configured side of the setup form: name, player, strength and clock.

use gpui::{Context, Div, SharedString, Stateful, div, prelude::*, px};
use kingfisher_app::play_engine::{
    ClockForm, ClockMode, EngineChoice, PlayerForm, SetupEdit, SetupError, SetupField, SideForm,
    SideSlot, StrengthKind,
};

use super::PlayEngineView;
use super::render_setup::{edit_choice, field_error, input_wrap};
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr};

impl PlayEngineView {
    pub(super) fn render_side_form(
        &self,
        slot: SideSlot,
        side: &SideForm,
        problems: &[SetupError],
        engines: &[EngineChoice],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let slug = side_slug(slot);
        let field = side_field(slot);
        let clock_field = clock_field(slot);
        let heading = match slot {
            SideSlot::First => tr!(language, "play.setup.first_side"),
            SideSlot::Second => tr!(language, "play.setup.second_side"),
        };
        let debug_id = format!("play-side-{slug}");
        let mut card = div()
            .id(SharedString::from(debug_id.clone()))
            .debug_selector(move || debug_id)
            .role(gpui::Role::Group)
            .aria_label(heading)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .flex_1()
            .min_w(px(280.0))
            .p(px(theme.spacing.sm))
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(
                div()
                    .id(SharedString::from(format!("play-side-heading-{slug}")))
                    .role(gpui::Role::Heading)
                    .aria_level(3)
                    .aria_label(heading)
                    .text_size(px(theme.text.md))
                    .text_color(theme.palette.text)
                    .child(heading),
            )
            .child(input_wrap(
                language,
                theme,
                match slot {
                    SideSlot::First => "play-first-name",
                    SideSlot::Second => "play-second-name",
                },
                tr!(language, "play.setup.name"),
                name_input(self, slot),
            ));
        card = self.render_player(card, slot, side, engines, theme, language, cx);
        if let Some(error) = problems.iter().find(|error| error.field == field) {
            card = card.child(field_error(language, theme, field, error));
        }
        card = self.render_clock(card, slot, side, theme, language, cx);
        if let Some(error) = problems.iter().find(|error| error.field == clock_field) {
            card = card.child(field_error(language, theme, clock_field, error));
        }
        card
    }

    fn render_player(
        &self,
        mut card: Stateful<Div>,
        slot: SideSlot,
        side: &SideForm,
        engines: &[EngineChoice],
        theme: Theme,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let slug = side_slug(slot);
        let engine = matches!(side.player, PlayerForm::Engine { .. });
        card = card.child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .child(field_label(theme, tr!(language, "play.setup.player")))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(theme.spacing.xs))
                        .child(edit_choice(
                            cx,
                            format!("play-{slug}-person"),
                            tr!(language, "play.setup.player.person"),
                            !engine,
                            SetupEdit::UsePerson(slot),
                        ))
                        .child(edit_choice(
                            cx,
                            format!("play-{slug}-engine"),
                            tr!(language, "play.setup.player.engine"),
                            engine,
                            SetupEdit::UseEngine {
                                side: slot,
                                binary: engines.first().map(|item| item.binary.clone()),
                            },
                        )),
                ),
        );
        let PlayerForm::Engine {
            binary, strength, ..
        } = &side.player
        else {
            return card;
        };
        if engines.is_empty() {
            let none = tr!(language, "play.setup.engine.none");
            card = card.child(
                div()
                    .id(SharedString::from(format!("play-{slug}-engine-none")))
                    .role(gpui::Role::Label)
                    .aria_label(none)
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(none),
            );
        } else {
            let mut chips = div()
                .flex()
                .flex_wrap()
                .gap(px(theme.spacing.xs))
                .child(field_label(theme, tr!(language, "play.setup.engine")));
            for (index, choice) in engines.iter().enumerate() {
                let selected = binary.as_ref() == Some(&choice.binary);
                chips = chips.child(edit_choice(
                    cx,
                    format!("play-{slug}-engine-{index}"),
                    choice.name.clone(),
                    selected,
                    SetupEdit::UseEngine {
                        side: slot,
                        binary: Some(choice.binary.clone()),
                    },
                ));
            }
            card = card.child(chips);
        }
        card = card.child(self.render_strength(slot, strength, theme, language, cx));
        card
    }

    fn render_strength(
        &self,
        slot: SideSlot,
        strength: &kingfisher_app::play_engine::StrengthForm,
        theme: Theme,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Div {
        let slug = side_slug(slot);
        let mut area = div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .child(field_label(theme, tr!(language, "play.setup.strength")));
        let mut choices = div().flex().flex_wrap().gap(px(theme.spacing.xs));
        for kind in [
            StrengthKind::TimeControl,
            StrengthKind::Depth,
            StrengthKind::Nodes,
            StrengthKind::MoveTime,
        ] {
            choices = choices.child(edit_choice(
                cx,
                format!("play-{slug}-strength-{}", strength_slug(kind)),
                strength_kind_label(language, kind),
                strength.kind == kind,
                SetupEdit::SetStrengthKind(slot, kind),
            ));
        }
        area = area.child(choices);
        if strength.kind != StrengthKind::TimeControl {
            area = area.child(input_wrap(
                language,
                theme,
                match slot {
                    SideSlot::First => "play-first-strength",
                    SideSlot::Second => "play-second-strength",
                },
                strength_value_label(language, strength.kind),
                strength_input(self, slot),
            ));
        }
        area
    }

    fn render_clock(
        &self,
        mut card: Stateful<Div>,
        slot: SideSlot,
        side: &SideForm,
        theme: Theme,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let slug = side_slug(slot);
        let timed = matches!(side.clock, ClockForm::Timed { .. });
        card = card.child(
            div()
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .child(field_label(theme, tr!(language, "play.setup.clock")))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(theme.spacing.xs))
                        .child(edit_choice(
                            cx,
                            format!("play-{slug}-clock-timed"),
                            tr!(language, "play.setup.clock.timed"),
                            timed,
                            SetupEdit::SetClockMode(slot, ClockMode::Timed),
                        ))
                        .child(edit_choice(
                            cx,
                            format!("play-{slug}-clock-unlimited"),
                            tr!(language, "play.setup.clock.unlimited"),
                            !timed,
                            SetupEdit::SetClockMode(slot, ClockMode::Unlimited),
                        )),
                ),
        );
        if timed {
            card = card.child(
                div()
                    .flex()
                    .flex_row()
                    .gap(px(theme.spacing.sm))
                    .w_full()
                    .min_w(px(0.0))
                    .child(input_wrap(
                        language,
                        theme,
                        match slot {
                            SideSlot::First => "play-first-clock-initial",
                            SideSlot::Second => "play-second-clock-initial",
                        },
                        tr!(language, "play.setup.clock.initial"),
                        clock_initial_input(self, slot),
                    ))
                    .child(input_wrap(
                        language,
                        theme,
                        match slot {
                            SideSlot::First => "play-first-clock-increment",
                            SideSlot::Second => "play-second-clock-increment",
                        },
                        tr!(language, "play.setup.clock.increment"),
                        clock_increment_input(self, slot),
                    )),
            );
        }
        card
    }
}

fn field_label(theme: Theme, text: &'static str) -> Div {
    div()
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.muted_text)
        .child(text)
}

fn side_slug(slot: SideSlot) -> &'static str {
    match slot {
        SideSlot::First => "first",
        SideSlot::Second => "second",
    }
}

fn side_field(slot: SideSlot) -> SetupField {
    match slot {
        SideSlot::First => SetupField::FirstPlayer,
        SideSlot::Second => SetupField::SecondPlayer,
    }
}

fn clock_field(slot: SideSlot) -> SetupField {
    match slot {
        SideSlot::First => SetupField::FirstClock,
        SideSlot::Second => SetupField::SecondClock,
    }
}

fn strength_slug(kind: StrengthKind) -> &'static str {
    match kind {
        StrengthKind::TimeControl => "time",
        StrengthKind::Depth => "depth",
        StrengthKind::Nodes => "nodes",
        StrengthKind::MoveTime => "time-per-move",
    }
}

fn strength_kind_label(language: Language, kind: StrengthKind) -> &'static str {
    match kind {
        StrengthKind::TimeControl => tr!(language, "play.setup.strength.time_control"),
        StrengthKind::Depth => tr!(language, "play.setup.strength.depth"),
        StrengthKind::Nodes => tr!(language, "play.setup.strength.nodes"),
        StrengthKind::MoveTime => tr!(language, "play.setup.strength.move_time"),
    }
}

fn strength_value_label(language: Language, kind: StrengthKind) -> &'static str {
    match kind {
        StrengthKind::TimeControl | StrengthKind::Depth => {
            tr!(language, "play.setup.strength.depth_label")
        }
        StrengthKind::Nodes => tr!(language, "play.setup.strength.nodes_label"),
        StrengthKind::MoveTime => tr!(language, "play.setup.strength.move_time_label"),
    }
}

fn name_input(
    view: &PlayEngineView,
    slot: SideSlot,
) -> gpui::Entity<crate::enter_text::TextInputView> {
    match slot {
        SideSlot::First => view.inputs.first_name.clone(),
        SideSlot::Second => view.inputs.second_name.clone(),
    }
}

fn strength_input(
    view: &PlayEngineView,
    slot: SideSlot,
) -> gpui::Entity<crate::enter_text::TextInputView> {
    match slot {
        SideSlot::First => view.inputs.first_strength.clone(),
        SideSlot::Second => view.inputs.second_strength.clone(),
    }
}

fn clock_initial_input(
    view: &PlayEngineView,
    slot: SideSlot,
) -> gpui::Entity<crate::enter_text::TextInputView> {
    match slot {
        SideSlot::First => view.inputs.first_clock_initial.clone(),
        SideSlot::Second => view.inputs.second_clock_initial.clone(),
    }
}

fn clock_increment_input(
    view: &PlayEngineView,
    slot: SideSlot,
) -> gpui::Entity<crate::enter_text::TextInputView> {
    match slot {
        SideSlot::First => view.inputs.first_clock_increment.clone(),
        SideSlot::Second => view.inputs.second_clock_increment.clone(),
    }
}
