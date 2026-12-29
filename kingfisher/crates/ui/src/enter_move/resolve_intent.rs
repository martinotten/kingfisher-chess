//! The plain board-input state machine that turns events into intents.

use shakmaty::{Chess, Move, Position, Role, Square};

use super::read_entry::validate;
use super::read_legal_moves::{castle_king_destination, move_from};
use crate::draw_board::{Orientation, ShapeColor};
use crate::translate_text::Language;

/// Keyboard modifiers relevant to shape colour selection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    /// Shift modifier.
    pub shift: bool,
    /// Alt modifier.
    pub alt: bool,
    /// Control modifier.
    pub ctrl: bool,
    /// Command or Windows modifier.
    pub meta: bool,
}

/// Which pointer button produced an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    /// Primary button.
    Left,
    /// Secondary button.
    Right,
}

/// A key or character event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyInput {
    /// Cursor left.
    Left,
    /// Cursor right.
    Right,
    /// Cursor up.
    Up,
    /// Cursor down.
    Down,
    /// Enter or select.
    Enter,
    /// Escape or cancel.
    Escape,
    /// Delete the last typed character.
    Backspace,
    /// A typed character.
    Character(char),
}

/// One input event accepted by [`MoveMachine`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveInput {
    /// A pointer button went down on a square or outside the board.
    PointerDown {
        /// The square under the pointer, if any.
        square: Option<Square>,
        /// The pressed button.
        button: PointerButton,
        /// Modifiers held at the press.
        modifiers: Modifiers,
    },
    /// The pointer moved to a square or off the board.
    PointerMove {
        /// The square under the pointer, if any.
        square: Option<Square>,
    },
    /// A pointer button went up on a square or outside the board.
    PointerUp {
        /// The square under the pointer, if any.
        square: Option<Square>,
    },
    /// A keyboard event.
    Key(KeyInput),
    /// A promotion button was chosen in the user interface.
    PickPromotion(Role),
}

/// A queued premove value; its legality is decided elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Premove {
    /// Origin square.
    pub from: Square,
    /// Destination square.
    pub to: Square,
    /// Promotion role when a pawn reaches the last rank.
    pub promotion: Option<Role>,
}

impl Premove {
    /// Creates a premove value.
    pub fn new(from: Square, to: Square, promotion: Option<Role>) -> Self {
        Self {
            from,
            to,
            promotion,
        }
    }
}

/// A pending promotion choice.
#[derive(Clone, Debug, PartialEq)]
pub struct PromotionChoice {
    /// Origin square.
    pub from: Square,
    /// Destination square.
    pub to: Square,
    /// All legal promotion roles, queen first.
    pub options: Vec<Role>,
    /// Currently highlighted role.
    pub selected: Role,
}

/// The outcome the machine emits to the surrounding view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Intent {
    /// A legal move was completed.
    Move(Move),
    /// A premove was queued as a value.
    QueuePremove(Premove),
    /// A circle was drawn.
    DrawCircle {
        /// The circled square.
        square: Square,
        /// The shape colour.
        color: ShapeColor,
    },
    /// An arrow was drawn.
    DrawArrow {
        /// Start square.
        from: Square,
        /// End square.
        to: Square,
        /// The shape colour.
        color: ShapeColor,
    },
}

/// The live validation state of typed move entry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EntryValidation {
    /// Nothing was typed.
    Empty,
    /// The text is a prefix of at least one legal move.
    Incomplete,
    /// The text names a legal move.
    Valid(Move),
    /// The text cannot become a legal move.
    Invalid,
}

/// The pure input state machine for a board.
pub struct MoveMachine {
    pub(super) position: Chess,
    pub(super) legal_moves: Vec<Move>,
    pub(super) orientation: Orientation,
    pub(super) allow_premove: bool,
    pub(super) cursor: Square,
    pub(super) selected: Option<Square>,
    pub(super) pressed: Option<Square>,
    pub(super) dragging: bool,
    pub(super) promotion: Option<PromotionChoice>,
    pub(super) shape_from: Option<(Square, ShapeColor)>,
    pub(super) typed: String,
    pub(super) premoves: Vec<Premove>,
}

impl MoveMachine {
    /// Creates a machine for a position with white at the bottom.
    pub fn new(position: &Chess) -> Self {
        Self {
            position: position.clone(),
            legal_moves: position.legal_moves().into_iter().collect(),
            orientation: Orientation::WhiteBottom,
            allow_premove: false,
            cursor: Square::A1,
            selected: None,
            pressed: None,
            dragging: false,
            promotion: None,
            shape_from: None,
            typed: String::new(),
            premoves: Vec::new(),
        }
    }

