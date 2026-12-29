//! Pointer and keyboard move entry with promotion, premove and typed moves.

mod describe_square;
mod read_entry;
mod read_legal_moves;
mod render_enter_move;
mod render_move_panels;
mod resolve_intent;
mod resolve_keyboard;
mod resolve_pointer;

pub use describe_square::{describe_square, square_name};
pub use render_enter_move::EnterMoveView;
pub use resolve_intent::{
    EntryValidation, Intent, KeyInput, Modifiers, MoveInput, MoveMachine, PointerButton, Premove,
    PromotionChoice,
};

#[cfg(test)]
mod tests;
