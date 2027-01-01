//! The form for title, file name and description of a database.

use gpui::{
    App, AppContext as _, ClickEvent, Context, Entity, KeyDownEvent, Role, Stateful, WeakEntity,
    Window, div, prelude::*, px,
};
use kingfisher_app::browse_databases::{
    DatabaseLabels, ManageDatabasesError, ManageDatabasesState,
};

use super::{ManageDatabasesEvent, ManageDatabasesView};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr, tr_args};

/// The text fields of the form.
pub(super) struct RenameFields {
    title: Entity<TextInputView>,
    name: Entity<TextInputView>,
    description: Entity<TextInputView>,
}

/// The value one field stands for.
type Label = fn(&mut DatabaseLabels) -> &mut String;

impl RenameFields {
    pub(super) fn new(
        view: &WeakEntity<ManageDatabasesView>,
        language: Language,
        cx: &mut Context<ManageDatabasesView>,
    ) -> Self {
        let mut field = |placeholder, label, value| {
            cx.new(|cx| label_field(view, [placeholder, label], value, cx))
        };
        Self {
            title: field(
                tr!(language, "manage.create.title_placeholder"),
                tr!(language, "manage.create.title"),
                |labels| &mut labels.title,
            ),
            name: field(
                tr!(language, "manage.rename.placeholder"),
                tr!(language, "manage.rename.label"),
                |labels| &mut labels.name,
            ),
            description: field(
                tr!(language, "manage.create.description_placeholder"),
                tr!(language, "manage.create.description"),
                |labels| &mut labels.description,
            ),
        }
    }

    pub(super) fn show(&self, labels: &DatabaseLabels, cx: &mut App) {
        show_text(&self.title, &labels.title, cx);
        show_text(&self.name, &labels.name, cx);
        show_text(&self.description, &labels.description, cx);
    }

    fn rows(&self, language: Language, theme: Theme) -> [gpui::Div; 3] {
        let title = tr!(language, "manage.create.title");
        let file = tr!(language, "manage.create.path");
        let description = tr!(language, "manage.create.description");
        [
            labelled_field(theme, title, self.title.clone(), None),
            labelled_field(theme, file, self.name.clone(), Some(".duckdb")),
            labelled_field(theme, description, self.description.clone(), None),
        ]
    }

    /// Lets typing begin with the title.
    pub(super) fn focus(&self, window: &mut Window, cx: &mut App) {
        self.title.update(cx, |input, cx| input.focus(window, cx));
    }
}

/// Setting the text moves the cursor, so it stays alone while it is the same.
fn show_text(field: &Entity<TextInputView>, text: &str, cx: &mut App) {
    field.update(cx, |input, cx| {
        if input.text() != text {
            input.set_text(text, cx);
        }
    });
}

fn label_field(
    view: &WeakEntity<ManageDatabasesView>,
    [placeholder, label]: [&'static str; 2],
    value: Label,
    cx: &mut Context<TextInputView>,
) -> TextInputView {
    let edited = view.clone();
    let submitted = view.clone();
    TextInputView::new(cx, placeholder, label, false)
        .on_change(move |text, cx| {
            drop(edited.update(cx, |view, cx| view.edit_label(value, text, cx)));
        })
        .on_submit(move |_, window, cx| {
            drop(submitted.update(cx, |view, cx| {
                view.end_rename(ManageDatabasesEvent::ConfirmRename, window, cx);
            }));
        })
}

impl ManageDatabasesView {
    fn edit_label(&mut self, value: Label, text: String, cx: &mut Context<Self>) {
        let question = self
            .state
            .as_ref()
            .and_then(|state| state.catalog.rename_question());
        if let Some(mut labels) = question.map(|question| question.labels.clone()) {
            *value(&mut labels) = text;
            self.emit(ManageDatabasesEvent::RenameEdited(labels), cx);
        }
    }

    /// The form goes away, so the list gets the keyboard back.
    fn end_rename(
        &mut self,
        event: ManageDatabasesEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_list(window, cx);
        self.emit(event, cx);
    }

    pub(super) fn render_rename_form(
        &self,
        language: Language,
        state: &ManageDatabasesState,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<gpui::Div>> {
        let question = state.rename_question()?;
        let theme = Theme::current(cx);
        let heading = tr_args!(
            language,
            "manage.rename.heading",
            "name" => state.title_of(&question.from)
        );
        Some(
            div()
                .id("manage-rename-form")
                .debug_selector(|| "manage-rename-form".to_owned())
                .role(Role::Group)
                .aria_label(heading.clone())
                .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                    if event.keystroke.key == "escape" {
                        cx.stop_propagation();
                        view.end_rename(ManageDatabasesEvent::CancelRename, window, cx);
                    }
                }))
                .flex()
                .flex_col()
                .gap(px(theme.spacing.sm))
                .w_full()
                .min_w_0()
                .p(px(theme.spacing.sm))
                .rounded(px(theme.radius.xs))
                .border_1()
                .border_color(theme.palette.accent)
                .bg(theme.palette.panel)
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.text)
                .child(heading)
                .children(self.rename.rows(language, theme))
                .children(
                    state
                        .rename_problem()
                        .map(|error| rename_problem(language, theme, error)),
                )
                .child(rename_actions(language, cx)),
        )
    }
}

fn labelled_field(
    theme: Theme,
    label: &'static str,
    input: Entity<TextInputView>,
    suffix: Option<&'static str>,
) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(theme.spacing.xs))
        .child(
            div()
                .flex_none()
                .w(px(LABEL_WIDTH))
                .text_color(theme.palette.muted_text)
                .child(label),
        )
        .child(div().flex_1().min_w_0().child(input))
        .children(suffix)
}

/// Wide enough for "Beschreibung", so that the fields start below each other.
const LABEL_WIDTH: f32 = 96.0;

fn rename_actions(language: Language, cx: &mut Context<ManageDatabasesView>) -> gpui::Div {
    let action = |id: &'static str, label, kind, event: ManageDatabasesEvent| {
        Button::new(id, label, kind)
            .on_click(cx.listener(move |view, _: &ClickEvent, window, cx| {
                view.end_rename(event.clone(), window, cx);
            }))
            .render(cx)
    };
    let save = action(
        "manage-rename-save",
        tr!(language, "manage.rename.save"),
        ButtonKind::Primary,
        ManageDatabasesEvent::ConfirmRename,
    );
    let cancel = action(
        "manage-rename-cancel",
        tr!(language, "manage.cancel"),
        ButtonKind::Secondary,
        ManageDatabasesEvent::CancelRename,
    );
    div().flex().gap(px(6.0)).child(save).child(cancel)
}

fn rename_problem(
    language: Language,
    theme: Theme,
    error: &ManageDatabasesError,
) -> Stateful<gpui::Div> {
    let problem = super::translate_errors::error_problem(language, error);
    div()
        .id("manage-rename-problem")
        .debug_selector(|| "manage-rename-problem".to_owned())
        .role(Role::Alert)
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.danger)
        .child(problem.message)
        .child(problem.action)
}
