//! The move list panel with toolbar, virtualised rows and comment editor.

use gpui::{AnyView, App, Context, Div, Stateful, div, list, prelude::*, px};

use super::render_opening::render_opening;
use super::{CommandId, EditGameView, GamePanel};
use crate::apply_theme::{Button, ButtonKind, EmptyState, Theme, panel_header};
use crate::edit_game::EditGameEvent;
use crate::report_problem::{Notice, render_notice};
use crate::translate_text::{Language, shortcut_text, tr, tr_args};

const TOOLBAR: [CommandId; 5] = [
    CommandId::Undo,
    CommandId::Redo,
    CommandId::Flip,
    CommandId::Comment,
    CommandId::Delete,
];

impl EditGameView {
    pub(crate) fn render_notation_panel(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        match self.panel {
            GamePanel::Moves => {}
            GamePanel::Explorer => return self.render_side_view(&self.explorer_panel, cx),
            GamePanel::Report => return self.render_side_view(&self.report_panel, cx),
            GamePanel::Info => return self.render_info_panel(cx),
        }
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let header = self.render_notation_header(language, cx);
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
            .map(|area| {
                if self.moves_hidden {
                    area.child(self.render_hidden_moves(language, cx))
                } else {
                    area.child(list(self.list_state.clone(), rows).size_full())
                }
            });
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
            panel = panel.child(self.render_comment_editor(language, theme, cx));
        }
        panel
    }

    fn render_hidden_moves(&self, language: Language, cx: &mut Context<Self>) -> Stateful<Div> {
        let show = Button::new(
            "edit-show-moves",
            tr!(language, "edit.hidden_moves.show"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, window, cx| {
            view.execute_command(CommandId::ToggleMoves, window, cx);
        }))
        .render(cx);
        EmptyState::new(
            "edit-hidden-moves",
            tr!(language, "edit.hidden_moves.title"),
            tr!(language, "edit.hidden_moves.description"),
        )
        .action(show)
        .render(cx)
    }

    /// The frame of a side panel other than the move list.
    pub(super) fn side_panel(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let id = format!("edit-{}-panel", self.panel.slug());
        div()
            .id(id.clone())
            .debug_selector(move || id)
            // The keys of the game keep working beside the view.
            .track_focus(&self.list_focus)
            .tab_index(0)
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .overflow_hidden()
            .children(self.render_edit_error(cx))
    }

    /// A panel filled by a view of another flow.
    fn render_side_view(&self, view: &Option<AnyView>, cx: &mut Context<Self>) -> Stateful<Div> {
        self.side_panel(cx).children(view.clone())
    }

    /// A button that hands the shown position to the window.
    fn position_button(
        (id, label): (&'static str, &'static str),
        event: EditGameEvent,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        Button::new(id, label, ButtonKind::Quiet)
            .on_click(cx.listener(move |view, _, _, cx| view.emit_event(event.clone(), cx)))
            .render(cx)
    }

    fn render_notation_toolbar(&self, language: Language, cx: &mut Context<Self>) -> Div {
        let theme = Theme::current(cx);
        let mut toolbar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.xs));
        for id in TOOLBAR {
            let entry = self.command_entry(id, language, cx);
            let slug = super::build_commands::command_slug(id);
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
        toolbar
            .child(Self::position_button(
                (
                    "action-play-from-here",
                    tr!(language, "toolbar.play_from_here"),
                ),
                EditGameEvent::PlayFromHere,
                cx,
            ))
            .child(Self::position_button(
                (
                    "action-set-up-position",
                    tr!(language, "toolbar.set_up_position"),
                ),
                EditGameEvent::SetUpPosition,
                cx,
            ))
    }

    fn render_notation_header(&self, language: Language, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let title = tr!(language, "edit.notation.header");
        let toolbar = self.render_notation_toolbar(language, cx);
        div()
            .id("edit-notation-head")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(panel_header(cx, "edit-notation-title", title))
            .child(render_opening(
                theme,
                self.snapshot.as_ref().and_then(|snapshot| snapshot.opening),
                self.opening_hovered,
                cx,
            ))
            .child(toolbar)
    }

    fn render_edit_error(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let error = self.edit_error.as_ref()?;
        let problem = super::translate_errors::edit_error_problem(Language::current(cx), error);
        Some(render_notice(
            cx,
            Notice {
                id: "edit-error",
                dismiss_id: "edit-error-dismiss",
                problem: &problem,
            },
            cx.listener(|view, _, _, cx| {
                view.edit_error = None;
                cx.notify();
            }),
        ))
    }

    fn render_comment_editor(&self, language: Language, theme: Theme, cx: &App) -> Stateful<Div> {
        let Some(edit) = self.comment.as_ref() else {
            return div().id("edit-comment-editor-missing");
        };
        let label = tr!(language, "edit.comment.label");
        let save = shortcut_text(language, cx.platform_info().is_mac(), "Enter");
        let hint = tr_args!(language, "edit.comment.hint", "shortcut" => save);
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
                    .id("edit-comment-hint")
                    .role(gpui::Role::Status)
                    .aria_label(hint.clone())
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(hint),
            )
    }
}
