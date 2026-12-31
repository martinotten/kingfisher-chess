//! The drawing board of the setup editor with pointer interaction.

use std::rc::Rc;

use gpui::{
    AnyElement, Context, IntoElement, MouseButton, MouseDownEvent, MouseUpEvent, Role, Stateful,
    Window, canvas, div, prelude::*, px,
};
use kingfisher_app::set_up_position::SetupSnapshot;

use super::SetupPositionView;
use super::resolve_pointer::BoardPress;
use super::translate_setup::describe_cursor;
use crate::apply_theme::Theme;
use crate::draw_board::{Board, Coordinates};
use crate::translate_text::Language;

impl SetupPositionView {
    pub(super) fn render_board(
        &self,
        snapshot: &SetupSnapshot,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let cursor_piece = snapshot.position.piece_at(self.cursor);
        let label = describe_cursor(language, cursor_piece, self.cursor);
        let board = self.build_board(snapshot, label).build_element(cx);
        let size = px(self.board_geometry(snapshot).outer_side());
        let focused = self.board_focus.contains_focused(window, cx);
        let hit = div()
            .id("setup-board-hit")
            .debug_selector(|| "setup-board-hit".to_owned())
            .role(Role::Group)
            .aria_label(describe_cursor(language, cursor_piece, self.cursor))
            .relative()
            .size(size)
            .rounded(px(theme.radius.sm))
            .track_focus(&self.board_focus)
            .child(self.board_probe())
            .child(board)
            .children(self.focus_ring(focused, theme));
        self.attach_board_handlers(hit, cx)
    }

    fn build_board(&self, snapshot: &SetupSnapshot, label: String) -> Board {
        let orientation = Self::board_orientation(snapshot.flipped);
        let mut board = Board::from_board("setup-board", snapshot.position.board())
            .side(self.board_side)
            .orientation(orientation)
            .coordinates(Coordinates::Inside)
            .cursor(Some(self.cursor))
            .label(label);
        if let Some(drag) = self.drag.as_ref() {
            board = board
                .dimmed(drag.from)
                .drop_target(drag.hover)
                .ghost(self.ghost_piece(snapshot));
        }
        board
    }

    fn board_probe(&self) -> impl IntoElement {
        let slot = Rc::clone(&self.board_bounds);
        canvas(
            move |bounds, _, _| {
                *slot.borrow_mut() = Some(bounds);
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    fn focus_ring(&self, focused: bool, theme: Theme) -> Option<AnyElement> {
        if !focused {
            return None;
        }
        Some(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let mut quad = gpui::fill(bounds, theme.palette.focus_ring.opacity(0.0));
                    quad.border_widths = px(2.0).into();
                    quad.border_color = theme.palette.focus_ring.into();
                    window.paint_quad(quad);
                },
            )
            .absolute()
            .inset_0()
            .size_full()
            .into_any_element(),
        )
    }

    fn attach_board_handlers(
        &self,
        hit: Stateful<gpui::Div>,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        hit.on_key_down(cx.listener(Self::on_board_key))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, window, cx| {
                    let press = BoardPress {
                        button: MouseButton::Left,
                        event,
                    };
                    view.on_board_mouse_down(press, window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|view, event: &MouseDownEvent, window, cx| {
                    let press = BoardPress {
                        button: MouseButton::Right,
                        event,
                    };
                    view.on_board_mouse_down(press, window, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, event: &MouseUpEvent, _window, cx| {
                    view.finish_pointer_drag(event.position, cx);
                }),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|view, event: &MouseUpEvent, _window, cx| {
                    view.finish_pointer_drag(event.position, cx);
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|view, event: &MouseUpEvent, _window, cx| {
                    view.finish_pointer_drag(event.position, cx);
                }),
            )
    }
}
