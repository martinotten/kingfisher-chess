//! Board, promotion and input-area rendering for [`EnterMoveView`].

use gpui::{
    Div, MouseButton, Pixels, Point, Role, SharedString, Stateful, Window, div, prelude::*, px,
};
use shakmaty::{Chess, Position, Square};

use super::format_key_input::role_tag;
use super::render_enter_move::EnterMoveView;
use super::render_move_panels::{render_entry, status_description};
use super::resolve_intent::{MoveInput, ShapePreview};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::draw_board::{Arrow, Board, BoardDisplay, BoardGeometry, Circle, GhostPiece};
use crate::translate_text::{Language, tr};

impl EnterMoveView {
    pub(super) fn geometry(&self) -> BoardGeometry {
        BoardGeometry::for_board(self.side, self.machine.orientation(), self.coordinates)
    }

    pub(super) fn local_point(&self, position: Point<Pixels>) -> Option<(f32, f32)> {
        let bounds = (*self.bounds.borrow())?;
        Some((
            f32::from(position.x - bounds.origin.x),
            f32::from(position.y - bounds.origin.y),
        ))
    }

    pub(super) fn point_square(&self, position: Point<Pixels>) -> Option<Square> {
        let (x, y) = self.local_point(position)?;
        self.geometry().point_to_square(x, y)
    }

    fn ghost_piece(&self, position: &Chess, origin: Square) -> Option<GhostPiece> {
        let piece = position.board().piece_at(origin)?;
        let rect = self.geometry().square_rect(origin)?;
        let (pointer_x, pointer_y) = self
            .pointer
            .unwrap_or((rect.x + rect.width / 2.0, rect.y + rect.height / 2.0));
        Some(GhostPiece::new(origin, piece).offset(
            pointer_x - rect.x - rect.width / 2.0,
            pointer_y - rect.y - rect.height / 2.0,
        ))
    }

    fn shape_lists(&self) -> (Vec<Circle>, Vec<Arrow>) {
        let mut circles = self.circles.clone();
        let mut arrows = self.arrows.clone();
        match self.machine.shape_preview() {
            Some(ShapePreview::Circle { square, color }) => {
                circles.push(Circle::new(square, color))
            }
            Some(ShapePreview::Arrow { from, to, color }) => {
                arrows.push(Arrow::new(from, to, color));
            }
            None => {}
        }
        (circles, arrows)
    }

    fn board_element(&self, language: Language, display: BoardDisplay) -> Board {
        let position = self.machine.position();
        let destinations = if display.legal_moves {
            self.machine.destinations()
        } else {
            Vec::new()
        };
        let mut board = Board::from_position(format!("{}-board", self.prefix), position)
            .side(self.side)
            .orientation(self.machine.orientation())
            .coordinates(self.coordinates)
            .selected(self.machine.selected())
            .slides(self.sliding.slides.clone())
            .destinations(destinations);
        if self.machine.cursor_mode() {
            board = board.cursor(Some(self.machine.cursor()));
        }
        if let Some((from, to)) = self.last_move
            && display.last_move
        {
            board = board.last_move(from, to);
        }
        let (circles, mut arrows) = self.shape_lists();
        if !display.arrows {
            arrows.clear();
        }
        board = board.circles(circles).arrows(arrows);
        if let Some(origin) = self.machine.drag_origin() {
            board = board
                .dimmed(Some(origin))
                .drop_target(self.machine.drag_target())
                .ghost(self.ghost_piece(position, origin));
        }
        board = board.label(self.board_label(language));
        board
    }

    fn board_label(&self, language: Language) -> String {
        if self.machine.cursor_mode() {
            self.machine.cursor_announcement(language)
        } else {
            tr!(language, "board.label").to_owned()
        }
    }

