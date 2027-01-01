//! One configured side of the setup form: name, player and strength.

use gpui::{Context, Div, Role, SharedString, Stateful, div, prelude::*, px};
use kingfisher_app::play_engine::{
    ColourChoice, PlayerForm, SetupEdit, SideForm, SideSlot, StrengthKind,
};

use super::PlayEngineView;
use super::render_field_feedback::field_feedback;
use super::render_setup::{Choice, SetupState, edit_choice, input_wrap};
use super::render_side_labels::{
    field_label, name_input_id, side_field, side_heading, side_heading_row, side_slug,
    strength_kind_label, strength_slug, strength_value_label,
};
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr};

/// Everything one side card needs from its snapshot.
#[derive(Clone, Copy)]
pub(super) struct SideView<'a> {
    pub(super) slot: SideSlot,
    pub(super) side: &'a SideForm,
    pub(super) colours: ColourChoice,
    pub(super) state: &'a SetupState<'a>,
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
        let heading = side_heading(language, view.slot, view.colours);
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
            .min_w(px(220.0))
            .px(px(theme.spacing.sm))
            .py(px(theme.spacing.xs))
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(side_heading_row(language, view.slot, view.colours, theme))
            .child(input_wrap(
                theme,
                name_input_id(view.slot),
                tr!(language, "play.setup.name"),
                self.inputs.side(view.slot).name.clone(),
            ));
        card = self.side_player(card, &view, cx);
        card.child(field_feedback(
            language,
            theme,
            side_field(view.slot),
            view.state,
        ))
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
        if view.state.engines.is_empty() {
            let none = tr!(language, "play.setup.engine.none");
            return div().flex().flex_col().child(
                div()
                    .id(SharedString::from(format!("play-{slug}-engine-none")))
                    .role(Role::Label)
                    .aria_label(none)
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(none),
            );
        }
        let mut chips = div().flex().flex_wrap().gap(px(theme.spacing.xs));
        for (index, choice) in view.state.engines.iter().enumerate() {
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
        div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .child(field_label(theme, tr!(language, "play.setup.engine")))
            .child(chips)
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
}

fn player_buttons(
    view: &SideView<'_>,
    theme: Theme,
    language: Language,
    cx: &mut Context<PlayEngineView>,
) -> Div {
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
                binary: view.state.engines.first().map(|item| item.binary.clone()),
            },
        ))
}
