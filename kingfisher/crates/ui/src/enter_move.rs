//! Pointer and keyboard move entry with promotion, premove and typed moves.

mod describe_square;
mod format_key_input;
mod read_board_state;
mod read_entry;
mod read_input_events;
mod read_legal_moves;
mod read_premoves;
mod render_enter_move;
mod render_move_board;
mod render_move_panels;
mod resolve_intent;
mod resolve_keyboard;
mod resolve_pointer;

pub use describe_square::{describe_square, square_name};
pub use read_board_state::BoardState;
pub use render_enter_move::EnterMoveView;
pub use resolve_intent::{
    EntryValidation, Intent, KeyInput, KeyResult, Modifiers, MoveInput, MoveMachine, PointerButton,
    Premove, PromotionChoice, ShapePreview,
};

#[cfg(test)]
mod tests;