    fn bounds_probe(&self) -> impl gpui::IntoElement {
        let slot = std::rc::Rc::clone(&self.bounds);
        gpui::canvas(
            move |bounds, _, _| {
                *slot.borrow_mut() = Some(bounds);
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    fn focus_outline(&self, focused: bool, theme: Theme) -> Option<impl gpui::IntoElement> {
        focused.then(|| {
            let color = theme.palette.focus_ring;
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let mut quad = gpui::fill(bounds, color.opacity(0.0));
                    quad.border_widths = px(2.0).into();
                    quad.border_color = color.into();
                    window.paint_quad(quad);
                },
            )
            .absolute()
            .inset_0()
            .size_full()
        })
    }

    pub(super) fn render_board(
        &self,
        cx: &mut gpui::Context<Self>,
        window: &Window,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let display = BoardDisplay::current(cx);
        let geometry = self.geometry();
        let board = self
            .board_element(language, display)
            .build_element(window, cx);
        let probe = self.bounds_probe();
        let listener = self.global_move_listener(cx);
        let focus = self.focus_outline(self.focus_handle.is_focused(window), theme);
        div()
            .id(format!("{}-hit", self.prefix))
            .debug_selector(|| "enter-move-hit".to_owned())
            .relative()
            .size(px(geometry.outer_side()))
            .rounded(px(theme.radius.md))
            .child(probe)
            .child(listener)
            .child(board)
            .children(focus)
            .children(self.ghost_marker())
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_left_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_right_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Right, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_scroll(cx.listener(Self::on_scroll_wheel))
    }

    fn ghost_marker(&self) -> Option<gpui::AnyElement> {
        if !self.machine.is_dragging() {
            return None;
        }
        let (x, y) = self.pointer?;
        Some(
            div()
                .absolute()
                .left(px(x))
                .top(px(y))
                .size(px(0.0))
                .debug_selector(|| "enter-move-ghost-center".to_owned())
                .into_any_element(),
        )
    }

    pub(super) fn render_promotion(&self, cx: &mut gpui::Context<Self>) -> Option<Stateful<Div>> {
        let choice = self.machine.promotion()?.clone();
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let mut buttons = Vec::new();
        for role in &choice.options {
            let kind = if *role == choice.selected {
                ButtonKind::Primary
            } else {
                ButtonKind::Secondary
            };
            let role = *role;
            let id = format!("promotion-{}", role_tag(role));
            let label = super::render_move_panels::role_label(language, role);
            let button = Button::new(id, label, kind)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.dispatch(MoveInput::PickPromotion(role), window, cx);
                }))
                .render(cx);
            buttons.push(button);
        }
        let label = tr!(language, "move.promotion.label");
        Some(
            div()
                .id("enter-move-promotion")
                .role(Role::Group)
                .aria_label(label)
                .absolute()
                .top(px(theme.spacing.sm))
                .left(px(theme.spacing.sm))
                .right(px(theme.spacing.sm))
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(theme.spacing.sm))
                .p(px(theme.spacing.sm))
                .rounded(px(theme.radius.sm))
                .border_1()
                .border_color(theme.palette.border)
                .bg(theme.palette.panel)
                .child(div().text_color(theme.palette.text).child(label))
                .children(buttons),
        )
    }

    pub(super) fn render_entry_area(&self, cx: &gpui::Context<Self>) -> Option<Stateful<Div>> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        if !self.machine.cursor_mode() && self.machine.typed().is_empty() {
            return None;
        }
        Some(
            div()
                .id(format!("{}-field-space", self.prefix))
                .debug_selector(|| "enter-move-field-space".to_owned())
                .absolute()
                .left(px(theme.spacing.sm))
                .right(px(theme.spacing.sm))
                .bottom(px(theme.spacing.sm))
                .child(render_entry(&self.machine, language, theme)),
        )
    }

    pub(super) fn render_live_status(&self, cx: &gpui::Context<Self>) -> Stateful<Div> {
        let language = Language::current(cx);
        let description: SharedString =
            SharedString::from(status_description(&self.machine, language));
        div()
            .id(format!("{}-status", self.prefix))
            .debug_selector(|| "enter-move-status".to_owned())
            .role(Role::Status)
            .aria_label(description)
            .absolute()
            .size(px(0.0))
    }
}
