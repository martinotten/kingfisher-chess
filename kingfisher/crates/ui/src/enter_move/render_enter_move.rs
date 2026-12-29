//! The GPUI view that forwards board pointer and keyboard events to the machine.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    App, Bounds, Context, Div, FocusHandle, Focusable, KeyDownEvent, Modifiers as GpuiModifiers,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, Role,
    SharedString, Stateful, Window, canvas, div, prelude::*, px,
};
use shakmaty::{Chess, Position, Role as ChessRole, Square};

use super::render_move_panels::{render_entry, render_status};
use super::resolve_intent::{Intent, KeyInput, Modifiers, MoveInput, MoveMachine, PointerButton};
use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::draw_board::{Board, BoardGeometry, Coordinates, GhostPiece, Orientation};
use crate::translate_text::{Language, tr};

type IntentHandler = Rc<dyn Fn(&Intent, &mut Window, &mut App)>;

/// An interactive board element that forwards input to [`MoveMachine`].
pub struct EnterMoveView {
    machine: MoveMachine,
    focus_handle: FocusHandle,
    prefix: SharedString,
    side: f32,
    coordinates: Coordinates,
    last_move: Option<(Square, Square)>,
    on_intent: Option<IntentHandler>,
    bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
}

impl EnterMoveView {
    /// Creates the view for a position.
    pub fn new(cx: &mut Context<Self>, position: &Chess) -> Self {
        let prefix = SharedString::from(format!("enter-move-{}", cx.entity_id()));
        Self {
            machine: MoveMachine::new(position),
            focus_handle: cx.focus_handle().tab_stop(true).tab_index(0),
            prefix,
            side: 480.0,
            coordinates: Coordinates::Off,
            last_move: None,
            on_intent: None,
            bounds: Rc::new(RefCell::new(None)),
        }
    }

    /// Sets the callback receiving each intent.
    pub fn on_intent(mut self, handler: impl Fn(&Intent, &mut Window, &mut App) + 'static) -> Self {
        self.on_intent = Some(Rc::new(handler));
        self
    }

    /// Sets the board side length in pixels.
    pub fn side(mut self, side: f32) -> Self {
        self.side = side;
        self
    }

    /// Sets the coordinate label mode.
    pub fn coordinates(mut self, coordinates: Coordinates) -> Self {
        self.coordinates = coordinates;
        self
    }

    /// Sets the orientation and keyboard cursor direction.
    pub fn orientation(mut self, orientation: Orientation) -> Self {
        self.machine.set_orientation(orientation);
        self
    }

    /// Enables premove queueing.
    pub fn allow_premove(mut self, allow: bool) -> Self {
        self.machine.set_allow_premove(allow);
        self
    }

    /// Highlights the last move squares.
    pub fn last_move(mut self, last_move: Option<(Square, Square)>) -> Self {
        self.last_move = last_move;
        self
    }

    /// The input state machine.
    pub fn machine(&self) -> &MoveMachine {
        &self.machine
    }

    /// Moves keyboard focus to the board.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    /// Replaces the position.
    pub fn set_position(&mut self, position: &Chess, cx: &mut Context<Self>) {
        self.machine.set_position(position);
        cx.notify();
    }

    fn dispatch(&mut self, input: MoveInput, window: &mut Window, cx: &mut Context<Self>) {
        let intent = self.machine.handle(input);
        if let Some(intent) = intent
            && let Some(handler) = self.on_intent.clone()
        {
            handler(&intent, window, cx);
        }
        cx.notify();
    }