    /// Sets the board orientation for keyboard cursor movement.
    pub fn with_orientation(mut self, orientation: Orientation) -> Self {
        self.orientation = orientation;
        self
    }

    /// Enables or disables premove queueing.
    pub fn with_premove(mut self, allow: bool) -> Self {
        self.allow_premove = allow;
        self
    }

    /// Sets the starting keyboard cursor square.
    pub fn with_cursor(mut self, cursor: Square) -> Self {
        self.cursor = cursor;
        self
    }

    /// The current position.
    pub fn position(&self) -> &Chess {
        &self.position
    }

    /// The current board orientation.
    pub fn orientation(&self) -> Orientation {
        self.orientation
    }

    /// Whether premove queueing is enabled.
    pub fn premove_allowed(&self) -> bool {
        self.allow_premove
    }

    /// The keyboard cursor square.
    pub fn cursor(&self) -> Square {
        self.cursor
    }

    /// The selected square, if a piece is picked up.
    pub fn selected(&self) -> Option<Square> {
        self.selected
    }

    /// Whether a piece is being dragged.
    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    /// The origin square of a drag in progress.
    pub fn drag_origin(&self) -> Option<Square> {
        if self.dragging { self.pressed } else { None }
    }

    /// The pending promotion choice, if any.
    pub fn promotion(&self) -> Option<&PromotionChoice> {
        self.promotion.as_ref()
    }

    /// The legal moves in the current position.
    pub fn legal_moves(&self) -> &[Move] {
        &self.legal_moves
    }

    /// The current typed entry text.
    pub fn typed(&self) -> &str {
        &self.typed
    }

    /// Queued premove values.
    pub fn premoves(&self) -> &[Premove] {
        &self.premoves
    }

    /// The live validation of the typed entry.
    pub fn entry_validation(&self) -> EntryValidation {
        validate(&self.position, &self.legal_moves, &self.typed)
    }

    /// The accessible description of the keyboard cursor square.
    pub fn cursor_announcement(&self, language: Language) -> String {
        super::describe_square::describe_square(&self.position, self.cursor, language)
    }

    /// Replaces the position and clears transient selection state.
    pub fn set_position(&mut self, position: &Chess) {
        self.position = position.clone();
        self.legal_moves = position.legal_moves().into_iter().collect();
        self.clear_selection();
        self.promotion = None;
        self.shape_from = None;
        self.typed.clear();
    }

    /// Updates the board orientation.
    pub fn set_orientation(&mut self, orientation: Orientation) {
        self.orientation = orientation;
    }

    /// Enables or disables premove queueing.
    pub fn set_allow_premove(&mut self, allow: bool) {
        self.allow_premove = allow;
    }

    /// Squares a selected piece may move to.
    pub fn destinations(&self) -> Vec<Square> {
        let Some(selected) = self.selected else {
            return Vec::new();
        };
        let mut squares = Vec::new();
        for moves in &self.legal_moves {
            if move_from(*moves) != Some(selected) {
                continue;
            }
            let target = castle_king_destination(*moves).unwrap_or_else(|| moves.to());
            if !squares.contains(&target) {
                squares.push(target);
            }
        }
        squares
    }

    /// Handles one input event and returns an emitted intent.
    pub fn handle(&mut self, input: MoveInput) -> Option<Intent> {
        match input {
            MoveInput::PointerDown {
                square,
                button,
                modifiers,
            } => self.pointer_down(square, button, modifiers),
            MoveInput::PointerMove { square } => {
                self.pointer_move(square);
                None
            }
            MoveInput::PointerUp { square } => self.pointer_up(square),
            MoveInput::Key(key) => self.handle_key(key),
            MoveInput::PickPromotion(role) => self.pick_promotion(role),
        }
    }
}

impl MoveMachine {
    pub(super) fn clear_selection(&mut self) {
        self.selected = None;
        self.pressed = None;
        self.dragging = false;
    }

    pub(super) fn clear_move_state(&mut self) {
        self.clear_selection();
        self.promotion = None;
        self.shape_from = None;
    }

    pub(super) fn has_active_move_state(&self) -> bool {
        self.selected.is_some()
            || self.pressed.is_some()
            || self.dragging
            || self.promotion.is_some()
    }
}
