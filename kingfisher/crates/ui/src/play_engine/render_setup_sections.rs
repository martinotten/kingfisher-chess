//! Start position, opening book and start button of the setup form.

use gpui::{App, Context, Div, Role, Stateful, WeakEntity, div, prelude::*, px};
use kingfisher_app::play_engine::{
    BookForm, EngineChoice, SetupEdit, SetupError, SetupField, StartForm, StartKind,
};

use super::PlayEngineView;
use super::build_commands::CommandId;
use super::render_field_feedback::field_feedback;
use super::render_setup::{Choice, SetupState, edit_choice, input_wrap, section_card};
use super::render_setup_sections_book::render_book_fields;
use super::translate_errors::setup_error_text;
use crate::apply_theme::{Button, ButtonKind, Checkbox, Theme};
use crate::translate_text::{Language, tr};

impl PlayEngineView {
    pub(super) fn render_start_position(
        &self,
        state: &SetupState<'_>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let kind = match state.form.start {
            StartForm::Standard => StartKind::Standard,
            StartForm::Fen(_) => StartKind::Fen,
            StartForm::OpeningBook => StartKind::OpeningBook,
        };
        let mut section = section_card(
            theme,
            "play-start-position",
            tr!(language, "play.setup.start"),
        );
        section = section.child(start_kind_buttons(kind, cx));
        section = section.child(self.render_opening_search(theme, language, cx));
        if matches!(state.form.start, StartForm::Fen(_)) {
            section = section.child(input_wrap(
                theme,
                "play-fen",
                tr!(language, "play.setup.start.fen_label"),
                self.inputs.fen.clone(),
            ));
        }
        if matches!(state.form.start, StartForm::OpeningBook) {
            let hint = tr!(language, "play.setup.start.book_hint");
            section = section.child(
                div()
                    .id("play-start-book-hint")
                    .role(Role::Label)
                    .aria_label(hint)
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(hint),
            );
        }
        section.child(field_feedback(
            language,
            theme,
            SetupField::StartPosition,
            state,
        ))
    }

    pub(super) fn render_book(
        &self,
        state: &SetupState<'_>,
        weak: &WeakEntity<PlayEngineView>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let enabled = matches!(state.form.book, BookForm::Enabled { .. });
        let weak_toggle = weak.clone();
        let checkbox = Checkbox::new(
            "play-book-enabled",
            tr!(language, "play.setup.book.enable"),
            enabled,
        )
        .on_toggle(move |next, _, app| toggle_book(&weak_toggle, next, app))
        .render(cx);
        let mut section = section_card(theme, "play-book", tr!(language, "play.setup.book"));
        section = section.child(checkbox);
        if enabled {
            section = section.child(render_book_fields(self, cx));
        }
        section.child(field_feedback(
            language,
            theme,
            SetupField::OpeningBook,
            state,
        ))
    }

    pub(super) fn render_start_area(
        &self,
        problems: &[SetupError],
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let entry = self.command_entry(CommandId::StartGame, language, cx);
        let start = Button::new("play-start-game", entry.name, ButtonKind::Primary)
            .disabled(!entry.enabled)
            .on_click(cx.listener(|view, _, window, cx| view.start_game(window, cx)))
            .render(cx);
        let mut area = div()
            .id("play-start-area")
            .debug_selector(|| "play-start-area".to_owned())
            .flex()
            .flex_col()
            .items_start()
            .gap(px(theme.spacing.sm))
            .w_full();
        if self.show_start_summary && !problems.is_empty() {
            area = area.child(start_summary(problems, language, theme));
        }
        area.child(start)
    }
}

fn start_kind_buttons(kind: StartKind, cx: &mut Context<PlayEngineView>) -> Div {
    let language = Language::current(cx);
    let mut row = div()
        .flex()
        .flex_wrap()
        .gap(px(Theme::current(cx).spacing.xs));
    for (id, label, target) in [
        (
            "play-start-standard",
            tr!(language, "play.setup.start.standard"),
            StartKind::Standard,
        ),
        (
            "play-start-fen",
            tr!(language, "play.setup.start.fen"),
            StartKind::Fen,
        ),
        (
            "play-start-book",
            tr!(language, "play.setup.start.book"),
            StartKind::OpeningBook,
        ),
    ] {
        row = row.child(edit_choice(
            cx,
            Choice::new(id, label, kind == target),
            SetupEdit::SetStartKind(target),
        ));
    }
    row
}

fn toggle_book(weak: &WeakEntity<PlayEngineView>, enabled: bool, app: &mut App) {
    if let Some(view) = weak.upgrade() {
        view.update(app, |view, cx| {
            view.apply_edit(SetupEdit::SetBookEnabled(enabled), cx);
        });
    }
}

fn start_summary(problems: &[SetupError], language: Language, theme: Theme) -> Stateful<Div> {
    let heading = tr!(language, "play.setup.missing");
    let lines: Vec<String> = problems
        .iter()
        .map(|error| setup_error_text(language, error))
        .collect();
    let aria = format!("{heading} {}", lines.join(" "));
    let mut summary = div()
        .id("play-start-summary")
        .debug_selector(|| "play-start-summary".to_owned())
        .role(Role::Alert)
        .aria_label(aria)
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
    for line in lines {
        summary = summary.child(
            div()
                .text_color(theme.palette.text)
                .text_size(px(theme.text.sm))
                .child(line),
        );
    }
    summary
}

pub(super) fn engines_banner(
    engines: &[EngineChoice],
    weak: WeakEntity<PlayEngineView>,
    cx: &mut Context<PlayEngineView>,
) -> Option<Stateful<Div>> {
    if !engines.is_empty() {
        return None;
    }
    let theme = Theme::current(cx);
    let language = Language::current(cx);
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
                    .min_w(px(0.0))
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.text)
                    .child(text),
            )
            .child(install),
    )
}
