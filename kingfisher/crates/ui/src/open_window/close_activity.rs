//! Closing and quitting play activities through the generic activity contract.

use gpui::Context;
use kingfisher_app::arrange_tabs::{TabContent, TabId};

use super::describe_activity::{Closing, ClosingQuestion};
use super::{ActivityClose, DialogState, Workspace};
use crate::save_game::running_game_spec;
use crate::translate_text::Language;

#[derive(Clone, Copy)]
struct ActivityQuestion {
    tab_id: TabId,
    question: ClosingQuestion,
    quit: bool,
}

struct ActivityClosing {
    tab_id: TabId,
    closing: Closing,
    quit: bool,
}

impl Workspace {
    pub(super) fn take_activity(&mut self, tab_id: TabId, cx: &mut Context<Self>) -> bool {
        let Some(activity) = self.activities.remove(&tab_id) else {
            return false;
        };
        let stopped = activity.close(cx);
        self.active.remember_closing(stopped);
        true
    }

    /// Starts writing what activities still hold; `false` when nothing is left.
    pub(super) fn flush_activities(&mut self, cx: &mut Context<Self>) -> bool {
        let flushes: Vec<_> = self
            .activities
            .values_mut()
            .filter_map(|activity| activity.begin_flush(cx))
            .collect();
        if flushes.is_empty() {
            return false;
        }
        self.activity_flushing = true;
        cx.spawn(async move |weak, cx| {
            let results = futures_util::future::join_all(flushes).await;
            let failure = results.into_iter().find_map(Result::err);
            drop(weak.update(cx, |workspace, cx| {
                workspace.activity_flush_finished(failure, cx);
            }));
        })
        .detach();
        true
    }

    fn show_activity_question(&mut self, question: ActivityQuestion, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        let spec = match question.question {
            ClosingQuestion::RunningGame => running_game_spec(language),
        };
        self.decision_dialog
            .update(cx, |view, cx| view.show(spec, cx));
        self.dialogs.dialog = Some(DialogState::Activity(ActivityClose {
            tab_id: question.tab_id,
            quit: question.quit,
        }));
        self.focus_active(cx);
        cx.notify();
    }

    pub(super) fn handle_activity_choice(
        &mut self,
        close: &ActivityClose,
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
        self.process_activity_closing(
            ActivityClosing {
                tab_id: close.tab_id,
                closing,
                quit: close.quit,
            },
            cx,
        );
        cx.notify();
    }

    fn process_activity_closing(&mut self, closing: ActivityClosing, cx: &mut Context<Self>) {
        let ActivityClosing {
            tab_id,
            closing,
            quit,
        } = closing;
        match closing {
            Closing::Ask(question) => self.show_activity_question(
                ActivityQuestion {
                    tab_id,
                    question,
                    quit,
                },
                cx,
            ),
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
                drop(self.tabs.replace_content(tab_id, TabContent::game(*game)));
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
        self.process_activity_closing(
            ActivityClosing {
                tab_id,
                closing,
                quit: false,
            },
            cx,
        );
        true
    }

    fn next_quit_activity(&mut self, cx: &mut Context<Self>) -> Option<(TabId, Closing)> {
        let tab_ids: Vec<TabId> = self
            .tabs
            .tabs()
            .iter()
            .filter(|tab| matches!(tab.content(), TabContent::Activity(_)))
            .map(|tab| tab.id())
            .collect();
        for tab_id in tab_ids {
            let closing = self
                .activities
                .get_mut(&tab_id)
                .map_or(Closing::Ready, |activity| activity.closing(cx));
            if !matches!(closing, Closing::Ready) {
                return Some((tab_id, closing));
            }
        }
        None
    }

    pub(super) fn resolve_activities_before_quit(&mut self, cx: &mut Context<Self>) -> bool {
        loop {
            let Some((tab_id, closing)) = self.next_quit_activity(cx) else {
                return true;
            };
            match closing {
                Closing::Ask(question) => {
                    self.show_activity_question(
                        ActivityQuestion {
                            tab_id,
                            question,
                            quit: true,
                        },
                        cx,
                    );
                    return false;
                }
                Closing::HandOver(game) => {
                    self.take_activity(tab_id, cx);
                    drop(self.tabs.replace_content(tab_id, TabContent::game(*game)));
                }
                Closing::Ready => {}
            }
        }
    }
}

impl Workspace {
    pub(super) fn finish_window_close(&mut self, cx: &mut Context<Self>) {
        self.stop_current_analysis();
        self.end_reviews();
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
            weak.update(cx, |workspace, cx| workspace.close_window_handle(cx))
                .unwrap_or(());
        })
        .detach();
    }
}
