//! Form and status view for creating a database.

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui::{
    App, AppContext as _, ClickEvent, Context, Entity, IntoElement, Render, Role, Stateful,
    WeakEntity, Window, div, prelude::*, px,
};
use kingfisher_app::create_database::{
    CreateDatabaseError, CreateDatabaseRequest, CreateDatabaseState, CreatedDatabase,
};

use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr, tr_args};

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

#[derive(Clone, Copy)]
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
            last_request: state.request().clone(),
            state,
            handler: None,
        }
    }

    /// Sets the callback receiving form events.
    pub fn set_event_handler(&mut self, handler: impl Fn(CreateDatabaseEvent, &mut App) + 'static) {
        self.handler = Some(Rc::new(handler));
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
        CreateDatabaseRequest {
            target: self.path.read(cx).text().into(),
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
        set_text(&self.path, &request.target.to_string_lossy(), cx);
        set_text(&self.title, &request.title, cx);
        set_text(&self.description, &request.description, cx);
        self.last_request = request;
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
            .flex_row()
            .flex_wrap()
            .items_end()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .child(field_box(
                theme,
                tr!(language, "manage.create.path").to_owned(),
                self.path.clone(),
                "manage-create-path-field",
            ))
            .child(field_box(
                theme,
                tr!(language, "manage.create.title").to_owned(),
                self.title.clone(),
                "manage-create-title-field",
            ))
            .child(field_box(
                theme,
                tr!(language, "manage.create.description").to_owned(),
                self.description.clone(),
                "manage-create-description-field",
            ))
            .child(submit)
    }

    fn render_body(
        &self,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let form = div()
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

fn set_text(entity: &Entity<TextInputView>, text: &str, cx: &mut Context<CreateDatabaseView>) {
    entity.update(cx, |input, cx| {
        if input.text() != text {
            input.set_text(text, cx);
        }
    });
}

fn field_box(
    theme: Theme,
    label: String,
    input: Entity<TextInputView>,
    id: &'static str,
) -> gpui::Div {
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
        .child(
            div()
                .id(id)
                .debug_selector(move || id.to_owned())
                .child(input),
        )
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
            .on_change(move |_, cx| {
                let weak = change_weak.clone();
                cx.defer(move |cx| {
                    drop(weak.update(cx, |view, cx| view.emit_edited(cx)));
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

fn created_result(
    language: Language,
    created: &CreatedDatabase,
    theme: Theme,
) -> Stateful<gpui::Div> {
    div()
        .id("manage-create-result")
        .debug_selector(|| "manage-create-result".to_owned())
        .role(Role::Status)
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.success)
        .child(tr_args!(
            language,
            "manage.create.done",
            "path" => created.path.to_string_lossy().to_string()
        ))
}

fn create_error(
    language: Language,
    error: &CreateDatabaseError,
    theme: Theme,
) -> Stateful<gpui::Div> {
    div()
        .id("manage-create-error")
        .debug_selector(|| "manage-create-error".to_owned())
        .role(Role::Alert)
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.danger)
        .child(tr_args!(
            language,
            "manage.create.error",
            "detail" => error.to_string()
        ))
        .child(tr!(language, "manage.create.error_action"))
}
