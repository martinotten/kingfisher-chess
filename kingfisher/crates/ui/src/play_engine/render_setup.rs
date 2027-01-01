//! The setup screen: sides, colours, clocks, start position, book and start.

use gpui::{
    App, Context, Div, Entity, Role, SharedString, Stateful, WeakEntity, div, prelude::*, px,
};
use kingfisher_app::play_engine::{
    ColourChoice, EngineChoice, PlayerForm, SetupEdit, SetupError, SetupForm, SideSlot,
    StartFailure,
};

use super::PlayEngineView;
use super::render_setup_sections::engines_banner;
use super::translate_errors::play_error_problem;
use crate::apply_theme::{Button, ButtonKind, Checkbox, Theme, panel_header};
use crate::enter_text::TextInputView;
use crate::report_problem::{Notice, render_notice};
use crate::translate_text::{Language, tr};

/// Wider rows would be hard to follow.
const PAGE_WIDTH: f32 = 1180.0;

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

/// One selectable button that applies a setup edit.
pub(super) fn edit_choice(
    cx: &mut Context<PlayEngineView>,
    choice: Choice,
    edit: SetupEdit,
) -> Stateful<Div> {
    let kind = if choice.selected {
        ButtonKind::Chosen
    } else {
        ButtonKind::Secondary
    };
    Button::new(choice.id, choice.label, kind)
        .on_click(cx.listener(move |view, _, _window, cx| {
            view.apply_edit(edit.clone(), cx);
        }))
        .render(cx)
        .aria_selected(choice.selected)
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
        let centred = |part: Stateful<Div>| {
            let row = div().flex().justify_center().w_full();
            row.px(px(theme.spacing.md)).child(part)
        };
        div()
            .id("play-setup-page")
            .flex()
            .flex_col()
            .size_full()
            .child(centred(self.render_setup_head(&state, cx)).py(px(theme.spacing.sm)))
            .child(
                div()
                    .id("play-setup-scroll")
                    .debug_selector(|| "play-setup-scroll".to_owned())
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(centred(self.render_setup_page(&state, cx)).pb(px(theme.spacing.md))),
            )
    }

    /// The title and the start of the game stay in sight while the choices scroll.
    fn render_setup_head(&self, state: &SetupState<'_>, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let title = tr!(language, "play.setup.title");
        let problem = self.action_error.as_ref();
        let problem = problem.map(|error| play_error_problem(language, error));
        let notice = problem.map(|problem| {
            let notice = Notice {
                id: "play-action-error",
                dismiss_id: "play-action-error-dismiss",
                problem: &problem,
            };
            let dismiss = cx.listener(|view: &mut Self, _, _, cx| {
                view.action_error = None;
                cx.notify();
            });
            render_notice(cx, notice, dismiss)
        });
        let row = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.sm))
            .child(panel_header(cx, "play-setup-title", title))
            .child(self.render_start_button(cx));
        div()
            .id("play-setup-head")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .w_full()
            .max_w(px(PAGE_WIDTH))
            .child(row)
            .children(self.render_start_summary(state.problems, cx))
            .children(notice)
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
        let narrow = self.own_layout().width < 960.0;
        let start = self.render_start_position(state, cx);
        let book = self.render_book(state, &weak, cx);
        let right = div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .flex_1()
            .min_w(px(0.0))
            .child(start)
            .child(book);
        let left = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .when(narrow, |left| left.w_full())
            .child(sides)
            .child(clock);
        let body = div()
            .id("play-setup-body")
            .debug_selector(|| "play-setup-body".to_owned())
            .flex()
            .when(narrow, |row| row.flex_col())
            .when(!narrow, |row| row.flex_row().flex_wrap().items_start())
            .gap(px(theme.spacing.sm))
            .w_full()
            .child(left)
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
            .max_w(px(PAGE_WIDTH))
            .min_w(px(0.0))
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
            .debug_selector(|| "play-sides".to_owned())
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
                    .flex_wrap()
                    .items_center()
                    .gap(px(theme.spacing.sm))
                    .children(turns_board_toggle(form, weak, cx))
                    .child(toggle)
                    .child(swap),
            )
    }
}

/// Only two people at one computer look at the board in turns.
fn turns_board_toggle(
    form: &SetupForm,
    weak: &WeakEntity<PlayEngineView>,
    cx: &mut App,
) -> Option<Stateful<Div>> {
    let people = [&form.first, &form.second]
        .into_iter()
        .all(|side| matches!(side.player, PlayerForm::Person));
    let label = tr!(Language::current(cx), "play.setup.turns_board");
    let weak = weak.clone();
    people.then(|| {
        Checkbox::new("play-turns-board", label, form.turns_board)
            .on_toggle(move |next, _, app| set_turns_board(&weak, next, app))
            .render(cx)
    })
}

fn set_turns_board(weak: &WeakEntity<PlayEngineView>, next: bool, app: &mut App) {
    if let Some(view) = weak.upgrade() {
        view.update(app, |view, cx| {
            view.apply_edit(SetupEdit::SetTurnsBoard(next), cx);
        });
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
