//! Root layout, bounds probe and board column of the game editor.

use gpui::{
    AnyView, Context, Div, IntoElement, Pixels, Role, Stateful, WeakEntity, Window, canvas, div,
    prelude::*, px,
};
use shakmaty::Color;

use super::{EditGameView, GameSnapshot, PendingScroll};
use crate::apply_theme::Theme;
use crate::draw_board::{BoardDisplay, Orientation as BoardOrientation};
use crate::translate_text::{Language, tr};
use kingfisher_app::edit_game::Orientation;

const STACK_BREAKPOINT: f32 = 840.0;
const PANEL_MIN_WIDTH: f32 = 320.0;
/// Room for a few moves above their buttons. In a lower window the column scrolls.
const MOVES_MIN_HEIGHT: f32 = 240.0;
/// Name, rating and captured pieces above and below the board.
pub(super) const PLAYER_ROW_HEIGHT: f32 = 36.0;

struct BoardLayout {
    width: f32,
    height: f32,
    stacked: bool,
    eval_space: f32,
}

struct ContentParts {
    board: Stateful<gpui::Div>,
    notation: Stateful<gpui::Div>,
    stacked: bool,
}

/// Below the board the panels need the width of the window, beside it its height. A
/// narrow window shows them where the board stays larger.
fn is_stacked(width: f32, height: f32, eval_space: f32, theme: &Theme) -> bool {
    let side = |stacked| {
        let layout = BoardLayout {
            width,
            height,
            stacked,
            eval_space,
        };
        board_side_for(&layout, theme)
    };
    width < STACK_BREAKPOINT && side(true) >= side(false)
}

fn board_side_for(layout: &BoardLayout, theme: &Theme) -> f32 {
    let outer = theme.spacing.lg * 2.0;
    if layout.stacked {
        let by_width = (layout.width - outer - layout.eval_space).max(200.0);
        let by_height = (layout.height * 0.45).max(200.0);
        by_width.min(by_height)
    } else {
        let by_width =
            (layout.width - PANEL_MIN_WIDTH - outer - theme.spacing.lg - layout.eval_space)
                .max(200.0);
        let overhead = outer + theme.grow(PLAYER_ROW_HEIGHT) * 2.0 + theme.spacing.xs * 2.0;
        let by_height = (layout.height - overhead).max(200.0);
        by_width.min(by_height)
    }
}

