#![allow(
    clippy::excessive_nesting,
    clippy::too_many_lines,
    reason = "the databases page shows its list, forms, progress and dialogs in one view"
)]

//! The databases page: list, create, import, export, rename and remove.

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyElement, App, AppContext as _, ClickEvent, Context, Entity, ExternalPaths, FocusHandle,
    Focusable, IntoElement, KeyDownEvent, ListAlignment, ListState, Render, Role, Stateful, Window,
    div, list, prelude::*, px,
};
use kingfisher_app::create_database::CreateDatabaseRequest;
use kingfisher_app::import_games::{DamageKind, ImportPhase};
use kingfisher_app::manage_databases::ManageDatabasesState;

use crate::apply_theme::{Button, ButtonKind, EmptyState, Theme, progress_bar};
use crate::enter_text::TextInputView;
use crate::report_problem::{Notice, Problem, render_notice};
use crate::translate_text::{Language, format_integer, format_number, tr, tr_args, tr_plural};

const ROW_HEIGHT: f32 = 52.0;

/// Closure that reads the database page state from its owner.
pub(crate) type ManageReader = Rc<dyn Fn(&App) -> Option<ManageDatabasesState>>;

/// Read access from the view to the app flow's database state.
pub struct ManageDatabasesAccess {
    read: ManageReader,
}

impl ManageDatabasesAccess {
    /// Creates an access from a reader closure.
    pub fn new(read: impl Fn(&App) -> Option<ManageDatabasesState> + 'static) -> Self {
        Self {
            read: Rc::new(read),
        }
    }

    fn read(&self, cx: &App) -> Option<ManageDatabasesState> {
        (self.read)(cx)
    }
}

/// Events the database page reports to its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ManageDatabasesEvent {
    /// Refresh the database list.
    Refresh,
    /// Select one database.
    Select(PathBuf),
    /// Open the selected database's games page.
    OpenDatabase(PathBuf),
    /// The create form changed.
    EditCreate(CreateDatabaseRequest),
    /// Create the database described by the form.
    Create,
    /// Ask for PGN files and import them into this database.
    Import(PathBuf),
    /// PGN files were dropped on the window.
    DropImport(Vec<PathBuf>),
    /// Ask where to export this database and start.
    Export(PathBuf),
    /// Start the rename form for this database.
    AskRename(PathBuf),
    /// Change the proposed rename file name.
    RenameEdited(String),
    /// Confirm the rename form.
    ConfirmRename,
    /// Cancel the rename form.
    CancelRename,
    /// Ask before removing this database.
    AskRemove(PathBuf),
    /// Confirm removal of the asked database.
    ConfirmRemove,
    /// Cancel the removal question.
    CancelRemove,
    /// Cancel the running create/import/export job.
    CancelRunning,
    /// Dismiss the current error.
    DismissError,
}

type EventHandler = Rc<dyn Fn(ManageDatabasesEvent, &mut App)>;

/// The database management page.
pub struct ManageDatabasesView {
    access: ManageDatabasesAccess,
    state: Option<ManageDatabasesState>,
    handler: Option<EventHandler>,
    create_path: Entity<TextInputView>,
    create_title: Entity<TextInputView>,
    create_description: Entity<TextInputView>,
    rename_input: Entity<TextInputView>,
    list_state: ListState,
    focus_handle: FocusHandle,
    rows_len: usize,
    selected_index: Option<usize>,
    import_started: Option<(u64, Instant)>,
    import_total_bytes: Option<u64>,
}

