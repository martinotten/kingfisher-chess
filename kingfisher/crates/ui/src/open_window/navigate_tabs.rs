//! Reordering, naming, copying, reopening and cycling tabs.

use gpui::{AppContext as _, Context, Entity};
use kingfisher_app::arrange_tabs::TabId;

use super::show_overlay::Overlay;
use super::start_workspace::defer_update;
use super::{PendingClose, Workspace};
use crate::arrange_tabs::{RenameEvent, RenameTabView, title_label};
use crate::translate_text::Language;

/// The open dialog and the tab it names.
pub(super) struct RenameState {
    tab_id: TabId,
    pub(super) view: Entity<RenameTabView>,
}

impl Workspace {
    pub(super) fn reorder_tab(&mut self, id: TabId, to: usize, cx: &mut Context<Self>) {
        if self.tabs.reorder(id, to).is_ok() {
            self.sync_tabs(cx);
            self.schedule_session(cx);
            cx.notify();
        }
    }

    pub(super) fn ask_for_tab_name(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.tab(tab_id) else {
            return;
        };
        let title = title_label(Language::current(cx), &tab.title());
        let weak = cx.weak_entity();
        let handler = move |event, cx: &mut gpui::App| {
            defer_update(cx, weak.clone(), move |workspace, cx| {
                workspace.on_rename_event(event, cx);
            });
        };
        let view = cx.new(|cx| RenameTabView::new(&title, handler, cx));
        self.show_overlay(Overlay::Rename(RenameState { tab_id, view }), cx);
    }

    fn on_rename_event(&mut self, event: RenameEvent, cx: &mut Context<Self>) {
        let Some(Overlay::Rename(state)) = self.close_overlay(cx) else {
            return;
        };
        let RenameEvent::Rename(name) = event else {
            return;
        };
        let Some(tab) = self.tabs.tab(state.tab_id) else {
            return;
        };
        // The offered title is no name of its own when it stays as it was.
        let kept =
            tab.name().is_none() && title_label(Language::current(cx), &tab.title()) == name.trim();
        if !kept && self.tabs.rename(state.tab_id, &name) {
            self.sync_tabs(cx);
            self.schedule_session(cx);
        }
    }

    pub(super) fn rename_active_tab(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.tabs.active() {
            self.ask_for_tab_name(id, cx);
        }
    }

    pub(super) fn duplicate_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.run_route(cx, |ws, cx| {
            if ws.tabs.duplicate(id).is_some() {
                ws.reveal_active_tab(cx);
            }
        });
    }

    /// Closes the tabs one after the other, asking for each unsaved game.
    pub(super) fn close_other_tabs(&mut self, keep: TabId, cx: &mut Context<Self>) {
        let others = self.tabs.tabs().iter().map(|tab| tab.id());
        for id in others.filter(|id| *id != keep) {
            self.dialogs.push_pending_close(PendingClose::Tab(id));
        }
        self.activate_tab(keep, cx);
        self.drain_pending_closes(cx);
    }

    pub(super) fn reopen_closed_tab(&mut self, cx: &mut Context<Self>) {
        self.run_route(cx, |ws, cx| {
            if ws.tabs.reopen_closed().is_some() {
                ws.sync_tabs(cx);
                ws.refresh_active_view(cx);
                ws.schedule_session(cx);
                ws.focus_active(cx);
            }
        });
    }

    pub(super) fn close_active_tab(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.tabs.active() {
            self.request_close_tab(id, Some(id), cx);
        }
    }

    pub(super) fn nudge_active_tab(&mut self, offset: isize, cx: &mut Context<Self>) {
        let Some(id) = self.tabs.active() else {
            return;
        };
        let current = self
            .tabs
            .tabs()
            .iter()
            .position(|tab| tab.id() == id)
            .unwrap_or(0);
        let count = self.tabs.tabs().len();
        let target =
            (current as isize + offset).clamp(0, count.saturating_sub(1) as isize) as usize;
        self.reorder_tab(id, target, cx);
    }

    pub(super) fn next_tab(&mut self, cx: &mut Context<Self>) {
        self.run_route(cx, |ws, cx| {
            if ws.tabs.next_tab().is_some() {
                ws.reveal_active_tab(cx);
            }
        });
    }

    pub(super) fn previous_tab(&mut self, cx: &mut Context<Self>) {
        self.run_route(cx, |ws, cx| {
            if ws.tabs.previous_tab().is_some() {
                ws.reveal_active_tab(cx);
            }
        });
    }

    pub(super) fn activate_position(&mut self, position: usize, cx: &mut Context<Self>) {
        if let Some(id) = self.tabs.tabs().get(position).map(|tab| tab.id()) {
            self.activate_tab(id, cx);
        }
    }

    pub(super) fn activate_digit(&mut self, digit: usize, cx: &mut Context<Self>) {
        let count = self.tabs.len();
        if count == 0 {
            return;
        }
        let position = if digit == 9 {
            count - 1
        } else {
            digit.saturating_sub(1).min(count - 1)
        };
        self.activate_position(position, cx);
    }
}
