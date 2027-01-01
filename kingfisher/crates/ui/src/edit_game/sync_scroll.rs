//! Keeps the virtualised move list anchored while rows are edited.

use gpui::{App, Context, ListOffset, Pixels, px};
use kingfisher_domain::game_tree::NodeId;

use super::build_notation_rows::{NotationRow, build_row_index, build_rows};
use super::render_notation_row::ROW_HEIGHT;
use super::{EditGameView, PendingScroll};
use crate::apply_theme::Theme;
use crate::navigate_rows::reveal_row;

impl EditGameView {
    pub(super) fn rebuild_rows(&mut self, keep: Option<Pixels>, cx: &App) -> bool {
        let Some(snapshot) = self.snapshot.as_ref() else {
            self.rows.clear();
            self.row_index.clear();
            self.rows_version = None;
            return false;
        };
        let initial = self.rows_version.is_none();
        let items = snapshot.notation.clone();
        let rows = build_rows(&items, &self.collapsed);
        let index = build_row_index(&rows);
        let revision = snapshot.revision.get();
        if initial {
            let len = rows.len();
            self.rows = rows;
            self.row_index = index;
            self.rows_version = Some((revision, self.collapsed_version));
            self.list_state
                .reset_with_uniform_height(len, px(Theme::current(cx).grow(ROW_HEIGHT)));
            return false;
        }
        let changed = self.splice_changed_rows(&rows);
        self.rows = rows;
        self.row_index = index;
        self.rows_version = Some((revision, self.collapsed_version));
        if changed {
            match keep {
                Some(offset) => self.keep_selected_offset(offset),
                None => self.scroll_fix.set(PendingScroll::Reveal),
            }
        }
        changed
    }

    pub(super) fn splice_changed_rows(&self, next: &[NotationRow]) -> bool {
        let old = &self.rows;
        let prefix = old
            .iter()
            .zip(next)
            .take_while(|(old, new)| old.eq(new))
            .count();
        let suffix = old
            .iter()
            .skip(prefix)
            .rev()
            .zip(next.iter().skip(prefix).rev())
            .take_while(|(old, new)| old.eq(new))
            .count();
        let old_end = old.len().saturating_sub(suffix);
        let new_end = next.len().saturating_sub(suffix);
        let new_count = new_end.saturating_sub(prefix);
        if old_end == prefix && new_count == 0 {
            return false;
        }
        self.list_state.splice(prefix..old_end, new_count);
        true
    }

    pub(super) fn keep_selected_offset(&mut self, offset: Pixels) {
        let Some(row) = self.selected_row() else {
            return;
        };
        let (Some(bounds), viewport) = (
            self.list_state.bounds_for_item(row),
            self.list_state.viewport_bounds(),
        ) else {
            self.scroll_fix.set(PendingScroll::Keep(offset));
            return;
        };
        let delta = bounds.top() - (viewport.top() + offset);
        if delta != px(0.0) {
            self.list_state.scroll_by(delta);
        }
    }

    pub(super) fn visible_selected_offset(&self, node: NodeId) -> Option<Pixels> {
        let row = self.row_index.get(&node).copied()?;
        let bounds = self.list_state.bounds_for_item(row)?;
        let viewport = self.list_state.viewport_bounds();
        (bounds.top() >= viewport.top() && bounds.bottom() <= viewport.bottom())
            .then(|| bounds.top() - viewport.top())
    }

    fn selected_row(&self) -> Option<usize> {
        let selected = self.snapshot.as_ref()?.selected;
        self.row_index.get(&selected).copied()
    }

    pub(super) fn selected_row_visible(&self, row: usize) -> bool {
        let Some(bounds) = self.list_state.bounds_for_item(row) else {
            return false;
        };
        let viewport = self.list_state.viewport_bounds();
        bounds.top() >= viewport.top() && bounds.bottom() <= viewport.bottom()
    }

    pub(crate) fn apply_pending_scroll(&mut self, pending: PendingScroll, cx: &mut Context<Self>) {
        match pending {
            PendingScroll::None => return,
            PendingScroll::Reveal => {
                self.scroll_selected_if_needed(cx);
            }
            PendingScroll::Keep(offset) => {
                self.keep_selected_offset(offset);
            }
        }
        cx.notify();
    }

    pub(super) fn scroll_selected_to_top(&self) {
        let selected = self.snapshot.as_ref().map(|item| item.selected);
        let Some(row) = selected.and_then(|node| self.row_index.get(&node).copied()) else {
            return;
        };
        self.list_state.scroll_to(ListOffset {
            item_ix: row,
            offset_in_item: px(0.0),
        });
    }

    pub(super) fn scroll_selected_if_needed(&mut self, cx: &App) {
        let Some(row) = self.selected_row() else {
            return;
        };
        if !self.selected_row_visible(row) {
            reveal_row(
                &self.list_state,
                row,
                px(Theme::current(cx).grow(ROW_HEIGHT)),
            );
        }
    }
}
