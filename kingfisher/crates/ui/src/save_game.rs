//! Saving decisions: conflict, encoding and close/quit dialogs.

use std::rc::Rc;

use gpui::{
    App, Context, FocusHandle, Focusable, IntoElement, KeyDownEvent, Render, Role, SharedString,
    Stateful, Window, div, prelude::*, px,
};
use kingfisher_app::locate_game::TabIssue;
use kingfisher_app::save_game::SaveGameError;

use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::translate_text::{Language, tr, tr_args};

/// One button in a decision dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogChoice {
    /// Stable id the owner reacts to.
    pub id: &'static str,
    /// Translated button text.
    pub label: String,
    /// Visual weight of the button.
    pub kind: ButtonKind,
}

/// What a decision dialog shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DialogSpec {
    /// Dialog heading.
    pub title: String,
    /// Explanation of the problem.
    pub message: String,
    /// Choices in display order.
    pub choices: Vec<DialogChoice>,
}

impl DialogSpec {
    fn new(title: String, message: String, choices: Vec<DialogChoice>) -> Self {
        Self {
            title,
            message,
            choices,
        }
    }
}

fn choice(id: &'static str, label: String, kind: ButtonKind) -> DialogChoice {
    DialogChoice { id, label, kind }
}

fn cancel_choice(language: Language) -> DialogChoice {
    choice(
        "cancel",
        tr!(language, "common.cancel").to_owned(),
        ButtonKind::Quiet,
    )
}

/// Builds the understandable choices for a save error that needs a decision.
pub fn save_error_spec(language: Language, error: &SaveGameError) -> DialogSpec {
    let title = tr!(language, "save.title").to_owned();
    match error {
        SaveGameError::ChangedElsewhere(path) => changed_spec(language, title, path),
        SaveGameError::ReadOnly(path) => read_only_spec(language, title, path),
        SaveGameError::AlreadyExists(path) => exists_spec(language, title, path),
        SaveGameError::EncodingUnsupported(path) => encoding_spec(language, title, path),
        SaveGameError::UnrepresentableCharacter { path, character } => {
            character_spec(language, title, path, *character)
        }
        SaveGameError::AmbiguousGame { path, index } => missing_spec(
            language,
            title,
            tr_args!(
                language,
                "save.error.ambiguous",
                "path" => path.to_string_lossy(),
                "index" => (index.saturating_add(1)).to_string()
            ),
            path,
        ),
        SaveGameError::GameMissing { path, index } => missing_spec(
            language,
            title,
            tr_args!(
                language,
                "save.error.gone",
                "path" => path.to_string_lossy(),
                "index" => (index.saturating_add(1)).to_string()
            ),
            path,
        ),
        SaveGameError::Io { path, .. } => io_spec(language, title, path),
    }
}

fn changed_spec(language: Language, title: String, path: &std::path::Path) -> DialogSpec {
    let message = tr_args!(language, "save.error.changed", "path" => path.to_string_lossy());
    let overwrite = choice(
        "overwrite",
        tr!(language, "save.overwrite").to_owned(),
        ButtonKind::Danger,
    );
    let reload = choice(
        "reload",
        tr!(language, "save.reload").to_owned(),
        ButtonKind::Secondary,
    );
    DialogSpec::new(
        title,
        message,
        vec![overwrite, reload, cancel_choice(language)],
    )
}

fn read_only_spec(language: Language, title: String, path: &std::path::Path) -> DialogSpec {
    let message = tr_args!(language, "save.error.read_only", "path" => path.to_string_lossy());
    let save_as = choice(
        "save_as",
        tr!(language, "save.save_as").to_owned(),
        ButtonKind::Primary,
    );
    DialogSpec::new(title, message, vec![save_as, cancel_choice(language)])
}

fn exists_spec(language: Language, title: String, path: &std::path::Path) -> DialogSpec {
    let message = tr_args!(language, "save.error.exists", "path" => path.to_string_lossy());
    let replace = choice(
        "replace",
        tr!(language, "save.replace").to_owned(),
        ButtonKind::Danger,
    );
    let save_as = choice(
        "save_as",
        tr!(language, "save.save_as").to_owned(),
        ButtonKind::Secondary,
    );
    DialogSpec::new(
        title,
        message,
        vec![replace, save_as, cancel_choice(language)],
    )
}

fn encoding_spec(language: Language, title: String, path: &std::path::Path) -> DialogSpec {
    let message = tr_args!(language, "save.error.encoding", "path" => path.to_string_lossy());
    let convert = choice(
        "convert_utf8",
        tr!(language, "save.convert_utf8").to_owned(),
        ButtonKind::Primary,
    );
    let save_as = choice(
        "save_as",
        tr!(language, "save.save_as").to_owned(),
        ButtonKind::Secondary,
    );
    DialogSpec::new(
        title,
        message,
        vec![convert, save_as, cancel_choice(language)],
    )
}

fn character_spec(
    language: Language,
    title: String,
    path: &std::path::Path,
    character: char,
) -> DialogSpec {
    let message = tr_args!(
        language,
        "save.error.unrepresentable",
        "path" => path.to_string_lossy(),
        "character" => character.to_string()
    );
    let convert = choice(
        "convert_utf8",
        tr!(language, "save.convert_utf8").to_owned(),
        ButtonKind::Primary,
    );
    DialogSpec::new(title, message, vec![convert, cancel_choice(language)])
}

fn missing_spec(
    language: Language,
    title: String,
    message: String,
    _path: &std::path::Path,
) -> DialogSpec {
    let save_as = choice(
        "save_as",
        tr!(language, "save.save_as").to_owned(),
        ButtonKind::Primary,
    );
    DialogSpec::new(title, message, vec![save_as, cancel_choice(language)])
}

