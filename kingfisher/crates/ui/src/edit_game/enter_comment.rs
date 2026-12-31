//! Editing the comment of the selected move through the text input view.

use gpui::{AppContext as _, Context, Focusable, Window};
use kingfisher_domain::edit_tree::Edit;
use kingfisher_domain::read_comment::comment_text;

use super::{CommentEdit, EditGameView, PendingScroll};
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

impl EditGameView {
    pub(super) fn start_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return;
        };
        let node = snapshot.selected;
        let Some(selected) = snapshot.tree.node(node) else {
            return;
        };
        if selected.parent().is_none() {
            return;
        }
        let existing = selected
            .comments()
            .iter()
            .map(|text| comment_text(text))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        let language = Language::current(cx);
        let placeholder = tr!(language, "edit.comment.placeholder");
        let label = tr!(language, "edit.comment.label");
        let input = cx.new(|cx| TextInputView::new(cx, placeholder, label, true));
        input.update(cx, |input, cx| input.set_text(&existing, cx));
        let initial = input.read(cx).text();
        let handle = input.read(cx).focus_handle(cx);
        let blur = cx.on_blur(&handle, window, |view, _window, cx| {
            view.finish_comment(cx);
        });
        self.show_panel(super::GamePanel::Moves, cx);
        self.context_menu = None;
        self.comment = Some(CommentEdit {
            node,
            input: input.clone(),
            initial,
            _blur: Some(blur),
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        self.scroll_fix.set(PendingScroll::Reveal);
        cx.notify();
    }

    pub(super) fn cancel_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.comment.take().is_none() {
            return;
        }
        window.focus(&self.list_focus, cx);
        cx.notify();
    }

    /// Takes the changed comment text of the open editor, closing the editor without applying it.
    pub fn take_pending_comment(
        &mut self,
        cx: &mut Context<Self>,
    ) -> Option<(kingfisher_domain::game_tree::NodeId, String)> {
        let edit = self.comment.take()?;
        let text = edit.input.read(cx).text();
        cx.notify();
        (text != edit.initial).then_some((edit.node, text))
    }

    /// Applies pending comment text to the node it belongs to without needing focus.
    pub fn finish_comment(&mut self, cx: &mut Context<Self>) {
        if let Some((node, text)) = self.take_pending_comment(cx) {
            self.update_result(cx, |game| {
                game.apply(Edit::SetComment {
                    node,
                    text: text.clone(),
                })
                .map(|_| ())
            });
        }
    }

    pub(super) fn apply_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self
            .comment
            .as_ref()
            .is_some_and(|edit| edit.input.read(cx).focus_handle(cx).is_focused(window));
        self.finish_comment(cx);
        if focused {
            window.focus(&self.list_focus, cx);
        }
    }
}
