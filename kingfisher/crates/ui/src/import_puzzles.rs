//! The puzzle list import view: source and target, progress in puzzles and MB, cancel and result.

mod connect_import;
mod describe_choice;
mod render_form;
mod render_progress;
mod render_result;
mod translate_errors;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, Context, FocusHandle, Focusable, IntoElement, Render, Role, Window, div, prelude::*, px,
};
use kingfisher_app::import_puzzles::{
    ImportAction, ImportRequest, ImportSnapshot, ImportTabPhase, PuzzleSource,
};

use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr};

pub use self::connect_import::{ImportAccess, ImportPuzzlesEvent};

type EventHandler = Rc<dyn Fn(ImportPuzzlesEvent, &mut App)>;

/// The puzzle import view shown in one tab or dialog.
pub struct ImportPuzzlesView {
    access: ImportAccess,
    snapshot: Option<Arc<ImportSnapshot>>,
    source: Option<PathBuf>,
    target: Option<PathBuf>,
    event_handler: Option<EventHandler>,
    root_focus: FocusHandle,
}

impl ImportPuzzlesView {
    /// Creates the import view from its tab access.
    pub fn new(access: ImportAccess, cx: &mut Context<Self>) -> Self {
        let snapshot = access.read(cx);
        let mut view = Self {
            access,
            snapshot,
            source: None,
            target: None,
            event_handler: None,
            root_focus: cx.focus_handle().tab_stop(true),
        };
        view.show_imported_paths();
        view
    }

    /// Sets the callback that receives view events.
    pub fn set_event_handler(&mut self, handler: impl Fn(ImportPuzzlesEvent, &mut App) + 'static) {
        self.event_handler = Some(Rc::new(handler));
    }

    /// The current snapshot, if the tab still exists.
    pub fn snapshot(&self) -> Option<&ImportSnapshot> {
        self.snapshot.as_deref()
    }

    /// Supplies the chosen puzzle list path from the owner.
    pub fn set_source(&mut self, source: PathBuf, cx: &mut Context<Self>) {
        self.source = Some(source);
        cx.notify();
    }

    /// Supplies the chosen database target path from the owner.
    pub fn set_target(&mut self, target: PathBuf, cx: &mut Context<Self>) {
        self.target = Some(target);
        cx.notify();
    }

    pub(super) fn clear_paths(&mut self) {
        self.source = None;
        self.target = None;
    }

    /// Reads the access again and redraws when the owner changed the flow.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.snapshot = self.access.read(cx);
        self.show_imported_paths();
        cx.notify();
    }

    /// Keeps the paths of an imported file in the form, so that it can be tried again.
    fn show_imported_paths(&mut self) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        if let Some(PuzzleSource::File(source)) = &snapshot.source {
            self.source = Some(source.clone());
            self.target.clone_from(&snapshot.target);
        }
    }

    /// Moves keyboard focus to the view root.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.root_focus, cx);
    }

    fn emit(&self, event: ImportPuzzlesEvent, cx: &mut App) {
        if let Some(handler) = &self.event_handler {
            handler(event, cx);
        }
    }

    fn dispatch(&mut self, action: ImportAction, cx: &mut Context<Self>) {
        let next = self.access.update(cx, action, Duration::ZERO);
        if let Some(next) = next {
            self.snapshot = Some(next);
        }
        cx.notify();
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        let (Some(source), Some(target)) = (self.source.clone(), self.target.clone()) else {
            return;
        };
        let source = PuzzleSource::File(source);
        self.dispatch(ImportAction::Start(ImportRequest { source, target }), cx);
    }

    fn phase(&self) -> ImportTabPhase {
        self.snapshot
            .as_ref()
            .map(|snapshot| snapshot.phase.clone())
            .unwrap_or(ImportTabPhase::Idle)
    }

    fn render_result(&self, language: Language, cx: &mut Context<Self>) -> impl IntoElement {
        let phase = self.phase();
        let theme = Theme::current(cx);
        let message = render_result::result_message(language, &phase);
        let mut column = div()
            .id("import-result")
            .role(Role::Group)
            .aria_label(message.clone())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(
                div()
                    .text_size(px(theme.text.md))
                    .text_color(if matches!(phase, ImportTabPhase::Failed(_)) {
                        theme.palette.danger
                    } else {
                        theme.palette.text
                    })
                    .child(message),
            );
        if let Some(detail) = render_result::result_detail(language, &phase, theme) {
            column = column.child(detail);
        }
        column
    }

    fn render_phase_body(
        &mut self,
        language: Language,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let phase = self.phase();
        match phase {
            ImportTabPhase::Importing => {
                if let Some(snapshot) = &self.snapshot {
                    render_progress::render_progress(snapshot, language, cx).into_any_element()
                } else {
                    div().into_any_element()
                }
            }
            ImportTabPhase::Idle => self.render_form(language, cx).into_any_element(),
            ImportTabPhase::Succeeded(_) => {
                let theme = Theme::current(cx);
                let mut column = div()
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.sm))
                    .w_full()
                    .min_w_0()
                    .child(self.render_result(language, cx));
                if let Some(snapshot) = &self.snapshot
                    && let Some(invalid) =
                        render_result::render_invalid_lines(language, snapshot, theme)
                {
                    column = column.child(invalid);
                }
                column
                    .child(render_result::render_finished_actions(language, cx))
                    .into_any_element()
            }
            ImportTabPhase::Cancelled | ImportTabPhase::Failed(_) => {
                let theme = Theme::current(cx);
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.sm))
                    .w_full()
                    .child(self.render_result(language, cx))
                    .child(self.render_form(language, cx))
                    .into_any_element()
            }
        }
    }
}

impl Focusable for ImportPuzzlesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.root_focus.clone()
    }
}

impl Render for ImportPuzzlesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let heading = tr!(language, "import.title").to_owned();
        let body = self.render_phase_body(language, cx);
        div()
            .id("import-scroll")
            .debug_selector(|| "import-scroll".to_owned())
            .size_full()
            .overflow_y_scroll()
            .bg(theme.palette.background)
            .child(
                div()
                    .flex()
                    .justify_center()
                    .w_full()
                    .p(px(theme.spacing.md))
                    .child(
                        div()
                            .id("import-puzzles-view")
                            .debug_selector(|| "import-puzzles-view".to_owned())
                            .role(Role::Group)
                            .aria_label(heading)
                            .flex()
                            .flex_col()
                            .gap(px(theme.spacing.sm))
                            .w_full()
                            .max_w(px(560.0))
                            .min_w_0()
                            .track_focus(&self.root_focus)
                            .child(self.render_heading(language, cx))
                            .child(body),
                    ),
            )
    }
}
