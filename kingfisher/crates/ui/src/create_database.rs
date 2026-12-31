//! Form and status view for creating a database.

#[cfg(test)]
mod tests;

mod render_parts;
mod translate_errors;

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{
    App, AppContext as _, ClickEvent, Context, Entity, IntoElement, Render, Role, Stateful,
    WeakEntity, Window, div, prelude::*, px,
};
use kingfisher_app::create_database::{CreateDatabaseRequest, CreateDatabaseState};
use kingfisher_app::name_file;

use self::render_parts::{create_error, created_result, field_box, file_field};

use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

/// Events the create-database form reports to its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CreateDatabaseEvent {
    /// The form values changed.
    Edited(CreateDatabaseRequest),
    /// The user submitted the form.
    Submit(CreateDatabaseRequest),
    /// The user cancelled the running creation.
    Cancel,
}

type Handler = Rc<dyn Fn(CreateDatabaseEvent, &mut App)>;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Path,
    Title,
    Description,
}

#[derive(Clone, Copy)]
struct StatusLook {
    language: Language,
    theme: Theme,
}

/// The create-database form and its flow state.
pub struct CreateDatabaseView {
    path: Entity<TextInputView>,
    title: Entity<TextInputView>,
    description: Entity<TextInputView>,
    folder: PathBuf,
    file_edited: bool,
    state: CreateDatabaseState,
    last_request: CreateDatabaseRequest,
    handler: Option<Handler>,
}

impl CreateDatabaseView {
    /// Creates the empty form.
    pub fn new(cx: &mut Context<Self>) -> Self {
        let weak = cx.weak_entity();
        let language = Language::current(cx);
        let state = CreateDatabaseState::default();
        Self {
            path: make_input(cx, weak.clone(), Field::Path, language),
            title: make_input(cx, weak.clone(), Field::Title, language),
            description: make_input(cx, weak, Field::Description, language),
            folder: PathBuf::new(),
            file_edited: false,
            last_request: state.request().clone(),
            state,
            handler: None,
        }
    }

    /// Sets the callback receiving form events.
    pub fn set_event_handler(&mut self, handler: impl Fn(CreateDatabaseEvent, &mut App) + 'static) {
        self.handler = Some(Rc::new(handler));
    }

    /// Sets the folder where the new database file is created.
    pub fn set_folder(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        if self.folder != folder {
            self.folder = folder;
            cx.notify();
        }
    }

    /// Applies the state of its flow without overwriting an active draft.
    pub fn set_state(&mut self, state: CreateDatabaseState, cx: &mut Context<Self>) {
        let changed = state.request() != &self.last_request;
        self.state = state;
        if changed {
            self.write_request(cx);
        }
        cx.notify();
    }

    /// The current form values.
    pub fn request(&self, cx: &App) -> CreateDatabaseRequest {
        let stem = self.path.read(cx).text();
        let trimmed = stem.trim();
        let file_name = if trimmed.to_ascii_lowercase().ends_with(".duckdb") {
            trimmed.to_owned()
        } else {
            format!("{trimmed}.duckdb")
        };
        let target = if self.folder.as_os_str().is_empty() {
            PathBuf::from(file_name)
        } else {
            self.folder.join(file_name)
        };
        CreateDatabaseRequest {
            target,
            title: self.title.read(cx).text(),
            description: self.description.read(cx).text(),
        }
    }

    /// Whether creation is running.
    pub fn is_running(&self) -> bool {
        self.state.is_running()
    }

    fn write_request(&mut self, cx: &mut Context<Self>) {
        let request = self.state.request().clone();
        if self.folder.as_os_str().is_empty()
            && let Some(parent) = request
                .target
                .parent()
                .filter(|parent| !parent.as_os_str().is_empty())
        {
            self.folder = parent.to_path_buf();
        }
        let stem = request
            .target
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default();
        set_text(&self.path, stem, cx);
        set_text(&self.title, &request.title, cx);
        set_text(&self.description, &request.description, cx);
        self.file_edited = false;
        self.last_request = request;
    }

    fn on_field_changed(&mut self, field: Field, text: &str, cx: &mut Context<Self>) {
        if field == Field::Title && !self.file_edited {
            let stem = name_file::suggest_stem(text);
            set_text(&self.path, &stem, cx);
        } else if field == Field::Path {
            self.file_edited = true;
        }
        self.emit_edited(cx);
    }