impl EditGameView {
    pub(crate) fn render_game(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        #[allow(
            clippy::disallowed_methods,
            reason = "the first frame has no bounds of its own yet"
        )]
        let viewport = window.viewport_size();
        let own = *self.bounds.borrow();
        let width = own.map_or(f32::from(viewport.width), |bounds| {
            f32::from(bounds.size.width)
        });
        let height = own.map_or(f32::from(viewport.height), |bounds| {
            f32::from(bounds.size.height)
        });
        self.follow_board_display(cx);
        self.sync_tag_fields(window, cx);
        let staged = self.stage_layout(width, height, cx);
        let Some(snapshot) = self.snapshot.clone() else {
            return div().id("edit-game-missing");
        };
        let parts = ContentParts {
            board: self.render_board_column(&snapshot, cx),
            notation: self.render_notation_panel(cx),
            stacked: staged.stacked,
        };
        let content = if parts.stacked {
            self.stacked_content(parts, cx)
        } else {
            self.wide_content(parts, cx)
        };
        div()
            .id("edit-game-view")
            .debug_selector(|| "edit-game-view".to_owned())
            .role(Role::Group)
            .aria_label(tr!(language, "edit.view.label"))
            .relative()
            .size_full()
            .bg(theme.palette.background)
            .capture_key_down(cx.listener(Self::on_key_capture))
            .child(self.bounds_probe(cx.weak_entity()))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .size_full()
                    .p(px(theme.spacing.lg))
                    .child(content),
            )
            .children(self.context_menu.as_ref().map(|menu| menu.view.clone()))
    }

    fn shown_eval_bar(&self) -> Option<&AnyView> {
        self.eval_bar.as_ref().filter(|_| self.evaluation_shown)
    }

    /// Shows or hides the evaluation when the setting changed.
    fn follow_board_display(&mut self, cx: &mut Context<Self>) {
        let shown = BoardDisplay::current(cx).evaluation;
        if self.evaluation_shown != shown {
            self.evaluation_shown = shown;
            self.sync_board(cx);
        }
    }

    fn stage_layout(&mut self, width: f32, height: f32, cx: &mut Context<Self>) -> BoardLayout {
        let theme = Theme::current(cx);
        let eval_space = if self.shown_eval_bar().is_some() {
            48.0
        } else {
            0.0
        };
        let stacked = is_stacked(width, height, eval_space, &theme);
        let layout = BoardLayout {
            width,
            height,
            stacked,
            eval_space,
        };
        let side = board_side_for(&layout, &theme);
        if (self.board_side - side).abs() > 0.5 {
            self.board_side = side;
            self.sync_board(cx);
        }
        layout
    }

    fn stacked_content(&self, parts: ContentParts, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let analysis = self.analysis_panel.clone();
        let panel = div()
            .flex()
            .flex_col()
            .flex_none()
            .w_full()
            .gap(px(theme.spacing.lg))
            .child(self.render_panel_tabs(cx))
            .child(
                div()
                    .h(px(theme.grow(320.0)))
                    .flex()
                    .flex_none()
                    .child(parts.notation),
            )
            .children(analysis);
        div()
            .id("edit-game-content")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .w_full()
            .gap(px(theme.spacing.lg))
            .overflow_y_scroll()
            .child(div().flex().justify_center().w_full().child(parts.board))
            .child(panel)
    }

    fn wide_content(&self, parts: ContentParts, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let analysis = self.analysis_panel.clone();
        let mut panel = div()
            .id("edit-game-side")
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(PANEL_MIN_WIDTH))
            .min_h_0()
            .h_full()
            .gap(px(theme.spacing.lg))
            .child(self.render_panel_tabs(cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h(px(theme.grow(MOVES_MIN_HEIGHT)))
                    .min_w_0()
                    .child(parts.notation),
            );
        if analysis.is_some() {
            panel = panel.child(analysis_slot(analysis));
        }
        div()
            .id("edit-game-wide")
            .flex()
            .flex_row()
            .items_start()
            .flex_1()
            .min_h_0()
            .w_full()
            .gap(px(theme.spacing.lg))
            .child(parts.board)
            .child(panel)
    }

    fn render_board_column(
        &self,
        snapshot: &GameSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let (top_color, bottom_color) = match snapshot.orientation {
            kingfisher_app::edit_game::Orientation::White => (Color::Black, Color::White),
            kingfisher_app::edit_game::Orientation::Black => (Color::White, Color::Black),
        };
        let eval_width = if self.shown_eval_bar().is_some() {
            48.0
        } else {
            0.0
        };
        div()
            .id("edit-game-board-column")
            .debug_selector(|| "edit-game-board-column".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w(px(self.board_side + eval_width))
            .flex_none()
            .child(self.render_player_row(snapshot, top_color, cx))
            .child(self.board_with_eval(theme))
            .child(self.render_player_row(snapshot, bottom_color, cx))
    }

    fn board_with_eval(&self, theme: Theme) -> Div {
        let board = div()
            .flex()
            .flex_row()
            .items_start()
            .gap(px(theme.spacing.sm));
        if let Some(eval_bar) = self.shown_eval_bar() {
            return board
                .child(div().h(px(self.board_side)).flex().child(eval_bar.clone()))
                .child(self.board.clone());
        }
        board.child(self.board.clone())
    }

    pub(super) fn refresh_layout(&mut self, cx: &mut Context<Self>) {
        self.list_state.remeasure();
        cx.notify();
    }

    fn bounds_probe(&self, weak: WeakEntity<EditGameView>) -> impl IntoElement {
        let slot = std::rc::Rc::clone(&self.bounds);
        let pending = std::rc::Rc::clone(&self.scroll_fix);
        // A hidden move list has no layout; it scrolls when it is shown again.
        let list_shown = self.panel == super::GamePanel::Moves;
        canvas(
            move |bounds, window, cx| {
                if list_shown && !matches!(pending.get(), PendingScroll::None) {
                    let scroll = pending.replace(PendingScroll::None);
                    schedule_scroll_fix(weak.clone(), scroll, window, cx);
                }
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

fn analysis_slot(analysis: Option<gpui::AnyView>) -> Stateful<gpui::Div> {
    div()
        .id("edit-analysis-slot")
        .debug_selector(|| "edit-analysis-slot".to_owned())
        .flex()
        .flex_none()
        .w_full()
        .min_w_0()
        .children(analysis)
}

fn update_bounds(
    slot: &std::rc::Rc<std::cell::RefCell<Option<gpui::Bounds<Pixels>>>>,
    bounds: gpui::Bounds<Pixels>,
) -> bool {
    let mut guard = slot.borrow_mut();
    let current = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let previous = guard.map(|old| (f32::from(old.size.width), f32::from(old.size.height)));
    *guard = Some(bounds);
    previous != Some(current)
}

fn schedule_bounds_refresh(
    weak: WeakEntity<EditGameView>,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    window.defer(cx, move |_window, cx| {
        drop(weak.update(cx, |view, cx| view.refresh_layout(cx)));
    });
}

fn schedule_scroll_fix(
    weak: WeakEntity<EditGameView>,
    pending: PendingScroll,
    window: &mut Window,
    cx: &mut gpui::App,
) {
    window.defer(cx, move |_window, cx| {
        drop(weak.update(cx, |view, cx| view.apply_pending_scroll(pending, cx)));
    });
}

pub(crate) fn board_orientation(orientation: Orientation) -> BoardOrientation {
    match orientation {
        Orientation::White => BoardOrientation::WhiteBottom,
        Orientation::Black => BoardOrientation::BlackBottom,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use gpui::{Bounds, TestAppContext, point, size};

    use super::*;
    use crate::apply_theme::Theme;
    use crate::edit_game::{EditGameView, GameAccess};

    fn layout(width: f32, height: f32, stacked: bool, eval_space: f32) -> BoardLayout {
        BoardLayout {
            width,
            height,
            stacked,
            eval_space,
        }
    }

    fn spaced_theme(lg: f32, xs: f32) -> Theme {
        let mut theme = Theme::default();
        theme.spacing.lg = lg;
        theme.spacing.xs = xs;
        theme
    }

    #[test]
    fn board_side_follows_each_layout_term_exactly() {
        let theme = spaced_theme(10.0, 4.0);
        assert_eq!(
            board_side_for(&layout(298.0, 1000.0, true, 48.0), &theme),
            230.0
        );
        assert_eq!(
            board_side_for(&layout(800.0, 500.0, true, 0.0), &theme),
            225.0
        );
        assert_eq!(
            board_side_for(&layout(100.0, 100.0, true, 0.0), &theme),
            200.0
        );
        assert_eq!(
            board_side_for(&layout(700.0, 1000.0, false, 0.0), &theme),
            350.0
        );
        assert_eq!(
            board_side_for(&layout(748.0, 1000.0, false, 48.0), &theme),
            350.0
        );
        assert_eq!(
            board_side_for(&layout(1000.0, 450.0, false, 0.0), &theme),
            350.0
        );
        assert_eq!(
            board_side_for(&layout(100.0, 100.0, false, 0.0), &theme),
            200.0
        );
    }

    #[test]
    fn bounds_updates_report_only_size_changes() {
        let slot = Rc::new(RefCell::new(None));
        let first = Bounds {
            origin: point(px(0.0), px(0.0)),
            size: size(px(100.0), px(50.0)),
        };
        assert!(update_bounds(&slot, first));
        assert!(!update_bounds(&slot, first));
        let moved = Bounds {
            origin: point(px(20.0), px(10.0)),
            size: size(px(100.0), px(50.0)),
        };
        assert!(!update_bounds(&slot, moved));
        let resized = Bounds {
            origin: point(px(20.0), px(10.0)),
            size: size(px(120.0), px(50.0)),
        };
        assert!(update_bounds(&slot, resized));
    }

    #[gpui::test]
    async fn layout_breakpoint_is_exact(cx: &mut TestAppContext) {
        let (view, visual) = cx
            .add_window_view(|_, cx| EditGameView::new(GameAccess::new(|_| None, |_, _| None), cx));
        visual.simulate_accessibility_activation();
        view.update(visual, |view, cx| {
            // A tall window has more room for the board above the panels.
            assert!(view.stage_layout(839.0, 1400.0, cx).stacked);
            assert!(!view.stage_layout(840.0, 1400.0, cx).stacked);
            // A low one has it beside them, until both would be equally small.
            assert!(!view.stage_layout(700.0, 560.0, cx).stacked);
            assert!(view.stage_layout(560.0, 440.0, cx).stacked);
            view.stage_layout(1000.0, 1000.0, cx);
            let side = view.board_side;
            view.board_side = side + 0.5;
            view.stage_layout(1000.0, 1000.0, cx);
            assert_eq!(view.board_side, side + 0.5);
            view.board_side = side + 0.51;
            view.stage_layout(1000.0, 1000.0, cx);
            assert_eq!(view.board_side, side);
        });
    }

    #[gpui::test]
    async fn refresh_layout_notifies_and_deferred_bounds_refresh_reaches_it(
        cx: &mut TestAppContext,
    ) {
        let (view, visual) = cx
            .add_window_view(|_, cx| EditGameView::new(GameAccess::new(|_| None, |_, _| None), cx));
        visual.simulate_accessibility_activation();
        let notifications = Rc::new(Cell::new(0_usize));
        let counter = Rc::clone(&notifications);
        let view_slot = view.clone();
        visual.update(|_, cx| {
            cx.observe(&view_slot, move |_, _| counter.set(counter.get() + 1))
                .detach();
        });
        view.update(visual, |view, cx| view.refresh_layout(cx));
        visual.update(|_, cx| {
            cx.refresh_windows();
        });
        assert!(notifications.get() > 0);
        notifications.set(0);
        visual.update(|window, cx| {
            schedule_bounds_refresh(view.downgrade(), window, cx);
        });
        visual.run_until_parked();
        visual.update(|_, cx| cx.refresh_windows());
        assert!(notifications.get() > 0);
    }
}
