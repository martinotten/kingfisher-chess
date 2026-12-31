//! Progress and result view for exporting database games.

#[cfg(test)]
mod tests;

mod translate_errors;

use std::rc::Rc;

use gpui::{
    App, ClickEvent, Context, IntoElement, Render, Role, Stateful, Window, div, prelude::*, px,
};
use kingfisher_app::export_games::{
    ExportGamesError, ExportGamesState, ExportProgress, ExportSummary,
};

use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::translate_text::{Language, format_integer, format_number, tr, tr_args};

/// Events reported by the export progress view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportGamesEvent {
    /// The user cancelled the running export.
    Cancel,
}

type Handler = Rc<dyn Fn(ExportGamesEvent, &mut App)>;

#[derive(Clone, Copy)]
struct ViewLook {
    language: Language,
    theme: Theme,
}

/// Displays the state of one export flow.
pub struct ExportGamesView {
    state: ExportGamesState,
    handler: Option<Handler>,
}

impl ExportGamesView {
    /// Creates an idle export view.
    pub fn new() -> Self {
        Self {
            state: ExportGamesState::default(),
            handler: None,
        }
    }

    /// Sets the callback receiving view events.
    pub fn set_event_handler(&mut self, handler: impl Fn(ExportGamesEvent, &mut App) + 'static) {
        self.handler = Some(Rc::new(handler));
    }

    /// Shows the current state of its export flow.
    pub fn set_state(&mut self, state: ExportGamesState, cx: &mut Context<Self>) {
        self.state = state;
        cx.notify();
    }

    /// The export state currently shown.
    pub fn state(&self) -> &ExportGamesState {
        &self.state
    }

    /// Whether an export is running.
    pub fn is_running(&self) -> bool {
        self.state.is_running()
    }

    fn emit(&self, event: ExportGamesEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }

    fn render_progress(
        &self,
        look: ViewLook,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        if self.state.is_running() {
            return Some(self.running_block(look, self.state.progress(), cx));
        }
        if let Some(summary) = self.state.summary() {
            return Some(summary_block(look.language, look.theme, summary));
        }
        self.state
            .error()
            .map(|error| error_block(look.language, look.theme, error))
    }

    fn running_block(
        &self,
        look: ViewLook,
        progress: ExportProgress,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let language = look.language;
        let theme = look.theme;
        let text = tr_args!(
            language,
            "manage.export.progress",
            "games" => format_integer(language, progress.games.min(i64::MAX as u64) as i64),
            "bytes" => format_bytes(language, progress.bytes)
        );
        let cancel = Button::new(
            "manage-cancel-export",
            tr!(language, "manage.cancel"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit(ExportGamesEvent::Cancel, cx);
        }))
        .render(cx);
        div()
            .id("manage-export-progress")
            .debug_selector(|| "manage-export-progress".to_owned())
            .role(Role::Status)
            .aria_label(text.clone())
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.sm))
            .text_size(px(theme.text.sm))
            .text_color(theme.palette.muted_text)
            .child(text)
            .child(div().flex_none().child(cancel))
    }
}

impl Default for ExportGamesView {
    fn default() -> Self {
        Self::new()
    }
}

impl Render for ExportGamesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = ViewLook {
            language: Language::current(cx),
            theme: Theme::current(cx),
        };
        self.render_progress(look, cx)
            .unwrap_or_else(|| div().id("manage-export-idle"))
    }
}

fn summary_block(language: Language, theme: Theme, summary: ExportSummary) -> Stateful<gpui::Div> {
    let text = tr_args!(
        language,
        "manage.export.done",
        "games" => format_integer(language, summary.games.min(i64::MAX as u64) as i64),
        "bytes" => format_bytes(language, summary.bytes)
    );
    div()
        .id("manage-export-done")
        .debug_selector(|| "manage-export-done".to_owned())
        .role(Role::Status)
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.success)
        .child(text)
}

fn error_block(language: Language, theme: Theme, error: &ExportGamesError) -> Stateful<gpui::Div> {
    let problem = translate_errors::error_problem(language, error);
    div()
        .id("manage-export-error")
        .debug_selector(|| "manage-export-error".to_owned())
        .role(Role::Alert)
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.danger)
        .child(problem.message)
        .child(problem.action)
}

fn format_bytes(language: Language, bytes: u64) -> String {
    let mib = bytes as f64 / (1024.0 * 1024.0);
    if mib >= 1.0 {
        tr_args!(
            language,
            "manage.size.mib",
            "value" => format_number(language, mib, 1)
        )
    } else {
        let kib = (bytes as f64 / 1024.0).max(0.0);
        tr_args!(
            language,
            "manage.size.kib",
            "value" => format_number(language, kib, 1)
        )
    }
}
