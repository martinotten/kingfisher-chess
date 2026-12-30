//! Reordering, reopening and cycling tabs.

use gpui::Context;
use kingfisher_app::arrange_tabs::TabId;

use super::Workspace;

impl Workspace {
    pub(super) fn reorder_tab(&mut self, id: TabId, to: usize, cx: &mut Context<Self>) {
        if self.tabs.reorder(id, to).is_ok() {
            self.sync_tabs(cx);
            self.schedule_session(cx);
            cx.notify();
        }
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
