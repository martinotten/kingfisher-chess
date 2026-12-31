//! Closing and quitting play activities through the generic activity contract.

use gpui::Context;
use kingfisher_app::arrange_tabs::{TabContent, TabId};

use super::describe_activity::{Closing, ClosingQuestion};
use super::{ActivityClose, DialogState, Workspace};
use crate::save_game::running_game_spec;
use crate::translate_text::Language;

impl Workspace {
    pub(super) fn take_activity(&mut self, tab_id: TabId, cx: &mut Context<Self>) -> bool {
        let Some(activity) = self.activities.remove(&tab_id) else {
            return false;
        };
        let stopped = activity.close(cx);
        self.active.remember_closing(stopped);
        true
    }

    fn show_activity_question(
        &mut self,
        tab_id: TabId,
        question: ClosingQuestion,
        quit: bool,
        cx: &mut Context<Self>,
    ) {
        let language = Language::current(cx);
        let spec = match question {
            ClosingQuestion::RunningGame => running_game_spec(language),
        };
        self.decision_dialog
            .update(cx, |view, cx| view.show(spec, cx));
        self.dialogs.dialog = Some(DialogState::Activity(ActivityClose { tab_id, quit }));
        self.focus_active(cx);
        cx.notify();
    }

    pub(super) fn handle_activity_choice(
        &mut self,
        close: ActivityClose,
        choice: &str,
        cx: &mut Context<Self>,
    ) {
        self.hide_decision_dialog(cx);
        if choice != "end_game" {
            self.focus_active(cx);
            cx.notify();
            return;
        }
        let closing = self
            .activities
            .get_mut(&close.tab_id)
            .map_or(Closing::Ready, |activity| activity.end_closing(cx));
        self.process_activity_closing(close.tab_id, closing, close.quit, cx);
        cx.notify();
    }

    fn process_activity_closing(
        &mut self,
        tab_id: TabId,
        closing: Closing,
        quit: bool,
        cx: &mut Context<Self>,
    ) {
        match closing {
            Closing::Ask(question) => self.show_activity_question(tab_id, question, quit, cx),
            Closing::Ready => {
                self.take_activity(tab_id, cx);
                drop(self.tabs.close_discard(tab_id));
                self.saving.clear_tab(tab_id);
                if quit {
                    self.finish_activity_quit(cx);
                } else {
                    self.after_tab_closed(tab_id, cx);
                }
            }
            Closing::HandOver(game) => {
                self.take_activity(tab_id, cx);
                drop(self.tabs.replace_content(tab_id, TabContent::game(game)));
                self.sync_tabs(cx);
                self.schedule_session(cx);
                if quit {
                    self.finish_activity_quit(cx);
                } else {
                    self.refresh_active_view(cx);
                    self.request_close_tab_again(tab_id, cx);
                }
            }
        }
    }

    fn finish_activity_quit(&mut self, cx: &mut Context<Self>) {
        self.sync_tabs(cx);
        self.schedule_session(cx);
        self.refresh_active_view(cx);
        let _ = self.try_quit(cx);
    }

    pub(super) fn resolve_activity_tab_close(
        &mut self,
        tab_id: TabId,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.activities.contains_key(&tab_id)
            && !matches!(
                self.tabs.tab(tab_id).map(|tab| tab.content()),
                Some(TabContent::Activity(_))
            )
        {
            return false;
        }
        let closing = self
            .activities
            .get_mut(&tab_id)
            .map_or(Closing::Ready, |activity| activity.closing(cx));
        self.process_activity_closing(tab_id, closing, false, cx);
        true
    }

    pub(super) fn resolve_activities_before_quit(&mut self, cx: &mut Context<Self>) -> bool {
        loop {
            let Some(tab_id) = self
                .tabs
                .tabs()
                .iter()
                .find(|tab| matches!(tab.content(), TabContent::Activity(_)))
                .map(|tab| tab.id())
            else {
                return true;
            };
            let closing = self
                .activities
                .get_mut(&tab_id)
                .map_or(Closing::Ready, |activity| activity.closing(cx));
            match closing {
                Closing::Ask(question) => {
                    self.show_activity_question(tab_id, question, true, cx);
                    return false;
                }
                Closing::Ready => {
                    self.take_activity(tab_id, cx);
                    drop(self.tabs.close_discard(tab_id));
                    self.saving.clear_tab(tab_id);
                }
                Closing::HandOver(game) => {
                    self.take_activity(tab_id, cx);
                    drop(self.tabs.replace_content(tab_id, TabContent::game(game)));
                }
            }
        }
    }
}

impl Workspace {
    pub(super) fn finish_window_close(&mut self, cx: &mut Context<Self>) {
        self.stop_current_analysis();
        let ids: Vec<TabId> = self.activities.keys().copied().collect();
        for tab_id in ids {
            self.take_activity(tab_id, cx);
        }
        let Some(stopped) = self.active.take_closing() else {
            self.close_window_handle(cx);
            return;
        };
        let weak = cx.weak_entity();
        cx.spawn(async move |_, cx| {
            stopped.await;
            let _ = weak.update(cx, |workspace, cx| workspace.close_window_handle(cx));
        })
        .detach();
    }
}