    fn emit(&self, event: CreateDatabaseEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }

    fn emit_edited(&mut self, cx: &mut Context<Self>) {
        let request = self.request(cx);
        self.last_request = request.clone();
        self.emit(CreateDatabaseEvent::Edited(request), cx);
        cx.notify();
    }

    fn emit_submit(&mut self, cx: &mut Context<Self>) {
        let request = self.request(cx);
        self.last_request = request.clone();
        self.emit(CreateDatabaseEvent::Submit(request), cx);
    }

    fn render_fields(&self, language: Language, theme: Theme, cx: &mut Context<Self>) -> gpui::Div {
        let submit = Button::new(
            "manage-create-submit",
            tr!(language, "manage.create.submit"),
            ButtonKind::Primary,
        )
        .disabled(self.state.is_running())
        .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
            view.emit_submit(cx);
        }))
        .render(cx);
        div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .child(field_box(
                theme,
                tr!(language, "manage.create.title").to_owned(),
                self.title.clone(),
                "manage-create-title-field",
            ))
            .child(file_field(language, theme, self.path.clone()))
            .child(field_box(
                theme,
                tr!(language, "manage.create.description").to_owned(),
                self.description.clone(),
                "manage-create-description-field",
            ))
            .child(div().flex().flex_row().justify_end().w_full().child(submit))
    }

    fn render_body(
        &self,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let form = div()
            .id("manage-create-form")
            .debug_selector(|| "manage-create-form".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .child(self.render_fields(language, theme, cx));
        self.render_status(StatusLook { language, theme }, form, cx)
    }

    fn render_status(
        &self,
        look: StatusLook,
        mut form: Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let language = look.language;
        let theme = look.theme;
        if self.state.is_running() {
            let cancel = Button::new(
                "manage-cancel-create",
                tr!(language, "manage.cancel"),
                ButtonKind::Secondary,
            )
            .on_click(cx.listener(|view, _: &ClickEvent, _, cx| {
                view.emit(CreateDatabaseEvent::Cancel, cx);
            }))
            .render(cx);
            form = form.child(
                div()
                    .id("manage-create-progress")
                    .debug_selector(|| "manage-create-progress".to_owned())
                    .role(Role::Status)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(theme.spacing.sm))
                    .child(tr!(language, "manage.create.working"))
                    .child(cancel),
            );
        }
        if let Some(created) = self.state.created() {
            form = form.child(created_result(language, created, theme));
        }
        if let Some(error) = self.state.error() {
            form = form.child(create_error(language, error, theme));
        }
        form
    }
}

impl Render for CreateDatabaseView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        self.render_body(language, theme, cx)
    }
}

fn make_input(
    cx: &mut Context<CreateDatabaseView>,
    weak: WeakEntity<CreateDatabaseView>,
    field: Field,
    language: Language,
) -> Entity<TextInputView> {
    let (placeholder, label) = match field {
        Field::Path => (
            tr!(language, "manage.create.path_placeholder"),
            tr!(language, "manage.create.path"),
        ),
        Field::Title => (
            tr!(language, "manage.create.title_placeholder"),
            tr!(language, "manage.create.title"),
        ),
        Field::Description => (
            tr!(language, "manage.create.description_placeholder"),
            tr!(language, "manage.create.description"),
        ),
    };
    cx.new(move |cx| {
        let change_weak = weak.clone();
        TextInputView::new(cx, placeholder, label, false)
            .on_change(move |text, cx| {
                let weak = change_weak.clone();
                cx.defer(move |cx| {
                    drop(weak.update(cx, |view, cx| view.on_field_changed(field, &text, cx)));
                });
            })
            .on_submit(move |_, _, cx| {
                let weak = weak.clone();
                cx.defer(move |cx| {
                    drop(weak.update(cx, |view, cx| view.emit_submit(cx)));
                });
            })
    })
}

fn set_text(entity: &Entity<TextInputView>, text: &str, cx: &mut Context<CreateDatabaseView>) {
    entity.update(cx, |input, cx| {
        if input.text() != text {
            input.set_text(text, cx);
        }
    });
}