impl ManageDatabasesView {
    /// Creates the page from its access.
    pub fn new(access: ManageDatabasesAccess, cx: &mut Context<Self>) -> Self {
        let weak_weak = cx.weak_entity();
        let weak = weak_weak;
        let language = Language::current(cx);
        let path_weak = weak.clone();
        let create_path = cx.new(move |cx| {
            let placeholder = tr!(language, "manage.create.path_placeholder");
            let label = tr!(language, "manage.create.path");
            TextInputView::new(cx, placeholder, label, false).on_change(move |_, cx| {
                let weak = path_weak.clone();
                cx.defer(move |cx| {
                    drop(weak.update(cx, |view, cx| view.emit_create(cx)));
                });
            })
        });
        let title_weak = weak.clone();
        let create_title = cx.new(move |cx| {
            let placeholder = tr!(language, "manage.create.title_placeholder");
            let label = tr!(language, "manage.create.title");
            TextInputView::new(cx, placeholder, label, false).on_change(move |_, cx| {
                let weak = title_weak.clone();
                cx.defer(move |cx| {
                    drop(weak.update(cx, |view, cx| view.emit_create(cx)));
                });
            })
        });
        let description_weak = weak.clone();
        let create_description = cx.new(move |cx| {
            let placeholder = tr!(language, "manage.create.description_placeholder");
            let label = tr!(language, "manage.create.description");
            TextInputView::new(cx, placeholder, label, false).on_change(move |_, cx| {
                let weak = description_weak.clone();
                cx.defer(move |cx| {
                    drop(weak.update(cx, |view, cx| view.emit_create(cx)));
                });
            })
        });
        let rename_weak = weak;
        let rename_input = cx.new(move |cx| {
            let placeholder = tr!(language, "manage.rename.placeholder");
            let label = tr!(language, "manage.rename.label");
            TextInputView::new(cx, placeholder, label, false).on_change(move |text, cx| {
                drop(rename_weak.update(cx, |view, cx| {
                    view.emit(ManageDatabasesEvent::RenameEdited(text), cx);
                }));
            })
        });
        let initial = access.read(cx);
        let mut view = Self {
            access,
            state: None,
            handler: None,
            create_path,
            create_title,
            create_description,
            rename_input,
            list_state: ListState::new(0, ListAlignment::Top, px(ROW_HEIGHT)),
            focus_handle: cx.focus_handle().tab_stop(true),
            rows_len: 0,
            selected_index: None,
            import_started: None,
            import_total_bytes: None,
        };
        if let Some(state) = initial {
            view.install_state(state, cx);
        }
        view
    }

    /// Sets the callback receiving view events.
    pub fn set_event_handler(
        &mut self,
        handler: impl Fn(ManageDatabasesEvent, &mut App) + 'static,
    ) {
        self.handler = Some(Rc::new(handler));
    }