fn io_spec(language: Language, title: String, path: &std::path::Path) -> DialogSpec {
    let message = tr_args!(language, "save.error.io", "path" => path.to_string_lossy());
    let save_as = choice(
        "save_as",
        tr!(language, "save.save_as").to_owned(),
        ButtonKind::Primary,
    );
    DialogSpec::new(title, message, vec![save_as, cancel_choice(language)])
}

/// Builds the save/discard/cancel dialog for closing a changed tab.
pub fn close_tab_spec(language: Language, tab_title: &str, issue: Option<&TabIssue>) -> DialogSpec {
    let title = tr!(language, "close.tab.title").to_owned();
    let message = match issue {
        Some(TabIssue::FileMissing { path }) => tr_args!(
            language,
            "close.tab.missing",
            "name" => tab_title,
            "path" => path.to_string_lossy()
        ),
        Some(TabIssue::FileChanged { path }) => tr_args!(
            language,
            "close.tab.changed",
            "name" => tab_title,
            "path" => path.to_string_lossy()
        ),
        Some(TabIssue::FileUnreadable { path }) => tr_args!(
            language,
            "close.tab.unreadable",
            "name" => tab_title,
            "path" => path.to_string_lossy()
        ),
        None => tr_args!(language, "close.tab.unsaved", "name" => tab_title),
    };
    let save = choice(
        "save",
        tr!(language, "save.save").to_owned(),
        ButtonKind::Primary,
    );
    let discard = choice(
        "discard",
        tr!(language, "save.discard").to_owned(),
        ButtonKind::Danger,
    );
    DialogSpec::new(title, message, vec![save, discard, cancel_choice(language)])
}

/// Builds the one save-all/discard-all/cancel dialog for quitting.
pub fn quit_spec(language: Language, count: usize, has_issue: bool) -> DialogSpec {
    let title = tr!(language, "close.quit.title").to_owned();
    let number = count.to_string();
    let message = if has_issue {
        tr_args!(language, "close.quit.issue", "count" => number)
    } else {
        tr_args!(language, "close.quit.unsaved", "count" => number)
    };
    let save_all = choice(
        "save_all",
        tr!(language, "close.save_all").to_owned(),
        ButtonKind::Primary,
    );
    let discard_all = choice(
        "discard_all",
        tr!(language, "close.discard_all").to_owned(),
        ButtonKind::Danger,
    );
    DialogSpec::new(
        title,
        message,
        vec![save_all, discard_all, cancel_choice(language)],
    )
}

type ChoiceHandler = Rc<dyn Fn(&'static str, &mut App)>;

/// A modal decision dialog with labelled buttons and Escape to cancel.
pub struct DecisionDialogView {
    spec: Option<DialogSpec>,
    focus_handle: FocusHandle,
    handler: Option<ChoiceHandler>,
}

impl DecisionDialogView {
    /// Creates an empty dialog.
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            spec: None,
            focus_handle: cx.focus_handle().tab_stop(true),
            handler: None,
        }
    }

    /// Sets the callback receiving the chosen id.
    pub fn set_event_handler(&mut self, handler: impl Fn(&'static str, &mut App) + 'static) {
        self.handler = Some(Rc::new(handler));
    }

    /// Shows a spec.
    pub fn show(&mut self, spec: DialogSpec, cx: &mut Context<Self>) {
        self.spec = Some(spec);
        cx.notify();
    }

    /// Hides the dialog.
    pub fn hide(&mut self, cx: &mut Context<Self>) {
        self.spec = None;
        cx.notify();
    }

    /// Whether a dialog is shown.
    pub fn is_visible(&self) -> bool {
        self.spec.is_some()
    }

    /// Focuses the dialog.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    fn choose(&self, id: &'static str, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(id, cx);
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key.as_str() == "escape" {
            window.prevent_default();
            cx.stop_propagation();
            self.choose("cancel", cx);
        }
    }

    fn render_choices(
        &self,
        spec: &DialogSpec,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let mut row = div()
            .id("dialog-choices")
            .flex()
            .flex_row()
            .justify_end()
            .gap(px(theme.spacing.sm));
        for item in &spec.choices {
            let id = item.id;
            let button = Button::new(format!("dialog-choice-{id}"), item.label.clone(), item.kind)
                .on_click(cx.listener(move |view, _, _, cx| view.choose(id, cx)))
                .render(cx);
            row = row.child(button);
        }
        row
    }
}

impl Focusable for DecisionDialogView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl DecisionDialogView {
    fn render_panel(
        &self,
        spec: &DialogSpec,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let choices = self.render_choices(spec, theme, cx);
        div()
            .id("decision-dialog")
            .debug_selector(|| "decision-dialog".to_owned())
            .role(Role::Dialog)
            .aria_label(spec.title.clone())
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
            .min_w(px(320.0))
            .max_w(px(520.0))
            .p(px(theme.spacing.lg))
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .text_color(theme.palette.text)
            .child(
                div()
                    .id(SharedString::from("decision-dialog-title"))
                    .role(Role::Heading)
                    .aria_level(2)
                    .text_size(px(theme.text.lg))
                    .child(spec.title.clone()),
            )
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.text)
                    .child(spec.message.clone()),
            )
            .child(choices)
    }
}

impl Render for DecisionDialogView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let Some(spec) = self.spec.clone() else {
            return div().id("decision-dialog-hidden").into_any_element();
        };
        let panel = self.render_panel(&spec, theme, cx);
        div()
            .id("decision-dialog-overlay")
            .debug_selector(|| "decision-dialog-overlay".to_owned())
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .p(px(theme.spacing.xl))
            .bg(theme.palette.background.opacity(0.75))
            .child(panel)
            .into_any_element()
    }
}
