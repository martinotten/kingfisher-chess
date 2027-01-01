//! Save decision dialogs and the choices that resolve them.

use gpui::Context;
use kingfisher_app::save_game::{ExistingTarget, SaveRequest};

use super::save_tab::SaveStart;
use super::{DialogState, SaveQuestion, SaveTask, Workspace};
use crate::save_game::save_error_spec;
use crate::translate_text::Language;

impl Workspace {
    /// Asks `question`, or keeps it until the open question is answered.
    pub(super) fn show_save_question(&mut self, question: SaveQuestion, cx: &mut Context<Self>) {
        if self.dialogs.dialog.is_some() {
            self.dialogs.wait_with(question);
            return;
        }
        let language = Language::current(cx);
        let spec = save_error_spec(language, &question.error);
        self.decision_dialog
            .update(cx, |view, cx| view.show(spec, cx));
        self.dialogs.dialog = Some(DialogState::Save(question));
        self.focus_active(cx);
        cx.notify();
    }

    /// Asks the next waiting question whose tab still has something to save.
    pub(super) fn ask_waiting_question(&mut self, cx: &mut Context<Self>) {
        while let Some(question) = self.dialogs.take_waiting() {
            let unsaved = self
                .tabs
                .tab(question.tab_id)
                .is_some_and(|tab| tab.content().is_unsaved());
            if unsaved {
                self.show_save_question(question, cx);
                return;
            }
        }
    }

    pub(super) fn handle_save_choice(
        &mut self,
        question: SaveQuestion,
        choice: &str,
        cx: &mut Context<Self>,
    ) {
        self.hide_decision_dialog(cx);
        let SaveQuestion {
            tab_id,
            request,
            continuation,
            ..
        } = question;
        let request = match choice {
            "overwrite" => request.overwrite_changed(),
            "convert_utf8" => request.convert_to_utf8(),
            "replace" => request.with_existing(ExistingTarget::Replace),
            "append" => {
                let path = request.path().to_path_buf();
                SaveRequest::append(path, request.pgn, request.revision)
            }
            other => {
                let start = SaveStart {
                    tab_id,
                    force_save_as: true,
                    continuation,
                };
                self.leave_save_question(start, other, cx);
                return;
            }
        };
        let task = SaveTask {
            tab_id,
            request,
            continuation,
        };
        self.submit_request_save(task, cx);
        self.focus_active(cx);
    }

    /// The choices that give up the save that was asked about; `start` is the
    /// save under another name.
    fn leave_save_question(&mut self, start: SaveStart, choice: &str, cx: &mut Context<Self>) {
        match choice {
            "save_as" => self.begin_save(start, cx),
            "reload" => self.reload_from_disk(start.tab_id, start.continuation, cx),
            _ => self.abort_continuation(start.continuation, cx),
        }
        self.focus_active(cx);
    }
}
