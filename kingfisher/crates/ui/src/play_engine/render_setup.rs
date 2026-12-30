//! The setup screen: sides, colours, clocks, start position, book and start.

use gpui::{Context, Div, Entity, Role, SharedString, Stateful, div, prelude::*, px};
use kingfisher_app::play_engine::{
    BookForm, ColourChoice, EngineChoice, PlayScreen, SetupEdit, SetupError, SetupField, SetupForm,
    SideSlot, StartForm, StartKind,
};

use super::PlayEngineView;
use super::build_commands::CommandId;
use super::translate_errors::{play_error_problem, setup_error_text, setup_problem_text};
use crate::apply_theme::{Button, ButtonKind, Checkbox, Theme, panel_header};
use crate::enter_text::TextInputView;
use crate::report_problem::{Notice, render_notice};
use crate::translate_text::{Language, tr};

/// Picks the visual kind of a selected choice button.
pub(super) fn choice_kind(selected: bool) -> ButtonKind {
    if selected {
        ButtonKind::Primary
    } else {
        ButtonKind::Secondary
    }
}

/// One selectable button that applies a setup edit.
pub(super) fn edit_choice(
    cx: &mut Context<PlayEngineView>,
    id: String,
    label: impl Into<SharedString>,
    selected: bool,
    edit: SetupEdit,
) -> Stateful<Div> {
    Button::new(id, label, choice_kind(selected))
        .on_click(cx.listener(move |view, _, _window, cx| {
            view.apply_edit(edit.clone(), cx);
        }))
        .render(cx)
}

/// A labelled text input with a stable debug wrapper.
pub(super) fn input_wrap(
    _language: Language,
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

fn field_slug(field: SetupField) -> &'static str {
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
        let language = Language::current(cx);
        let Some(snapshot) = self.snapshot.clone() else {
            return div().id("play-setup-missing");
        };
        let PlayScreen::Setup(ref form) = snapshot.screen else {
            return div().id("play-setup-missing");
        };
        let problems = self.setup_problems(form, &snapshot.engines);
        let weak = cx.weak_entity();
        let install = engines_banner(language, theme, &snapshot.engines, weak.clone(), cx);
        let colours = self.render_colours(form, cx);
        let sides = div()
            .id("play-sides")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_start()
            .gap(px(theme.spacing.md))
            .w_full()
            .child(self.render_side_form(
                SideSlot::First,
                form.side(SideSlot::First),
                &problems,
                &snapshot.engines,
                cx,
            ))
            .child(self.render_side_form(
                SideSlot::Second,
                form.side(SideSlot::Second),
                &problems,
                &snapshot.engines,
                cx,
            ));
        let start = self.render_start_position(form, &problems, cx);
        let book = self.render_book(form, &problems, &weak, cx);
        let mut right_column = div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
            .flex_1()
            .min_w(px(320.0))
            .child(start)
            .child(book);
        if let Some(error) = &self.action_error {
            let problem = play_error_problem(language, error);
            right_column = right_column.child(render_notice(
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
        right_column = right_column.child(self.render_start_area(&problems, cx));
        let body = div()
            .id("play-setup-body")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_start()
            .gap(px(theme.spacing.md))
            .w_full()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(px(560.0))
                    .child(sides),
            )
            .child(right_column);
        let page = div()
            .id("play-setup")
            .debug_selector(|| "play-setup".to_owned())
            .role(Role::Group)
            .aria_label(tr!(language, "play.setup.title"))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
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
            .child(body);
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
                    .p(px(theme.spacing.lg))
                    .child(page),
            )
    }

    fn render_colours(&self, form: &SetupForm, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let mut button = |id: &str, label: &'static str, selected: bool, colours: ColourChoice| {
            edit_choice(
                cx,
                id.to_owned(),
                label,
                selected,
                SetupEdit::SetColours(colours),
            )
        };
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
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(theme.spacing.xs))
                    .child(button(
                        "play-colours-first-white",
                        tr!(language, "play.setup.colour.first_white"),
                        form.colours == ColourChoice::FirstWhite,
                        ColourChoice::FirstWhite,
                    ))
                    .child(button(
                        "play-colours-first-black",
                        tr!(language, "play.setup.colour.first_black"),
                        form.colours == ColourChoice::FirstBlack,
                        ColourChoice::FirstBlack,
                    ))
                    .child(button(
                        "play-colours-random",
                        tr!(language, "play.setup.colour.random"),
                        form.colours == ColourChoice::Random,
                        ColourChoice::Random,
                    )),
            )
    }

    fn render_start_position(
        &self,
        form: &SetupForm,
        problems: &[SetupError],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let kind = match form.start {
            StartForm::Standard => StartKind::Standard,
            StartForm::Fen(_) => StartKind::Fen,
            StartForm::OpeningBook => StartKind::OpeningBook,
        };
        let mut section = section_card(
            theme,
            "play-start-position",
            tr!(language, "play.setup.start"),
        );
        section = section.child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(theme.spacing.xs))
                .child(edit_choice(
                    cx,
                    "play-start-standard".into(),
                    tr!(language, "play.setup.start.standard"),
                    kind == StartKind::Standard,
                    SetupEdit::SetStartKind(StartKind::Standard),
                ))
                .child(edit_choice(
                    cx,
                    "play-start-fen".into(),
                    tr!(language, "play.setup.start.fen"),
                    kind == StartKind::Fen,
                    SetupEdit::SetStartKind(StartKind::Fen),
                ))
                .child(edit_choice(
                    cx,
                    "play-start-book".into(),
                    tr!(language, "play.setup.start.book"),
                    kind == StartKind::OpeningBook,
                    SetupEdit::SetStartKind(StartKind::OpeningBook),
                )),
        );
        if matches!(form.start, StartForm::Fen(_)) {
            section = section.child(input_wrap(
                language,
                theme,
                "play-fen",
                tr!(language, "play.setup.start.fen_label"),
                self.inputs.fen.clone(),
            ));
        }
        if matches!(form.start, StartForm::OpeningBook) {
            section = section.child(
                div()
                    .id("play-start-book-hint")
                    .role(Role::Label)
                    .aria_label(tr!(language, "play.setup.start.book_hint"))
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "play.setup.start.book_hint")),
            );
        }
        if let Some(error) = problem_at(problems, SetupField::StartPosition) {
            section = section.child(field_error(
                language,
                theme,
                SetupField::StartPosition,
                error,
            ));
        }
        section
    }

    fn render_book(
        &self,
        form: &SetupForm,
        problems: &[SetupError],
        weak: &gpui::WeakEntity<PlayEngineView>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let enabled = matches!(form.book, BookForm::Enabled { .. });
        let weak_toggle = weak.clone();
        let checkbox = Checkbox::new(
            "play-book-enabled",
            tr!(language, "play.setup.book.enable"),
            enabled,
        )
        .on_toggle(move |next, _, app| {
            if let Some(view) = weak_toggle.upgrade() {
                view.update(app, |view, cx| {
                    view.apply_edit(SetupEdit::SetBookEnabled(next), cx);
                });
            }
        })
        .render(cx);
        let mut section = section_card(theme, "play-book", tr!(language, "play.setup.book"));
        section = section.child(checkbox);
        if let BookForm::Enabled { .. } = &form.book {
            section = section.child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_end()
                    .gap(px(theme.spacing.sm))
                    .w_full()
                    .child(input_wrap(
                        language,
                        theme,
                        "play-book-path",
                        tr!(language, "play.setup.book.path_label"),
                        self.inputs.book_path.clone(),
                    ))
                    .child(div().w(px(150.0)).min_w(px(110.0)).child(input_wrap(
                        language,
                        theme,
                        "play-book-max-plies",
                        tr!(language, "play.setup.book.max_plies_label"),
                        self.inputs.book_max_plies.clone(),
                    ))),
            );
        }
        if let Some(error) = problem_at(problems, SetupField::OpeningBook) {
            section = section.child(field_error(language, theme, SetupField::OpeningBook, error));
        }
        section
    }

    fn render_start_area(&self, problems: &[SetupError], cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let entry = self.command_entry(CommandId::StartGame, language, cx);
        let start = Button::new("play-start-game", entry.name, ButtonKind::Primary)
            .disabled(!entry.enabled)
            .on_click(cx.listener(|view, _, window, cx| view.start_game(window, cx)))
            .render(cx);
        let mut area = div()
            .id("play-start-area")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .w_full();
        if self.show_start_summary && !problems.is_empty() {
            let heading = tr!(language, "play.setup.missing");
            let lines: Vec<String> = problems
                .iter()
                .map(|error| setup_error_text(language, error))
                .collect();
            let summary_aria = format!("{heading} {}", lines.join(" "));
            let mut summary = div()
                .id("play-start-summary")
                .debug_selector(|| "play-start-summary".to_owned())
                .role(Role::Alert)
                .aria_label(summary_aria)
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .p(px(theme.spacing.sm))
                .rounded(px(theme.radius.sm))
                .border_1()
                .border_color(theme.palette.danger)
                .bg(theme.palette.danger_surface)
                .child(
                    div()
                        .text_color(theme.palette.danger)
                        .text_size(px(theme.text.sm))
                        .child(heading),
                );
            for error in problems {
                let line = setup_error_text(language, error);
                summary = summary.child(
                    div()
                        .text_color(theme.palette.text)
                        .text_size(px(theme.text.sm))
                        .child(line),
                );
            }
            area = area.child(summary);
        }
        area.child(start)
    }
}

