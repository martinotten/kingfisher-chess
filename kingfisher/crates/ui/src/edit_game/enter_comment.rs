//! Editing the comment of the selected move through the text input view.

use gpui::{AppContext as _, Context, Focusable, Window};
use kingfisher_domain::edit_tree::Edit;
use kingfisher_domain::read_comment::comment_text;

use super::{CommentEdit, EditGameView};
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
        self.context_menu = None;
        self.comment_blur_pending = false;
        self.comment = Some(CommentEdit {
            node,
            input: input.clone(),
            initial: existing,
        });
        input.update(cx, |input, cx| input.focus(window, cx));
        cx.notify();
    }

    pub(super) fn cancel_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.comment.take().is_none() {
            return;
        }
        window.focus(&self.list_focus, cx);
        cx.notify();
    }

    pub(super) fn note_comment_blur(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.comment.as_ref() else {
            self.comment_blur_pending = false;
            return;
        };
        if self.comment_blur_pending || edit.input.read(cx).focus_handle(cx).is_focused(window) {
            return;
        }
        self.comment_blur_pending = true;
        let weak = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            finish_blur(&weak, window, cx);
        });
    }

    pub(super) fn apply_comment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.comment_blur_pending = false;
        let focused = self
            .comment
            .as_ref()
            .is_some_and(|edit| edit.input.read(cx).focus_handle(cx).is_focused(window));
        let Some(edit) = self.comment.take() else {
            return;
        };
        let text = edit.input.read(cx).text();
        if text == edit.initial {
            if focused {
                window.focus(&self.list_focus, cx);
            }
            cx.notify();
            return;
        }
        let node = edit.node;
        self.update_game(cx, |game| {
            drop(game.apply(Edit::SetComment {
                node,
                text: text.clone(),
            }));
        });
        if focused {
            window.focus(&self.list_focus, cx);
        }
    }
}

fn finish_blur(weak: &gpui::WeakEntity<EditGameView>, window: &mut Window, cx: &mut gpui::App) {
    let Some(entity) = weak.upgrade() else {
        return;
    };
    entity.update(cx, |view, cx| {
        view.comment_blur_pending = false;
        view.apply_comment(window, cx);
    });
}
