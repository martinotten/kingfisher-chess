//! Plain input and intent types for the board state machine.

use shakmaty::{Move, Role, Square};

use crate::draw_board::ShapeColor;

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
    /// Space bar.
    Space,
    /// Home key.
    Home,
    /// End key.
    End,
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

/// Whether the focused board consumed a key event.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum KeyResult {
    /// The key was left for the surrounding view.
    Propagated,
    /// The board consumed the key and optionally emitted an intent.
    Consumed(Option<Intent>),
}

/// A right-button shape currently being drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapePreview {
    /// Circle on a square.
    Circle {
        /// Square.
        square: Square,
        /// Colour.
        color: ShapeColor,
    },
    /// Arrow between squares.
    Arrow {
        /// Start square.
        from: Square,
        /// Current target square.
        to: Square,
        /// Colour.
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
