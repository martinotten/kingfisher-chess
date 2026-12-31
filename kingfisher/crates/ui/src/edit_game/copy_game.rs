//! Taking the game or the shown position elsewhere: the clipboard or an image.

use gpui::{ClipboardItem, Context};
use kingfisher_domain::write_pgn::{PgnOptions, write_pgn};
use shakmaty::{EnPassantMode, Position as _, fen::Fen};

use super::apply_shapes::board_shapes;
use super::render_board_panel::board_orientation;
use super::{EditGameEvent, EditGameView};
use crate::apply_theme::Theme;
use crate::draw_board::{BoardDisplay, BoardPicture};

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

    /// Hands the shown board with its drawings to the window, which knows where to save it.
    pub(super) fn save_image(&self, cx: &mut Context<Self>) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let (circles, arrows) = snapshot
            .selected_node()
            .map(board_shapes)
            .unwrap_or_default();
        let picture = BoardPicture {
            board: snapshot.position().board(),
            orientation: board_orientation(snapshot.orientation),
            pieces: BoardDisplay::current(cx).pieces,
            palette: Theme::current(cx).palette,
            circles,
            arrows,
        };
        let svg = picture.to_svg();
        self.emit_event(EditGameEvent::SaveImage { svg }, cx);
    }
}