fn problem_at(problems: &[SetupError], field: SetupField) -> Option<&SetupError> {
    problems.iter().find(|error| error.field == field)
}

fn section_card(theme: Theme, id: &'static str, title: &'static str) -> Stateful<Div> {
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
        .p(px(theme.spacing.sm))
        .rounded(px(theme.radius.md))
        .border_1()
        .border_color(theme.palette.border)
        .bg(theme.palette.panel)
        .child(
            div()
                .id(SharedString::from(format!("play-heading-{id}")))
                .role(Role::Heading)
                .aria_level(3)
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.text)
                .child(title),
        )
}

fn engines_banner(
    language: Language,
    theme: Theme,
    engines: &[EngineChoice],
    weak: gpui::WeakEntity<PlayEngineView>,
    cx: &mut Context<PlayEngineView>,
) -> Option<Stateful<Div>> {
    if !engines.is_empty() {
        return None;
    }
    let text = tr!(language, "play.setup.engines.empty");
    let install = Button::new(
        "play-install-engine",
        tr!(language, "play.command.install_engine"),
        ButtonKind::Secondary,
    )
    .on_click(move |_, _, app| {
        if let Some(view) = weak.upgrade() {
            view.update(app, |view, cx| {
                view.emit_event(super::PlayEvent::InstallEngine, cx);
            });
        }
    })
    .render(cx);
    Some(
        div()
            .id("play-engines-empty")
            .debug_selector(|| "play-engines-empty".to_owned())
            .role(Role::Alert)
            .aria_label(text)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.sm))
            .w_full()
            .p(px(theme.spacing.sm))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.text)
                    .child(text),
            )
            .child(install),
    )
}
