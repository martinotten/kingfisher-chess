//! The plain board-input state machine that turns events into intents.

use shakmaty::{Chess, Move, Position, Square};

use super::read_entry::validate;
use super::read_legal_moves::{castle_king_destination, move_from};
use super::read_premoves::premove_targets;
use super::store_entry::MoveEntry;
use crate::draw_board::{Orientation, ShapeColor};
use crate::translate_text::Language;

pub use super::read_input_events::{
    EntryValidation, Intent, KeyInput, KeyResult, Modifiers, MoveInput, PointerButton, Premove,
    PromotionChoice, ShapePreview,
};

/// The pure input state machine for a board.
pub struct MoveMachine {
    pub(super) position: Chess,
    pub(super) legal_moves: Vec<Move>,
    pub(super) orientation: Orientation,
    pub(super) allow_premove: bool,
    pub(super) entry: MoveEntry,
    pub(super) cursor: Square,
    pub(super) cursor_mode: bool,
    pub(super) read_only: bool,
    pub(super) selected: Option<Square>,
    pub(super) pressed: Option<Square>,
    pub(super) dragging: bool,
    pub(super) drag_target: Option<Square>,
    pub(super) promotion: Option<PromotionChoice>,
    pub(super) shape_from: Option<(Square, ShapeColor)>,
    pub(super) shape_to: Option<Square>,
    pub(super) typed: String,
}

impl MoveMachine {
    /// Creates a machine for a position with white at the bottom.
    pub fn new(position: &Chess) -> Self {
        Self {
            position: position.clone(),
            legal_moves: position.legal_moves().into_iter().collect(),
            orientation: Orientation::WhiteBottom,
            allow_premove: false,
            entry: MoveEntry::default(),
            cursor: Square::A1,
            cursor_mode: false,
            read_only: false,
            selected: None,
            pressed: None,
            dragging: false,
            drag_target: None,
            promotion: None,
            shape_from: None,
            shape_to: None,
            typed: String::new(),
        }
    }

    /// Sets the board orientation for keyboard cursor movement.
    pub fn with_orientation(mut self, orientation: Orientation) -> Self {
        self.orientation = orientation;
        self
    }

    /// Lets the side that is not to move enter its move in advance.
    pub fn with_premove(mut self, allow: bool) -> Self {
        self.allow_premove = allow;
        self
    }

    /// Sets how the person enters moves.
    pub fn with_entry(mut self, entry: MoveEntry) -> Self {
        self.entry = entry;
        self
    }

    /// Sets the starting keyboard cursor square.
    pub fn with_cursor(mut self, cursor: Square) -> Self {
        self.cursor = cursor;
        self
    }

    /// Makes the board read-only, blocking moves, shapes and typed entry.
    pub fn with_read_only(mut self, read_only: bool) -> Self {
        self.read_only = read_only;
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

    /// Whether the board cursor mode is active.
    pub fn cursor_mode(&self) -> bool {
        self.cursor_mode
    }

    /// Whether the board rejects edits.
    pub fn read_only(&self) -> bool {
        self.read_only
    }

    /// The square a dragged piece is currently over.
    pub fn drag_target(&self) -> Option<Square> {
        self.drag_target
    }

    /// Whether a pointer press or shape drawing is in progress.
    pub fn is_tracking_pointer(&self) -> bool {
        self.pressed.is_some() || self.shape_from.is_some()
    }

    /// The right-button shape being previewed.
    pub fn shape_preview(&self) -> Option<ShapePreview> {
        let (from, color) = self.shape_from?;
        let to = self.shape_to?;
        if to == from {
            Some(ShapePreview::Circle {
                square: from,
                color,
            })
        } else {
            Some(ShapePreview::Arrow { from, to, color })
        }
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

    /// The live validation of the typed entry.
    pub fn entry_validation(&self) -> EntryValidation {
        match self.typing_position() {
            Some((position, moves)) => validate(&position, &moves, &self.typed),
            None if self.typed.is_empty() => EntryValidation::Empty,
            None => EntryValidation::Invalid,
        }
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
        self.shape_to = None;
        self.drag_target = None;
        self.cursor_mode = false;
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

    /// Changes how the person enters moves.
    pub fn set_entry(&mut self, entry: MoveEntry) {
        self.entry = entry;
    }

    /// Enables or disables read-only mode.
    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
    }

    /// Squares a selected piece may move to.
    pub fn destinations(&self) -> Vec<Square> {
        let Some(selected) = self.selected else {
            return Vec::new();
        };
        if self.allow_premove {
            return premove_targets(&self.position, selected);
        }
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
            MoveInput::Key(key) => match self.press_key(key) {
                KeyResult::Consumed(intent) => intent,
                KeyResult::Propagated => None,
            },
            MoveInput::PointerDown { .. }
            | MoveInput::PointerMove { .. }
            | MoveInput::PointerUp { .. }
                if self.read_only =>
            {
                None
            }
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
            MoveInput::PickPromotion(role) => self.pick_promotion(role),
        }
    }

    /// Handles a key and reports whether the board consumed it.
    pub fn press_key(&mut self, key: KeyInput) -> KeyResult {
        if self.read_only {
            return self.press_read_only_key(key);
        }
        self.press_editable_key(key)
    }
}

impl MoveMachine {
    pub(super) fn clear_selection(&mut self) {
        self.selected = None;
        self.pressed = None;
        self.dragging = false;
        self.drag_target = None;
    }

    pub(super) fn clear_move_state(&mut self) {
        self.clear_selection();
        self.promotion = None;
        self.shape_from = None;
        self.shape_to = None;
        self.drag_target = None;
    }

    pub(super) fn has_active_move_state(&self) -> bool {
        self.selected.is_some()
            || self.pressed.is_some()
            || self.dragging
            || self.promotion.is_some()
    }
}
