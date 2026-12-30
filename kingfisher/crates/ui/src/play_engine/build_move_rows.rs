//! Groups the flat move list into one row per full move.

use kingfisher_app::play_engine::MoveSnapshot;
use shakmaty::Color;

use super::MoveRow;

pub(super) fn group_moves(moves: &[MoveSnapshot]) -> Vec<MoveRow> {
    let mut rows: Vec<MoveRow> = Vec::new();
    for mv in moves {
        let last = rows.last_mut();
        if let Some(row) = last
            && row.number == mv.number
            && mv.side == Color::Black
            && row.black.is_none()
        {
            row.black = Some(mv.san.clone());
            continue;
        }
        rows.push(MoveRow {
            number: mv.number,
            white: (mv.side == Color::White).then(|| mv.san.clone()),
            black: (mv.side == Color::Black).then(|| mv.san.clone()),
        });
    }
    rows
}
