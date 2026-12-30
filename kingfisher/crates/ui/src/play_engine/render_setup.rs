//! The setup screen: sides, colours, clocks, start position, book and start.

use gpui::{
    App, Context, Div, Entity, Role, SharedString, Stateful, WeakEntity, div, prelude::*, px,
};
use kingfisher_app::play_engine::{
    ColourChoice, EngineChoice, SetupEdit, SetupError, SetupField, SetupForm, SideSlot,
    StartFailure,
};

use super::PlayEngineView;
use super::render_setup_sections::engines_banner;
use super::translate_errors::{play_error_problem, setup_failure_text, setup_problem_text};
use crate::apply_theme::{Button, ButtonKind, Checkbox, Theme, panel_header};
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
    pub(super) failure: Option<&'a StartFailure>,
    pub(super) engines: &'a [EngineChoice],
}

impl SetupState<'_> {
    pub(super) fn problem_at(&self, field: SetupField) -> Option<&SetupError> {
        self.problems.iter().find(|error| error.field == field)
    }

    pub(super) fn failure_at(&self, field: SetupField) -> Option<&StartFailure> {
        self.failure.filter(|failure| failure.field == field)
    }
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
                .id(format!("{id}-label"))
                .role(Role::Label)
                .aria_label(label)
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(label),
        )
        .child(input)
}

/// Shows setup problems and a start failure under their field.
pub(super) fn field_feedback(
    language: Language,
    theme: Theme,
    field: SetupField,
    state: &SetupState<'_>,
) -> Div {
    let mut area = div().flex().flex_col().gap(px(theme.spacing.xs));
    if let Some(error) = state.problem_at(field) {
        area = area.child(field_error(language, theme, field, error));
    }
    if let Some(failure) = state.failure_at(field) {
        area = area.child(failure_error(language, theme, field, failure));
    }
    area
}

pub(super) fn field_error(
    language: Language,
    theme: Theme,
    field: SetupField,
    error: &SetupError,
) -> Stateful<Div> {
    let text = setup_problem_text(language, &error.problem);
    field_alert(theme, format!("play-error-{}", field_slug(field)), text)
}

fn failure_error(
    language: Language,
    theme: Theme,
    field: SetupField,
    failure: &StartFailure,
) -> Stateful<Div> {
    let text = setup_failure_text(language, &failure.reason);
    field_alert(theme, format!("play-failure-{}", field_slug(field)), text)
}

fn field_alert(theme: Theme, id: String, text: String) -> Stateful<Div> {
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
    pub(super) fn render_setup(
        &mut self,
        setup: &kingfisher_app::play_engine::SetupView,
        engines: &[EngineChoice],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let state = SetupState {
            form: &setup.form,
            problems: &setup.problems,
            failure: setup.failure.as_ref(),
            engines,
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
        let colours = self.render_colours(state.form, &weak, cx);
        let sides = self.render_sides(state, cx);
        let clock = self.render_clock_section(state, &weak, cx);
        let start = self.render_start_position(state, cx);
        let book = self.render_book(state, &weak, cx);
        let right = self.render_right_column((start, book), state, cx);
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
                    .child(sides)
                    .child(clock),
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
            colours: state.form.colours,
            state,
        };
        div()
            .id("play-sides")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_start()
            .gap(px(theme.spacing.md))
            .w_full()
            .mb(px(theme.spacing.sm))
            .child(self.render_side_form(sides(SideSlot::First), cx))
            .child(self.render_side_form(sides(SideSlot::Second), cx))
    }

    fn render_right_column(
        &self,
        pieces: (Stateful<Div>, Stateful<Div>),
        state: &SetupState<'_>,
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
        column.child(self.render_start_area(state.problems, cx))
    }

    fn render_colours(
        &self,
        form: &SetupForm,
        weak: &WeakEntity<PlayEngineView>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let random = form.colours == ColourChoice::Random;
        let weak_toggle = weak.clone();
        let toggle = Checkbox::new(
            "play-colours-random",
            tr!(language, "play.setup.colour.random"),
            random,
        )
        .on_toggle(move |next, _, app| set_random_colours(&weak_toggle, next, app))
        .render(cx);
        let swap = Button::new(
            "play-colours-swap",
            tr!(language, "play.setup.colour.swap"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.apply_edit(SetupEdit::SwapSides, cx);
        }))
        .render(cx);
        div()
            .id("play-colours")
            .role(Role::Group)
            .aria_label(tr!(language, "play.setup.colours"))
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.sm))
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
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.sm))
                    .child(toggle)
                    .child(swap),
            )
    }
}

pub(super) fn set_random_colours(weak: &WeakEntity<PlayEngineView>, next: bool, app: &mut App) {
    let colours = if next {
        ColourChoice::Random
    } else {
        ColourChoice::FirstWhite
    };
    if let Some(view) = weak.upgrade() {
        view.update(app, |view, cx| {
            view.apply_edit(SetupEdit::SetColours(colours), cx);
        });
    }
}

pub(super) fn section_card(theme: Theme, id: &'static str, title: &'static str) -> Stateful<Div> {
    let debug_id = format!("play-section-{id}");
    div()
        .id(id)
        .debug_selector(move || debug_id)
        .role(Role::Group)
        .aria_label(title.to_owned())
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .min_w(px(0.0))
        .px(px(theme.spacing.sm))
        .py(px(theme.spacing.xs))
        .rounded(px(theme.radius.md))
        .border_1()
        .border_color(theme.palette.border)
        .bg(theme.palette.panel)
        .child(
            div()
                .id(SharedString::from(format!("play-heading-{id}")))
                .role(Role::Heading)
                .aria_level(3)
                .aria_label(title.to_owned())
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.text)
                .child(title),
        )
}