    fn point_square(&self, position: Point<Pixels>) -> Option<Square> {
        let bounds = (*self.bounds.borrow())?;
        let geometry =
            BoardGeometry::for_board(self.side, self.machine.orientation(), self.coordinates);
        geometry.point_to_square(
            f32::from(position.x - bounds.origin.x),
            f32::from(position.y - bounds.origin.y),
        )
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus_handle, cx);
        let button = match event.button {
            MouseButton::Left => PointerButton::Left,
            MouseButton::Right => PointerButton::Right,
            _ => return,
        };
        let input = MoveInput::PointerDown {
            square: self.point_square(event.position),
            button,
            modifiers: map_modifiers(event.modifiers),
        };
        self.dispatch(input, window, cx);
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let input = MoveInput::PointerMove {
            square: self.point_square(event.position),
        };
        self.dispatch(input, window, cx);
    }

    fn on_mouse_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let input = MoveInput::PointerUp {
            square: self.point_square(event.position),
        };
        self.dispatch(input, window, cx);
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = key_from_event(event) else {
            return;
        };
        window.prevent_default();
        cx.stop_propagation();
        self.dispatch(MoveInput::Key(key), window, cx);
    }

    fn focus_click(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
    }

    fn render_promotion(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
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
            let label = role_label(language, role);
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
                .flex()
                .items_center()
                .gap(px(theme.spacing.sm))
                .child(div().text_color(theme.palette.text).child(label))
                .children(buttons),
        )
    }

    fn render_board(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let geometry =
            BoardGeometry::for_board(self.side, self.machine.orientation(), self.coordinates);
        let mut board =
            Board::from_position(format!("{}-board", self.prefix), self.machine.position())
                .side(self.side)
                .orientation(self.machine.orientation())
                .coordinates(self.coordinates)
                .selected(self.machine.selected())
                .destinations(self.machine.destinations())
                .label(self.machine.cursor_announcement(language));
        if let Some((from, to)) = self.last_move {
            board = board.last_move(from, to);
        }
        if let Some(origin) = self.machine.drag_origin()
            && let Some(piece) = self.machine.position().board().piece_at(origin)
        {
            board = board.ghost(Some(GhostPiece::new(origin, piece)));
        }
        let slot = Rc::clone(&self.bounds);
        let probe = canvas(
            move |bounds, _, _| {
                *slot.borrow_mut() = Some(bounds);
            },
            |_, _, _, _| (),
        )
        .absolute()
        .inset_0()
        .size_full();
        div()
            .id(format!("{}-hit", self.prefix))
            .debug_selector(|| "enter-move-hit".to_owned())
            .relative()
            .size(px(geometry.outer_side()))
            .rounded(px(theme.radius.md))
            .child(probe)
            .child(board.build_element(cx))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
    }
}

fn map_modifiers(modifiers: GpuiModifiers) -> Modifiers {
    Modifiers {
        shift: modifiers.shift,
        alt: modifiers.alt,
        ctrl: modifiers.control,
        meta: modifiers.platform,
    }
}

fn key_from_event(event: &KeyDownEvent) -> Option<KeyInput> {
    match event.keystroke.key.as_str() {
        "left" => Some(KeyInput::Left),
        "right" => Some(KeyInput::Right),
        "up" => Some(KeyInput::Up),
        "down" => Some(KeyInput::Down),
        "enter" => Some(KeyInput::Enter),
        "escape" => Some(KeyInput::Escape),
        "backspace" => Some(KeyInput::Backspace),
        _ => {
            let stroke = &event.keystroke;
            let text = stroke
                .key_char
                .as_deref()
                .filter(|text| text.chars().count() == 1)
                .or_else(|| (stroke.key.chars().count() == 1).then_some(stroke.key.as_str()))?;
            let character = text.chars().next()?;
            character
                .is_ascii_graphic()
                .then_some(KeyInput::Character(character))
        }
    }
}

fn role_tag(role: ChessRole) -> &'static str {
    match role {
        ChessRole::Queen => "queen",
        ChessRole::Rook => "rook",
        ChessRole::Bishop => "bishop",
        _ => "knight",
    }
}

fn role_label(language: Language, role: ChessRole) -> &'static str {
    match role {
        ChessRole::Queen => tr!(language, "move.promotion.queen"),
        ChessRole::Rook => tr!(language, "move.promotion.rook"),
        ChessRole::Bishop => tr!(language, "move.promotion.bishop"),
        _ => tr!(language, "move.promotion.knight"),
    }
}

impl Render for EnterMoveView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let entry = render_entry(&self.machine, language, theme);
        let status = render_status(&self.machine, language, theme);
        let promotion = self.render_promotion(cx);
        let board = self.render_board(cx);
        let label = tr!(language, "board.label");
        let focus_theme = theme;
        div()
            .id(format!("{}-root", self.prefix))
            .role(Role::Group)
            .aria_label(label)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .track_focus(&self.focus_handle)
            .rounded(px(theme.radius.md))
            .focus(move |style| crate::apply_theme::apply_focus_for(style, &focus_theme))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::focus_click))
            .child(board)
            .child(entry)
            .children(promotion)
            .children(status)
    }
}

impl Focusable for EnterMoveView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
