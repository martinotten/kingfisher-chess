//! Putting the game or the shown position on the clipboard.

use gpui::{ClipboardItem, Context};
use kingfisher_domain::write_pgn::{PgnOptions, write_pgn};
use shakmaty::{EnPassantMode, fen::Fen};

use super::EditGameView;

impl EditGameView {
    /// Copies the whole game with its variations and comments.
    pub(super) fn copy_pgn(&self, cx: &mut Context<Self>) {
        if let Some(snapshot) = &self.snapshot {
            let pgn = write_pgn(&snapshot.tree, PgnOptions::default());
            cx.write_to_clipboard(ClipboardItem::new_string(pgn));
        }
    }

    /// Copies the position on the board.
    pub(super) fn copy_fen(&self, cx: &mut Context<Self>) {
        if let Some(snapshot) = &self.snapshot {
            let fen = Fen::from_position(snapshot.position(), EnPassantMode::Legal);
            cx.write_to_clipboard(ClipboardItem::new_string(fen.to_string()));
        }
    }
}
