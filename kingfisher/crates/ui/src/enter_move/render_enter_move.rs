//! The GPUI view that forwards board pointer and keyboard events to the machine.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    App, Bounds, Context, FocusHandle, Focusable, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render, Role, SharedString,
    Window, canvas, div, prelude::*,
};
use shakmaty::Chess;

use super::format_key_input::{key_from_event, map_modifiers};
use super::read_board_state::BoardState;
use super::resolve_intent::{Intent, KeyResult, MoveInput, MoveMachine, PointerButton};
use super::slide_pieces::Sliding;
use super::store_entry::MoveEntry;
use super::turn_wheel::{WheelStep, WheelTravel};
use crate::draw_board::{Arrow, BoardDisplay, Circle, Coordinates, Orientation};
use crate::translate_text::{Language, tr};

type IntentHandler = Rc<dyn Fn(&Intent, &mut Window, &mut App)>;
type WheelHandler = Rc<dyn Fn(WheelStep, &mut Window, &mut App)>;

/// An interactive board element that forwards input to [`MoveMachine`].
pub struct EnterMoveView {
    pub(super) machine: MoveMachine,
    pub(super) focus_handle: FocusHandle,
    pub(super) prefix: SharedString,
    pub(super) side: f32,
    pub(super) coordinates: Coordinates,
    pub(super) last_move: Option<(shakmaty::Square, shakmaty::Square)>,
    pub(super) circles: Vec<Circle>,
    pub(super) arrows: Vec<Arrow>,
    pub(super) pointer: Option<(f32, f32)>,
    pub(super) bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    on_intent: Option<IntentHandler>,
    pub(super) on_wheel: Option<WheelHandler>,
    pub(super) wheel: WheelTravel,
    pub(super) sliding: Sliding,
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
            coordinates: BoardDisplay::current(cx).coordinates,
            last_move: None,
            circles: Vec::new(),
            arrows: Vec::new(),
            pointer: None,
            bounds: Rc::new(RefCell::new(None)),
            on_intent: None,
            on_wheel: None,
            wheel: WheelTravel::default(),
            sliding: Sliding::default(),
        }
    }

    /// Sets the callback receiving each intent.
    pub fn on_intent(mut self, handler: impl Fn(&Intent, &mut Window, &mut App) + 'static) -> Self {
        self.on_intent = Some(Rc::new(handler));
        self
    }

    /// Sets the callback that goes through the moves with the wheel.
    pub fn on_wheel(
        mut self,
        handler: impl Fn(WheelStep, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_wheel = Some(Rc::new(handler));
        self
    }

    /// Sets the board side length in pixels.
    pub fn side(mut self, side: f32) -> Self {
        self.side = side;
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
    pub fn last_move(mut self, last_move: Option<(shakmaty::Square, shakmaty::Square)>) -> Self {
        self.last_move = last_move;
        self
    }

    /// Sets all board state in one call. A half-entered move survives as long as it can be finished.
    pub fn set_state(&mut self, state: BoardState, cx: &mut Context<Self>) {
        self.slide_to(&state.position, cx);
        if state.read_only {
            self.machine.set_position(&state.position);
        } else if state.position != *self.machine.position() {
            self.machine.follow_position(&state.position);
        }
        if !self.machine.is_tracking_pointer() {
            self.pointer = None;
        }
        self.machine.set_orientation(state.orientation);
        self.machine.set_allow_premove(state.premove_allowed);
        self.machine.set_read_only(state.read_only);
        self.side = state.side;
        self.last_move = state.last_move;
        self.circles = state.circles;
        self.arrows = state.arrows;
        cx.notify();
    }

    /// Replaces the position.
    pub fn set_position(&mut self, position: &Chess, cx: &mut Context<Self>) {
        self.machine.set_position(position);
        self.pointer = None;
        cx.notify();
    }

    /// The input state machine.
    pub fn machine(&self) -> &MoveMachine {
        &self.machine
    }

    #[cfg(test)]
    pub(crate) fn board_prefix(&self) -> &SharedString {
        &self.prefix
    }

    /// Whether the board currently owns plain keys: cursor mode, typed move
    /// entry or an open promotion choice.
    pub fn is_entering(&self) -> bool {
        self.machine.cursor_mode()
            || !self.machine.typed().is_empty()
            || self.machine.promotion().is_some()
    }

    /// The current complete board state.
    pub fn state(&self) -> BoardState {
        BoardState {
            position: self.machine.position().clone(),
            last_move: self.last_move,
            orientation: self.machine.orientation(),
            side: self.side,
            premove_allowed: self.machine.premove_allowed(),
            circles: self.circles.clone(),
            arrows: self.arrows.clone(),
            read_only: self.machine.read_only(),
        }
    }

    /// Moves keyboard focus to the board.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus_handle, cx);
    }

    fn emit(&self, intent: &Intent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(handler) = self.on_intent.clone() {
            handler(intent, window, cx);
        }
    }

    pub(super) fn dispatch(
        &mut self,
        input: MoveInput,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(intent) = self.machine.handle(input) {
            self.emit(&intent, window, cx);
        }
        cx.notify();
    }

    pub(super) fn global_move_listener(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.entity().downgrade();
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, _, _, cx| {
                    forward_global_move(&weak, event.position, cx);
                });
            },
        )
        .absolute()
        .inset_0()
        .size_full()
    }

    fn on_global_mouse_move(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if !self.machine.is_tracking_pointer() {
            return;
        }
        self.move_pointer(position, cx);
    }

    fn move_pointer(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        self.pointer = self.local_point(position);
        let square = self.point_square(position);
        self.machine.handle(MoveInput::PointerMove { square });
        cx.notify();
    }

    pub(super) fn on_left_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_mouse_down((PointerButton::Left, event), window, cx);
    }

    pub(super) fn on_right_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_mouse_down((PointerButton::Right, event), window, cx);
    }

    pub(super) fn on_mouse_down(
        &mut self,
        press: (PointerButton, &MouseDownEvent),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (button, event) = press;
        window.focus(&self.focus_handle, cx);
        self.pointer = self.local_point(event.position);
        let input = MoveInput::PointerDown {
            square: self.point_square(event.position),
            button,
            modifiers: map_modifiers(event.modifiers),
        };
        self.dispatch(input, window, cx);
    }

    pub(super) fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.machine.is_tracking_pointer() {
            return;
        }
        self.move_pointer(event.position, cx);
    }

    pub(super) fn on_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pointer = self.local_point(event.position);
        self.sliding.dropped = self.machine.drag_target();
        let input = MoveInput::PointerUp {
            square: self.point_square(event.position),
        };
        self.dispatch(input, window, cx);
        self.pointer = None;
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(key) = key_from_event(event) else {
            return;
        };
        match self.machine.press_key(key) {
            KeyResult::Propagated => {}
            KeyResult::Consumed(intent) => {
                window.prevent_default();
                cx.stop_propagation();
                if let Some(intent) = intent {
                    self.emit(&intent, window, cx);
                }
                cx.notify();
            }
        }
    }

    fn focus_click(&mut self, _: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus_handle, cx);
    }
}

impl Render for EnterMoveView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = Language::current(cx);
        self.coordinates = BoardDisplay::current(cx).coordinates;
        self.machine.set_entry(MoveEntry::current(cx));
        let board = self.render_board(cx, window);
        let entry_area = self.render_entry_area(cx);
        let promotion = self.render_promotion(cx);
        let status = self.render_live_status(cx);
        let label = if self.machine.cursor_mode() {
            self.machine.cursor_announcement(language)
        } else {
            tr!(language, "board.label").to_owned()
        };
        div()
            .id(format!("{}-root", self.prefix))
            .role(Role::Group)
            .aria_label(label)
            .relative()
            .flex()
            .flex_col()
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::focus_click))
            .child(status)
            .child(board)
            .children(entry_area)
            .children(promotion)
    }
}

fn forward_global_move(
    weak: &gpui::WeakEntity<EnterMoveView>,
    position: Point<Pixels>,
    cx: &mut App,
) {
    let Some(entity) = weak.upgrade() else {
        return;
    };
    entity.update(cx, |view, cx| view.on_global_mouse_move(position, cx));
}

impl Focusable for EnterMoveView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}
