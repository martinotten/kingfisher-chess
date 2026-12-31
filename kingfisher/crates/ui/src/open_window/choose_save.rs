//! Save decision dialogs and the choices that resolve them.

use gpui::Context;
use kingfisher_app::save_game::ExistingTarget;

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
        match choice {
            "cancel" => self.abort_continuation(continuation, cx),
            "overwrite" => self.submit_request_save(
                SaveTask {
                    tab_id,
                    request: request.overwrite_changed(),
                    continuation,
                },
                cx,
            ),
            "convert_utf8" => self.submit_request_save(
                SaveTask {
                    tab_id,
                    request: request.convert_to_utf8(),
                    continuation,
                },
                cx,
            ),
            "replace" => self.submit_request_save(
                SaveTask {
                    tab_id,
                    request: request.with_existing(ExistingTarget::Replace),
                    continuation,
                },
                cx,
            ),
            "save_as" => self.begin_save(
                SaveStart {
                    tab_id,
                    force_save_as: true,
                    continuation,
                },
                cx,
            ),
            "reload" => self.reload_from_disk(tab_id, continuation, cx),
            _ => self.abort_continuation(continuation, cx),
        }
        self.focus_active(cx);
    }
}
