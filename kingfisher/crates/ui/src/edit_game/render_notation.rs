//! The move list panel with toolbar, virtualised rows and comment editor.

use gpui::{Context, Div, Stateful, div, list, prelude::*, px};

use super::{CommandId, EditGameView, GameSnapshot};
use crate::apply_theme::{Button, ButtonKind, Theme, panel_header};
use crate::translate_text::{Language, tr};

const TOOLBAR: [CommandId; 5] = [
    CommandId::Undo,
    CommandId::Redo,
    CommandId::Flip,
    CommandId::Comment,
    CommandId::Delete,
];

fn toolbar_slug(id: CommandId) -> &'static str {
    match id {
        CommandId::Undo => "undo",
        CommandId::Redo => "redo",
        CommandId::Flip => "flip",
        CommandId::Comment => "comment",
        CommandId::Delete => "delete",
        _ => "other",
    }
}

impl EditGameView {
    pub(crate) fn render_notation_panel(
        &self,
        snapshot: &GameSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let header = self.render_notation_header(snapshot, language, cx);
        let rows = cx.processor(|view, index: usize, _, cx| view.render_notation_item(index, cx));
        let list = div()
            .id("edit-notation-list-box")
            .debug_selector(|| "edit-notation-list-box".to_owned())
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .child(list(self.list_state.clone(), rows).size_full());
        let mut panel = div()
            .id("edit-notation-panel")
            .debug_selector(|| "edit-notation-panel".to_owned())
            .track_focus(&self.list_focus)
            .tab_index(0)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap(px(theme.spacing.sm))
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .p(px(theme.spacing.sm))
            .child(header)
            .children(self.render_edit_error(cx))
            .child(list);
        if self.comment.is_some() {
            panel = panel.child(self.render_comment_editor(language, theme));
        }
        panel
    }

    fn render_notation_header(
        &self,
        snapshot: &GameSnapshot,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let title = if snapshot.saved_revision == Some(snapshot.revision) {
            tr!(language, "edit.notation.header")
        } else {
            tr!(language, "edit.notation.header.unsaved")
        };
        let mut toolbar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.xs));
        for id in TOOLBAR {
            let entry = self.command_entry(id, language);
            let slug = toolbar_slug(id);
            let button = Button::new(
                format!("edit-toolbar-{slug}"),
                entry.name,
                ButtonKind::Quiet,
            )
            .disabled(!entry.enabled)
            .on_click(cx.listener(move |view, _, window, cx| {
                view.execute_command(id, window, cx);
            }))
            .render(cx);
            toolbar = toolbar.child(button);
        }
        div()
            .id("edit-notation-head")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(panel_header(cx, "edit-notation-title", title))
            .child(toolbar)
    }

    fn render_edit_error(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let error = self.edit_error.as_ref()?;
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let problem = super::resolve_error::edit_error_problem(language, error);
        let aria = crate::translate_text::tr_args!(
            language,
            "edit.error.aria",
            "message" => problem.message,
            "action" => problem.action
        );
        let dismiss = Button::new(
            "edit-error-dismiss",
            tr!(language, "common.dismiss"),
            ButtonKind::Quiet,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.edit_error = None;
            cx.notify();
        }))
        .render(cx);
        Some(
            div()
                .id("edit-error")
                .debug_selector(|| "edit-error".to_owned())
                .role(gpui::Role::Alert)
                .aria_label(aria)
                .flex()
                .items_start()
                .justify_between()
                .gap(px(theme.spacing.sm))
                .p(px(theme.spacing.sm))
                .rounded(px(theme.radius.sm))
                .border_1()
                .border_color(theme.palette.danger)
                .bg(theme.palette.danger_surface)
                .child(edit_error_body(&problem, theme))
                .child(dismiss),
        )
    }

    fn render_comment_editor(&self, language: Language, theme: Theme) -> Stateful<Div> {
        let Some(edit) = self.comment.as_ref() else {
            return div().id("edit-comment-editor-missing");
        };
        let label = tr!(language, "edit.comment.label");
        let hint = tr!(language, "edit.comment.hint");
        div()
            .id("edit-comment-editor")
            .debug_selector(|| "edit-comment-editor".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .pt(px(theme.spacing.xs))
            .border_t_1()
            .border_color(theme.palette.border)
            .child(
                div()
                    .id("edit-comment-label")
                    .role(gpui::Role::Heading)
                    .aria_level(3)
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.text)
                    .child(label),
            )
            .child(edit.input.clone())
            .child(
                div()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(hint),
            )
    }
}

fn edit_error_body(problem: &super::resolve_error::EditProblem, theme: Theme) -> gpui::Div {
    gpui::div()
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .min_w_0()
        .child(
            gpui::div()
                .text_size(px(theme.text.sm))
                .text_color(theme.palette.danger)
                .child(problem.message),
        )
        .child(
            gpui::div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.text)
                .child(problem.action),
        )
}
