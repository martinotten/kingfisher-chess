//! Root layout, page states and notices of the puzzle solving view.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    App, Context, Div, IntoElement, Pixels, Role, Stateful, WeakEntity, Window, canvas, div,
    prelude::*, px,
};

use super::{SolvePuzzlesEvent, SolvePuzzlesView};
use crate::apply_theme::{Button, ButtonKind, EmptyState, Theme};
use crate::translate_text::{Language, tr};
use kingfisher_app::solve_puzzles::{PuzzleSnapshot, PuzzleTabPhase};

const STACK_BREAKPOINT: f32 = 900.0;
const SIDE_PANEL_WIDTH: f32 = 420.0;
/// Room below the board for the result, the solution and the main buttons.
const STACKED_PANEL_HEIGHT: f32 = 220.0;

impl SolvePuzzlesView {
    pub(super) fn render_body(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let Some(snapshot) = self.snapshot.clone() else {
            return div()
                .id("solve-puzzles-missing")
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    EmptyState::new(
                        "solve-missing-state",
                        tr!(language, "solve.missing.title"),
                        tr!(language, "solve.missing.description"),
                    )
                    .render(cx),
                );
        };
        let notices = self.render_notices(&snapshot, language, cx);
        let content = match snapshot.phase {
            PuzzleTabPhase::NoDatabase => self.render_no_database(language, cx),
            PuzzleTabPhase::Opening => self.render_working(
                tr!(language, "solve.opening.title"),
                tr!(language, "solve.opening.description"),
                cx,
            ),
            PuzzleTabPhase::Deleting => self.render_working(
                tr!(language, "solve.deleting.title"),
                tr!(language, "solve.deleting.description"),
                cx,
            ),
            PuzzleTabPhase::Solving | PuzzleTabPhase::Ended(_) => {
                self.render_workspace(&snapshot, cx)
            }
        };
        div()
            .id("solve-puzzles-body")
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .gap(px(theme.spacing.sm))
            .p(px(theme.spacing.sm))
            .child(notices)
            .child(div().flex_1().min_h_0().min_w_0().w_full().child(content))
    }

    fn render_no_database(&self, language: Language, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let import = Button::new(
            "solve-import",
            tr!(language, "solve.no_database.import"),
            ButtonKind::Primary,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.emit_event(SolvePuzzlesEvent::ImportList, cx);
        }))
        .render(cx);
        let open = Button::new(
            "solve-open-database",
            tr!(language, "solve.no_database.open"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.emit_event(SolvePuzzlesEvent::ChooseDatabase, cx);
        }))
        .render(cx);
        div()
            .id("solve-no-database")
            .debug_selector(|| "solve-no-database".to_owned())
            .role(Role::Group)
            .aria_label(tr!(language, "solve.no_database.title"))
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(
                EmptyState::new(
                    "solve-no-database-state",
                    tr!(language, "solve.no_database.title"),
                    tr!(language, "solve.no_database.description"),
                )
                .action(
                    div()
                        .id("solve-no-database-actions")
                        .flex()
                        .items_center()
                        .gap(px(theme.spacing.sm))
                        .child(import)
                        .child(open),
                )
                .render(cx),
            )
    }

    fn render_working(
        &self,
        title: &'static str,
        description: &'static str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        div()
            .id("solve-working")
            .debug_selector(|| "solve-working".to_owned())
            .role(Role::Group)
            .aria_label(title)
            .flex()
            .items_center()
            .justify_center()
            .size_full()
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(EmptyState::new("solve-working-state", title, description).render(cx))
    }

    fn render_workspace(
        &mut self,
        snapshot: &PuzzleSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let size = self.own_size();
        let stacked = is_stacked(size, &theme);
        let board_side = board_side_for(size, stacked, &theme);
        self.sync_board_side(board_side, cx);
        let board_area = if matches!(snapshot.phase, PuzzleTabPhase::Ended(_)) {
            self.render_exhausted(snapshot, cx)
        } else {
            self.render_board_area(snapshot, cx)
        };
        let side_panel = self.render_side_panel(snapshot, cx);
        let content = if stacked {
            self.stacked_layout(board_area, side_panel, cx)
        } else {
            self.wide_layout(board_area, side_panel, cx)
        };
        div()
            .id("solve-workspace")
            .relative()
            .size_full()
            .min_w_0()
            .child(content)
    }

    fn stacked_layout(
        &self,
        board_area: Stateful<Div>,
        side_panel: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        div()
            .id("solve-layout")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .size_full()
            .min_w_0()
            .child(div().flex_none().w_full().child(board_area))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .min_w_0()
                    .child(side_panel),
            )
    }

    fn wide_layout(
        &self,
        board_area: Stateful<Div>,
        side_panel: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        div()
            .id("solve-layout")
            .flex()
            .gap(px(theme.spacing.md))
            .size_full()
            .min_w_0()
            .child(div().flex_1().min_w_0().min_h_0().child(board_area))
            .child(
                div()
                    .w(px(SIDE_PANEL_WIDTH))
                    .flex_none()
                    .min_w_0()
                    .min_h_0()
                    .child(side_panel),
            )
    }

    fn own_size(&self) -> (f32, f32) {
        let bounds = *self.bounds.borrow();
        bounds.map_or((900.0, 600.0), |bounds| {
            (f32::from(bounds.size.width), f32::from(bounds.size.height))
        })
    }

    pub(super) fn render_bounds_probe(
        &self,
        weak: WeakEntity<SolvePuzzlesView>,
    ) -> impl IntoElement {
        let slot = Rc::clone(&self.bounds);
        canvas(
            move |bounds, window, cx| {
                if update_bounds(&slot, bounds) {
                    schedule_bounds_refresh(weak, window, cx);
                }
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
        .size_full()
    }
}

/// A narrow window shows the panel where the board stays larger.
fn is_stacked(size: (f32, f32), theme: &Theme) -> bool {
    size.0 < STACK_BREAKPOINT
        && board_side_for(size, true, theme) >= board_side_for(size, false, theme)
}

/// Largest board that fits beside or above the side panel.
fn board_side_for((width, height): (f32, f32), stacked: bool, theme: &Theme) -> f32 {
    let outer_width = theme.spacing.sm * 4.0;
    let outer_height = theme.spacing.sm * 5.0;
    let (by_width, by_height) = if stacked {
        (
            width - outer_width,
            height - outer_height - STACKED_PANEL_HEIGHT,
        )
    } else {
        (
            width - outer_width - SIDE_PANEL_WIDTH,
            height - outer_height,
        )
    };
    by_width.min(by_height).clamp(120.0, 680.0)
}

fn update_bounds(
    slot: &Rc<RefCell<Option<gpui::Bounds<Pixels>>>>,
    bounds: gpui::Bounds<Pixels>,
) -> bool {
    let mut guard = slot.borrow_mut();
    let current = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let previous = guard.map(|old| (f32::from(old.size.width), f32::from(old.size.height)));
    *guard = Some(bounds);
    previous != Some(current)
}

fn schedule_bounds_refresh(weak: WeakEntity<SolvePuzzlesView>, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |_window, cx| {
        drop(weak.update(cx, |view, cx| view.refresh_after_bounds(cx)));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_narrow_window_puts_the_panel_where_the_board_stays_larger() {
        let theme = Theme::default();
        assert!(!is_stacked((850.0, 500.0), &theme));
        assert!(is_stacked((850.0, 900.0), &theme));
        assert!(!is_stacked((900.0, 1400.0), &theme));
        // Both boards would have the smallest size.
        assert!(is_stacked((300.0, 200.0), &theme));
    }
}