    /// Reads the state again and updates the view.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let next = self.access.read(cx);
        match next {
            Some(state) => {
                self.install_state(state, cx);
                cx.notify();
            }
            None => {
                self.state = None;
                cx.notify();
            }
        }
    }

    /// The currently shown state.
    pub fn state(&self) -> Option<&ManageDatabasesState> {
        self.state.as_ref()
    }

    /// Focuses the database list for keyboard use.
    pub fn focus_list(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    fn emit(&self, event: ManageDatabasesEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }

    fn emit_create(&mut self, cx: &mut Context<Self>) {
        let target = PathBuf::from(self.create_path.read(cx).text());
        let title = self.create_title.read(cx).text();
        let description = self.create_description.read(cx).text();
        self.emit(
            ManageDatabasesEvent::EditCreate(CreateDatabaseRequest {
                target,
                title,
                description,
            }),
            cx,
        );
    }

    fn install_state(&mut self, state: ManageDatabasesState, cx: &mut Context<Self>) {
        if self.rows_len != state.entries().len() {
            self.list_state
                .splice(0..self.rows_len, state.entries().len());
            self.rows_len = state.entries().len();
        }
        self.selected_index = state.selected().and_then(|selected| {
            state
                .entries()
                .iter()
                .position(|entry| entry.path == selected)
        });
        let request = state.create().request();
        set_text(&self.create_path, &request.target.to_string_lossy(), cx);
        set_text(&self.create_title, &request.title, cx);
        set_text(&self.create_description, &request.description, cx);
        if let Some(question) = state.rename_question() {
            set_text(&self.rename_input, &question.name, cx);
        }
        let import = state.import();
        let generation = import.generation();
        if import.is_running() {
            if self.import_started.is_none_or(|(old, _)| old != generation) {
                self.import_started = Some((generation, Instant::now()));
                self.import_total_bytes = import.request().map(|request| {
                    request
                        .sources
                        .iter()
                        .filter_map(|path| std::fs::metadata(path).ok().map(|meta| meta.len()))
                        .sum()
                });
            }
        } else if self
            .import_started
            .is_some_and(|(old, _)| old == generation)
        {
            self.import_started = None;
            if self.import_total_bytes == Some(0) {
                self.import_total_bytes = None;
            }
        }
        self.state = Some(state);
    }

    fn on_game_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let len = state.entries().len();
        if len == 0 {
            return;
        }
        let current = self
            .selected_index
            .or_else(|| {
                state.selected().and_then(|selected| {
                    state
                        .entries()
                        .iter()
                        .position(|entry| entry.path == selected)
                })
            })
            .unwrap_or(0) as isize;
        if event.keystroke.key.as_str() == "enter" {
            if let Some(entry) = state.entries().get(current as usize) {
                let path = entry.path.clone();
                self.emit(ManageDatabasesEvent::OpenDatabase(path), cx);
            }
            return;
        }
        let next = match event.keystroke.key.as_str() {
            "down" => (current + 1).min(len as isize - 1),
            "up" => (current - 1).max(0),
            "home" => 0,
            "end" => len as isize - 1,
            _ => current,
        } as usize;
        if let Some(entry) = state.entries().get(next) {
            let path = entry.path.clone();
            self.selected_index = Some(next);
            self.list_state.scroll_to_reveal_item(next);
            self.emit(ManageDatabasesEvent::Select(path), cx);
        }
    }

    fn render_toolbar(
        &self,
        language: Language,
        state: &ManageDatabasesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let selected = state.selected().map(Path::to_path_buf);
        let busy = state.create().is_running()
            || state.import().is_running()
            || state.export().is_running();
        let mut bar = div()
            .id("manage-toolbar")
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0();
        let refresh = Button::new(
            "manage-refresh",
            tr!(language, "manage.refresh"),
            ButtonKind::Secondary,
        )
        .disabled(state.loading())
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit(ManageDatabasesEvent::Refresh, cx);
        }))
        .render(cx);
        bar = bar.child(refresh);
        let open = Button::new(
            "manage-open",
            tr!(language, "manage.open"),
            ButtonKind::Primary,
        )
        .disabled(selected.is_none())
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            if let Some(path) = view
                .state
                .as_ref()
                .and_then(|state| state.selected().map(Path::to_path_buf))
            {
                view.emit(ManageDatabasesEvent::OpenDatabase(path), cx);
            }
        }))
        .render(cx);
        bar = bar.child(open);
        let import = Button::new(
            "manage-import",
            tr!(language, "manage.import"),
            ButtonKind::Secondary,
        )
        .disabled(selected.is_none() || busy)
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            if let Some(path) = view
                .state
                .as_ref()
                .and_then(|state| state.selected().map(Path::to_path_buf))
            {
                view.emit(ManageDatabasesEvent::Import(path), cx);
            }
        }))
        .render(cx);
        bar = bar.child(import);
        let export = Button::new(
            "manage-export",
            tr!(language, "manage.export"),
            ButtonKind::Secondary,
        )
        .disabled(selected.is_none() || busy)
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            if let Some(path) = view
                .state
                .as_ref()
                .and_then(|state| state.selected().map(Path::to_path_buf))
            {
                view.emit(ManageDatabasesEvent::Export(path), cx);
            }
        }))
        .render(cx);
        bar = bar.child(export);
        let rename = Button::new(
            "manage-rename",
            tr!(language, "manage.rename"),
            ButtonKind::Secondary,
        )
        .disabled(selected.is_none() || busy)
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            if let Some(path) = view
                .state
                .as_ref()
                .and_then(|state| state.selected().map(Path::to_path_buf))
            {
                view.emit(ManageDatabasesEvent::AskRename(path), cx);
            }
        }))
        .render(cx);
        bar = bar.child(rename);
        let remove = Button::new(
            "manage-remove",
            tr!(language, "manage.remove"),
            ButtonKind::Danger,
        )
        .disabled(selected.is_none() || busy)
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            if let Some(path) = view
                .state
                .as_ref()
                .and_then(|state| state.selected().map(Path::to_path_buf))
            {
                view.emit(ManageDatabasesEvent::AskRemove(path), cx);
            }
        }))
        .render(cx);
        bar.child(remove)
    }

    fn render_create_form(
        &self,
        language: Language,
        state: &ManageDatabasesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let running = state.create().is_running();
        let create = Button::new(
            "manage-create-submit",
            tr!(language, "manage.create.submit"),
            ButtonKind::Primary,
        )
        .disabled(running)
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit_create(cx);
            view.emit(ManageDatabasesEvent::Create, cx);
        }))
        .render(cx);
        div()
            .id("manage-create-form")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .p(px(theme.spacing.sm))
            .child(
                div()
                    .id("manage-create-heading")
                    .role(Role::Heading)
                    .aria_level(3)
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.text)
                    .child(tr!(language, "manage.create.heading")),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_end()
                    .gap(px(theme.spacing.sm))
                    .w_full()
                    .min_w_0()
                    .child(field_wrapper(
                        theme,
                        tr!(language, "manage.create.path"),
                        self.create_path.clone(),
                    ))
                    .child(field_wrapper(
                        theme,
                        tr!(language, "manage.create.title"),
                        self.create_title.clone(),
                    ))
                    .child(field_wrapper(
                        theme,
                        tr!(language, "manage.create.description"),
                        self.create_description.clone(),
                    ))
                    .child(create),
            )
            .when_some(state.create().created(), |form, created| {
                form.child(
                    div()
                        .id("manage-create-result")
                        .role(Role::Status)
                        .text_size(px(theme.text.xs))
                        .text_color(theme.palette.success)
                        .child(tr_args!(
                            language,
                            "manage.create.done",
                            "path" => created.path.to_string_lossy().to_string()
                        )),
                )
            })
    }

    fn render_import_progress(
        &self,
        language: Language,
        state: &ManageDatabasesState,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        let import = state.import();
        let theme = Theme::current(cx);
        if import.is_running() {
            let progress = import.progress();
            let elapsed = self
                .import_started
                .map_or(0.0, |(_, start)| start.elapsed().as_secs_f64());
            let rate = if elapsed > 0.0 {
                progress.games as f64 / elapsed
            } else {
                0.0
            };
            let remaining = self.import_total_bytes.and_then(|total| {
                if progress.bytes_read >= total || rate <= 0.0 {
                    None
                } else {
                    let bytes_per_sec = progress.bytes_read as f64 / elapsed;
                    (bytes_per_sec > 0.0).then(|| {
                        Duration::from_secs_f64(
                            (total - progress.bytes_read) as f64 / bytes_per_sec,
                        )
                    })
                }
            });
            let phase = match progress.phase {
                ImportPhase::Reading => tr!(language, "manage.import.phase_reading"),
                ImportPhase::Sorting => tr!(language, "manage.import.phase_sorting"),
            };
            let mut details = tr_args!(
                language,
                "manage.import.progress",
                "phase" => phase,
                "games" => format_integer(language, progress.games.min(i64::MAX as u64) as i64),
                "rate" => format_number(language, rate, 0),
                "damaged" => format_integer(language, progress.damaged_games.min(i64::MAX as u64) as i64)
            );
            if let Some(remaining) = remaining {
                details = format!(
                    "{details} {}",
                    tr_args!(
                        language,
                        "manage.import.remaining",
                        "time" => format_duration(language, remaining)
                    )
                );
            }
            let fraction = self.import_total_bytes.map_or(0.0, |total| {
                if total > 0 {
                    progress.bytes_read as f32 / total as f32
                } else {
                    0.0
                }
            });
            let cancel = Button::new(
                "manage-cancel-import",
                tr!(language, "manage.cancel"),
                ButtonKind::Secondary,
            )
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.emit(ManageDatabasesEvent::CancelRunning, cx);
            }))
            .render(cx);
            return Some(
                div()
                    .id("manage-import-progress")
                    .debug_selector(|| "manage-import-progress".to_owned())
                    .role(Role::Status)
                    .aria_label(details.clone())
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.xs))
                    .w_full()
                    .min_w_0()
                    .child(progress_bar(cx, "manage-import-bar", details, fraction))
                    .child(cancel),
            );
        }
        if let Some(summary) = import.summary() {
            let damaged_label = tr_plural!(
                language,
                "manage.import.damaged.one",
                "manage.import.damaged.other",
                summary.damaged_games
            );
            let text = tr_args!(
                language,
                "manage.import.summary",
                "games" => format_integer(language, summary.games.min(i64::MAX as u64) as i64),
                "skipped" => format_integer(language, summary.skipped_games.min(i64::MAX as u64) as i64),
                "damaged" => damaged_label
            );
            let mut block = div()
                .id("manage-import-summary")
                .debug_selector(|| "manage-import-summary".to_owned())
                .role(Role::Status)
                .aria_label(text.clone())
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .w_full()
                .min_w_0()
                .p(px(theme.spacing.sm))
                .rounded(px(theme.radius.sm))
                .border_1()
                .border_color(theme.palette.border)
                .bg(theme.palette.panel)
                .child(
                    div()
                        .text_size(px(theme.text.sm))
                        .text_color(theme.palette.text)
                        .child(text),
                );
            for damage in import.damaged().iter().take(5) {
                let kind = match damage.kind {
                    DamageKind::InvalidFen => tr!(language, "manage.damage.invalid_fen"),
                    DamageKind::UnsupportedVariant => {
                        tr!(language, "manage.damage.unsupported_variant")
                    }
                    DamageKind::IllegalMove => tr!(language, "manage.damage.illegal_move"),
                    DamageKind::UnterminatedComment => {
                        tr!(language, "manage.damage.unterminated_comment")
                    }
                    DamageKind::TooLarge => tr!(language, "manage.damage.too_large"),
                };
                let line = tr_args!(
                    language,
                    "manage.damage.line",
                    "game" => format_integer(language, damage.game.min(i64::MAX as u64) as i64),
                    "kind" => kind,
                    "source" => damage.source.to_string_lossy().to_string()
                );
                block = block.child(
                    div()
                        .text_size(px(theme.text.xs))
                        .text_color(theme.palette.muted_text)
                        .child(line),
                );
            }
            if summary.damaged_games > 0 {
                block = block.child(
                    div()
                        .text_size(px(theme.text.xs))
                        .text_color(theme.palette.muted_text)
                        .child(tr!(language, "manage.import.damaged_hint")),
                );
            }
            return Some(block);
        }
        if import.is_running() {
            return None;
        }
        None
    }

    fn render_export_progress(
        &self,
        language: Language,
        state: &ManageDatabasesState,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        let export = state.export();
        let theme = Theme::current(cx);
        if export.is_running() {
            let progress = export.progress();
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
                view.emit(ManageDatabasesEvent::CancelRunning, cx);
            }))
            .render(cx);
            return Some(
                div()
                    .id("manage-export-progress")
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
                    .child(cancel),
            );
        }
        if let Some(summary) = export.summary() {
            let text = tr_args!(
                language,
                "manage.export.done",
                "games" => format_integer(language, summary.games.min(i64::MAX as u64) as i64),
                "bytes" => format_bytes(language, summary.bytes)
            );
            return Some(
                div()
                    .id("manage-export-done")
                    .role(Role::Status)
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.success)
                    .child(text),
            );
        }
        None
    }

    fn render_rename_form(
        &self,
        language: Language,
        state: &ManageDatabasesState,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        let question = state.rename_question()?;
        let theme = Theme::current(cx);
        let save = Button::new(
            "manage-rename-save",
            tr!(language, "manage.rename.save"),
            ButtonKind::Primary,
        )
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit(ManageDatabasesEvent::ConfirmRename, cx);
        }))
        .render(cx);
        let cancel = Button::new(
            "manage-rename-cancel",
            tr!(language, "manage.cancel"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit(ManageDatabasesEvent::CancelRename, cx);
        }))
        .render(cx);
        Some(
            div()
                .id("manage-rename-form")
                .role(Role::Group)
                .aria_label(tr_args!(
                    language,
                    "manage.rename.heading",
                    "name" => question.from.to_string_lossy().to_string()
                ))
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .w_full()
                .min_w_0()
                .p(px(theme.spacing.sm))
                .rounded(px(theme.radius.sm))
                .border_1()
                .border_color(theme.palette.accent)
                .bg(theme.palette.panel)
                .child(
                    div()
                        .text_size(px(theme.text.sm))
                        .text_color(theme.palette.text)
                        .child(tr_args!(
                            language,
                            "manage.rename.heading",
                            "name" => question.from.to_string_lossy().to_string()
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(theme.spacing.xs))
                        .child(self.rename_input.clone())
                        .child(save)
                        .child(cancel),
                ),
        )
    }

    fn render_remove_question(
        &self,
        language: Language,
        state: &ManageDatabasesState,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        let question = state.remove_question()?;
        let theme = Theme::current(cx);
        let remove = Button::new(
            "manage-remove-confirm",
            tr!(language, "manage.remove.confirm"),
            ButtonKind::Danger,
        )
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit(ManageDatabasesEvent::ConfirmRemove, cx);
        }))
        .render(cx);
        let cancel = Button::new(
            "manage-remove-cancel",
            tr!(language, "manage.cancel"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit(ManageDatabasesEvent::CancelRemove, cx);
        }))
        .render(cx);
        Some(
            div()
                .id("manage-remove-question")
                .role(Role::Group)
                .aria_label(tr_args!(
                    language,
                    "manage.remove.question",
                    "title" => question.title.clone()
                ))
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(theme.spacing.sm))
                .w_full()
                .min_w_0()
                .p(px(theme.spacing.sm))
                .rounded(px(theme.radius.sm))
                .border_1()
                .border_color(theme.palette.danger)
                .bg(theme.palette.danger_surface)
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(theme.text.sm))
                        .text_color(theme.palette.text)
                        .child(tr_args!(
                            language,
                            "manage.remove.question",
                            "title" => question.title.clone()
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(px(theme.spacing.xs))
                        .child(cancel)
                        .child(remove),
                ),
        )
    }

    fn render_entries(
        &mut self,
        language: Language,
        state: &ManageDatabasesState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::current(cx);
        let header = div()
            .id("manage-list-header")
            .flex()
            .flex_row()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .px(px(theme.spacing.sm))
            .text_size(px(theme.text.xs))
            .text_color(theme.palette.muted_text)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(tr!(language, "manage.column.database")),
            )
            .child(
                div()
                    .w(px(88.0))
                    .flex_none()
                    .child(tr!(language, "manage.column.size")),
            )
            .child(
                div()
                    .w(px(88.0))
                    .flex_none()
                    .child(tr!(language, "manage.column.games")),
            )
            .child(
                div()
                    .w(px(88.0))
                    .flex_none()
                    .child(tr!(language, "manage.column.players")),
            )
            .child(
                div()
                    .w(px(96.0))
                    .flex_none()
                    .child(tr!(language, "manage.column.dates")),
            );
        let rows = cx.processor(|view, index: usize, _, cx| view.render_entry_item(index, cx));
        let list_box = div()
            .id("manage-list-box")
            .debug_selector(|| "manage-list-box".to_owned())
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .track_focus(&self.focus_handle)
            .tab_index(0)
            .role(Role::List)
            .aria_label(tr!(language, "manage.list.label"))
            .focus(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_key_down(cx.listener(Self::on_game_key))
            .child(list(self.list_state.clone(), rows).size_full());
        if state.entries().is_empty() && !state.loading() {
            return div()
                .id("manage-empty-wrap")
                .debug_selector(|| "manage-empty".to_owned())
                .child(
                    EmptyState::new(
                        "manage-empty",
                        tr!(language, "manage.empty.title"),
                        tr!(language, "manage.empty.description"),
                    )
                    .render(cx),
                )
                .into_any_element();
        }
        div()
            .id("manage-list")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .flex_1()
            .min_h_0()
            .w_full()
            .when(state.is_stale() && !state.entries().is_empty(), |list| {
                list.opacity(0.7)
            })
            .child(header)
            .child(list_box)
            .into_any_element()
    }

    fn render_entry_item(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let Some(state) = self.state.clone() else {
            return div().id("manage-row-missing").into_any_element();
        };
        let Some(entry) = state.entries().get(index).cloned() else {
            return div().id("manage-row-missing").into_any_element();
        };
        let selected = state
            .selected()
            .is_some_and(|selected| selected == entry.path.as_path());
        let title = if entry.title.trim().is_empty() {
            entry
                .path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            entry.title.clone()
        };
        let path_text = entry.path.to_string_lossy().to_string();
        let date_text = match (entry.first_year, entry.last_year) {
            (Some(first), Some(last)) if first == last => {
                format_integer(language, i64::from(first))
            }
            (Some(first), Some(last)) => format!(
                "{}–{}",
                format_integer(language, i64::from(first)),
                format_integer(language, i64::from(last))
            ),
            (Some(first), None) | (None, Some(first)) => format_integer(language, i64::from(first)),
            (None, None) => tr!(language, "explore.unknown").to_owned(),
        };
        let aria = tr_args!(
            language,
            "manage.row.aria",
            "title" => title,
            "games" => format_integer(language, entry.games.min(i64::MAX as u64) as i64),
            "players" => format_integer(language, entry.players.min(i64::MAX as u64) as i64),
            "size" => format_bytes(language, entry.bytes)
        );
        let path = entry.path.clone();
        let path_for_open = path.clone();
        let debug_id = format!("manage-row-{index}");
        div()
            .id(debug_id.clone())
            .debug_selector(move || debug_id)
            .role(Role::ListItem)
            .aria_label(aria)
            .aria_selected(selected)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(theme.spacing.sm))
            .w_full()
            .h(px(ROW_HEIGHT))
            .px(px(theme.spacing.sm))
            .rounded(px(theme.radius.xs))
            .border_1()
            .border_color(if selected {
                theme.palette.accent
            } else {
                theme.palette.panel
            })
            .bg(if selected {
                theme.palette.panel_hover
            } else {
                theme.palette.panel
            })
            .text_size(px(theme.text.sm))
            .text_color(theme.palette.text)
            .cursor_pointer()
            .hover(move |style| style.bg(theme.palette.panel_hover))
            .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                view.selected_index = Some(index);
                view.emit(ManageDatabasesEvent::Select(path.clone()), cx);
                if event.click_count() >= 2 {
                    view.emit(
                        ManageDatabasesEvent::OpenDatabase(path_for_open.clone()),
                        cx,
                    );
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(title))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(theme.text.xs))
                            .text_color(theme.palette.muted_text)
                            .child(path_text),
                    ),
            )
            .child(
                div()
                    .w(px(88.0))
                    .flex_none()
                    .child(format_bytes(language, entry.bytes)),
            )
            .child(div().w(px(88.0)).flex_none().child(format_integer(
                language,
                entry.games.min(i64::MAX as u64) as i64,
            )))
            .child(div().w(px(88.0)).flex_none().child(format_integer(
                language,
                entry.players.min(i64::MAX as u64) as i64,
            )))
            .child(div().w(px(96.0)).flex_none().child(date_text))
            .into_any_element()
    }
}

