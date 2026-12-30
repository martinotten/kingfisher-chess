//! The setup screen: sides, colours, clocks, start position, book and start.

use gpui::{Context, Div, Entity, Role, SharedString, Stateful, div, prelude::*, px};
use kingfisher_app::play_engine::{
    ColourChoice, EngineChoice, PlayScreen, SetupEdit, SetupError, SetupField, SetupForm, SideSlot,
};

use super::PlayEngineView;
use super::render_setup_sections::engines_banner;
use super::translate_errors::{play_error_problem, setup_problem_text};
use crate::apply_theme::{Button, ButtonKind, Theme, panel_header};
use crate::enter_text::TextInputView;
use crate::report_problem::{Notice, render_notice};
use crate::translate_text::{Language, tr};

/// One selectable button in the setup form.
pub(super) struct Choice {
    /// Stable element id.
    pub(super) id: String,
    /// Visible and announced label.
    pub(super) label: SharedString,
    /// Whether this option is selected.
    pub(super) selected: bool,
}

impl Choice {
    pub(super) fn new(
        id: impl Into<String>,
        label: impl Into<SharedString>,
        selected: bool,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            selected,
        }
    }
}

pub(super) struct SetupState<'a> {
    pub(super) form: &'a SetupForm,
    pub(super) problems: &'a [SetupError],
    pub(super) engines: &'a [EngineChoice],
}

/// One selectable button that applies a setup edit.
pub(super) fn edit_choice(
    cx: &mut Context<PlayEngineView>,
    choice: Choice,
    edit: SetupEdit,
) -> Stateful<Div> {
    let kind = if choice.selected {
        ButtonKind::Primary
    } else {
        ButtonKind::Secondary
    };
    Button::new(choice.id, choice.label, kind)
        .on_click(cx.listener(move |view, _, _window, cx| {
            view.apply_edit(edit.clone(), cx);
        }))
        .render(cx)
}

/// A labelled text input with a stable debug wrapper.
pub(super) fn input_wrap(
    theme: Theme,
    id: &'static str,
    label: &'static str,
    input: Entity<TextInputView>,
) -> Stateful<Div> {
    let debug_id = format!("{id}-wrap");
    div()
        .id(id)
        .debug_selector(move || debug_id)
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .min_w(px(0.0))
        .flex_1()
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(label),
        )
        .child(input)
}

/// Shows a setup problem under its field.
pub(super) fn field_error(
    language: Language,
    theme: Theme,
    field: SetupField,
    error: &SetupError,
) -> Stateful<Div> {
    let text = setup_problem_text(language, &error.problem);
    let id = format!("play-error-{}", field_slug(field));
    div()
        .id(SharedString::from(id.clone()))
        .debug_selector(move || id)
        .role(Role::Alert)
        .aria_label(text.clone())
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.danger)
        .child(text)
}

pub(super) fn field_slug(field: SetupField) -> &'static str {
    match field {
        SetupField::FirstPlayer => "first-player",
        SetupField::SecondPlayer => "second-player",
        SetupField::FirstClock => "first-clock",
        SetupField::SecondClock => "second-clock",
        SetupField::StartPosition => "start-position",
        SetupField::OpeningBook => "opening-book",
        SetupField::Date => "date",
    }
}

impl PlayEngineView {
    pub(super) fn render_setup(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let Some(snapshot) = self.snapshot.clone() else {
            return div().id("play-setup-missing");
        };
        let PlayScreen::Setup(ref form) = snapshot.screen else {
            return div().id("play-setup-missing");
        };
        let problems = self.setup_problems(form, &snapshot.engines);
        let state = SetupState {
            form,
            problems: &problems,
            engines: &snapshot.engines,
        };
        div()
            .id("play-setup-scroll")
            .debug_selector(|| "play-setup-scroll".to_owned())
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .justify_center()
                    .w_full()
                    .p(px(theme.spacing.md))
                    .child(self.render_setup_page(&state, cx)),
            )
    }

    fn render_setup_page(
        &mut self,
        state: &SetupState<'_>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let weak = cx.weak_entity();
        let install = engines_banner(state.engines, weak.clone(), cx);
        let colours = self.render_colours(state.form, cx);
        let sides = self.render_sides(state, cx);
        let start = self.render_start_position(state, cx);
        let book = self.render_book(state, &weak, cx);
        let right = self.render_right_column((start, book), state.problems, cx);
        let body = div()
            .id("play-setup-body")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_start()
            .gap(px(theme.spacing.sm))
            .w_full()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(560.0))
                    .child(sides),
            )
            .child(right);
        div()
            .id("play-setup")
            .debug_selector(|| "play-setup".to_owned())
            .role(Role::Group)
            .aria_label(tr!(language, "play.setup.title"))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .w_full()
            .max_w(px(1180.0))
            .min_w(px(0.0))
            .child(panel_header(
                cx,
                "play-setup-title",
                tr!(language, "play.setup.title"),
            ))
            .children(install)
            .child(colours)
            .child(body)
    }

    fn render_sides(&self, state: &SetupState<'_>, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let sides = |slot: SideSlot| super::render_side_form::SideView {
            slot,
            side: state.form.side(slot),
            problems: state.problems,
            engines: state.engines,
        };
        div()
            .id("play-sides")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_start()
            .gap(px(theme.spacing.md))
            .w_full()
            .child(self.render_side_form(sides(SideSlot::First), cx))
            .child(self.render_side_form(sides(SideSlot::Second), cx))
    }

    fn render_right_column(
        &self,
        pieces: (Stateful<Div>, Stateful<Div>),
        problems: &[SetupError],
        cx: &mut Context<Self>,
    ) -> Div {
        let (start, book) = pieces;
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let mut column = div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .flex_1()
            .min_w(px(320.0))
            .child(start)
            .child(book);
        if let Some(error) = &self.action_error {
            let problem = play_error_problem(language, error);
            column = column.child(render_notice(
                cx,
                Notice {
                    id: "play-action-error",
                    dismiss_id: "play-action-error-dismiss",
                    problem: &problem,
                },
                cx.listener(|view, _, _, cx| {
                    view.action_error = None;
                    cx.notify();
                }),
            ));
        }
        column.child(self.render_start_area(problems, cx))
    }

    fn render_colours(&self, form: &SetupForm, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let mut row = div().flex().flex_wrap().gap(px(theme.spacing.xs));
        for (id, label, colours) in [
            (
                "play-colours-first-white",
                tr!(language, "play.setup.colour.first_white"),
                ColourChoice::FirstWhite,
            ),
            (
                "play-colours-first-black",
                tr!(language, "play.setup.colour.first_black"),
                ColourChoice::FirstBlack,
            ),
            (
                "play-colours-random",
                tr!(language, "play.setup.colour.random"),
                ColourChoice::Random,
            ),
        ] {
            row = row.child(edit_choice(
                cx,
                Choice::new(id, label, form.colours == colours),
                SetupEdit::SetColours(colours),
            ));
        }
        div()
            .id("play-colours")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(
                div()
                    .id("play-colours-label")
                    .role(Role::Label)
                    .aria_label(tr!(language, "play.setup.colours"))
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "play.setup.colours")),
            )
            .child(row)
    }
}
