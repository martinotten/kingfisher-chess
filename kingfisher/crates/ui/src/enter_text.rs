//! Text input with grapheme-correct editing, selection, clipboard and IME.

mod apply_ime_text;
mod edit_field;
mod edit_selection;
mod read_positions;
mod render_text_element;
mod render_text_input;
mod resolve_input_requests;
mod resolve_text_keys;

pub use edit_field::TextEditor;
pub use render_text_input::TextInputView;

#[cfg(test)]
mod tests;