fn field_wrapper(theme: Theme, label: &'static str, input: Entity<TextInputView>) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .min_w(px(140.0))
        .flex_1()
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(label),
        )
        .child(input)
}

fn set_text(entity: &Entity<TextInputView>, text: &str, cx: &mut Context<ManageDatabasesView>) {
    entity.update(cx, |input, cx| {
        if input.text() != text {
            input.set_text(text, cx);
        }
    });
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

fn format_duration(language: Language, duration: Duration) -> String {
    let seconds = duration.as_secs();
    if seconds >= 60 {
        let minutes = seconds / 60;
        let rest = seconds % 60;
        tr_args!(
            language,
            "manage.time.minutes",
            "minutes" => format_integer(language, minutes.min(i64::MAX as u64) as i64),
            "seconds" => format_integer(language, rest.min(i64::MAX as u64) as i64)
        )
    } else {
        tr_args!(
            language,
            "manage.time.seconds",
            "seconds" => format_integer(language, seconds.min(i64::MAX as u64) as i64)
        )
    }
}

impl Focusable for ManageDatabasesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ManageDatabasesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let Some(state) = self.state.clone() else {
            return div()
                .id("manage-databases-view")
                .flex()
                .flex_col()
                .size_full()
                .bg(theme.palette.background);
        };
        let mut page = div()
            .id("manage-databases-view")
            .debug_selector(|| "manage-databases-view".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .p(px(theme.spacing.lg))
            .relative()
            .size_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(theme.palette.background)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(theme.spacing.md))
                    .w_full()
                    .min_w_0()
                    .child(
                        div()
                            .id("manage-title")
                            .role(Role::Heading)
                            .aria_level(2)
                            .text_size(px(theme.text.lg))
                            .text_color(theme.palette.text)
                            .child(tr!(language, "manage.title")),
                    )
                    .child(
                        div()
                            .text_size(px(theme.text.xs))
                            .text_color(theme.palette.muted_text)
                            .child(state.folder().to_string_lossy().to_string()),
                    ),
            )
            .child(self.render_toolbar(language, &state, cx))
            .child(
                div()
                    .id("manage-drop-hint")
                    .debug_selector(|| "manage-drop-hint".to_owned())
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "manage.drop.hint")),
            );
        if let Some(error) = state.error() {
            let problem = Problem::new(
                tr_args!(language, "manage.error.message", "detail" => error.to_string()),
                tr!(language, "manage.error.action"),
            );
            let dismiss = cx.listener(|view, _: &ClickEvent, _, cx| {
                view.emit(ManageDatabasesEvent::DismissError, cx);
            });
            page = page.child(render_notice(
                cx,
                Notice {
                    id: "manage-error",
                    dismiss_id: "manage-error-dismiss",
                    problem: &problem,
                },
                dismiss,
            ));
        }
        if state.create().is_running() {
            let text = tr!(language, "manage.create.working");
            let cancel = Button::new(
                "manage-cancel-create",
                tr!(language, "manage.cancel"),
                ButtonKind::Secondary,
            )
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.emit(ManageDatabasesEvent::CancelRunning, cx);
            }))
            .render(cx);
            page = page.child(
                div()
                    .id("manage-create-progress")
                    .role(Role::Status)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(theme.spacing.sm))
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(text)
                    .child(cancel),
            );
        }
        if let Some(question) = self.render_remove_question(language, &state, cx) {
            page = page.child(question);
        }
        if let Some(form) = self.render_rename_form(language, &state, cx) {
            page = page.child(form);
        }
        if let Some(progress) = self.render_import_progress(language, &state, cx) {
            page = page.child(progress);
        }
        if let Some(progress) = self.render_export_progress(language, &state, cx) {
            page = page.child(progress);
        }
        page = page
            .child(self.render_create_form(language, &state, cx))
            .child(self.render_entries(language, &state, cx));
        page.on_drop::<ExternalPaths>(cx.listener(|view, paths: &ExternalPaths, _, cx| {
            view.emit(ManageDatabasesEvent::DropImport(paths.paths().to_vec()), cx);
        }))
    }
}
