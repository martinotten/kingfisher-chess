use gpui::{ClickEvent, Context, Role, Stateful, div, prelude::*, px};
use kingfisher_app::browse_databases::ManageDatabasesState;

use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::translate_text::{Language, tr, tr_args};

use super::format_database_labels::field_wrapper;
use super::{ManageDatabasesEvent, ManageDatabasesView};

impl ManageDatabasesView {
    pub(super) fn render_create_form(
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
                        .debug_selector(|| "manage-create-result".to_owned())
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
}
