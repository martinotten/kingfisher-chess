//! Material counting behaviour.

use kingfisher_domain::count_material::{
    MaterialBalance, MaterialDisplay, MaterialError, MaterialPoints, MaterialView, PieceCounts,
    PieceDifference, Player, count_material, select_material_display,
};

const INITIAL: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

fn empty_counts() -> PieceCounts {
    PieceCounts::default()
}

#[test]
fn initial_position_has_no_material_imbalance_or_captures() {
    let balance = count_material(INITIAL).unwrap();
    assert_eq!(
        balance,
        MaterialBalance {
            difference: PieceDifference::default(),
            captured_by_white: empty_counts(),
            captured_by_black: empty_counts(),
            advantage: MaterialPoints(0),
        }
    );
    assert_eq!(
        count_material("not a fen").unwrap_err(),
        MaterialError::InvalidFen
    );
    assert_eq!(
        count_material("8/8/8/8/8/8/8/8 w - - 0 1").unwrap_err(),
        MaterialError::InvalidFen
    );
    assert_eq!(
        MaterialError::InvalidFen.to_string(),
        "invalid FEN position"
    );
}

#[test]
fn scores_a_full_material_advantage_and_clamps_promotions() {
    let advantage = count_material("4k3/8/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1").unwrap();
    assert_eq!(
        advantage,
        MaterialBalance {
            difference: PieceDifference {
                pawns: 8,
                knights: 2,
                bishops: 2,
                rooks: 2,
                queens: 1,
            },
            captured_by_white: PieceCounts {
                pawns: 8,
                knights: 2,
                bishops: 2,
                rooks: 2,
                queens: 1,
            },
            captured_by_black: empty_counts(),
            advantage: MaterialPoints(39),
        }
    );
    let promoted = count_material("7k/8/8/8/8/8/8/1QQQ3K w - - 0 1").unwrap();
    assert_eq!(promoted.difference.queens, 3);
    assert_eq!(promoted.captured_by_black.queens, 0);
    assert_eq!(promoted.advantage, MaterialPoints(27));
}

#[test]
fn counts_black_advantage_and_each_captured_piece_kind() {
    let balance = count_material("rnbqkbnr/pppppppp/8/8/8/8/8/4K3 b - - 0 1").unwrap();
    assert_eq!(
        balance.difference,
        PieceDifference {
            pawns: -8,
            knights: -2,
            bishops: -2,
            rooks: -2,
            queens: -1,
        }
    );
    assert_eq!(balance.captured_by_white, empty_counts());
    assert_eq!(
        balance.captured_by_black,
        PieceCounts {
            pawns: 8,
            knights: 2,
            bishops: 2,
            rooks: 2,
            queens: 1,
        }
    );
    assert_eq!(balance.advantage, MaterialPoints(-39));
}

#[test]
fn counts_each_side_lost_piece_and_is_not_confused_by_promotions() {
    let after = count_material("rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNB1KBNR w KQkq - 0 1").unwrap();
    assert_eq!(
        after.captured_by_black,
        PieceCounts {
            queens: 1,
            ..Default::default()
        }
    );
    assert_eq!(
        after.captured_by_white,
        PieceCounts {
            queens: 1,
            ..Default::default()
        }
    );
    assert_eq!(after.difference, PieceDifference::default());
}

#[test]
fn display_shows_the_leading_side_difference() {
    let white_ahead = count_material("4k3/8/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1").unwrap();
    assert_eq!(
        select_material_display(&white_ahead, Player::White, MaterialView::Difference),
        MaterialDisplay {
            pawns: 8,
            knights: 2,
            bishops: 2,
            rooks: 2,
            queens: 1,
            label: Some(MaterialPoints(39)),
        }
    );
    assert_eq!(
        select_material_display(&white_ahead, Player::Black, MaterialView::Difference),
        MaterialDisplay::default()
    );
    let black_ahead = count_material("rnbqkbnr/pppppppp/8/8/8/8/8/4K3 w - - 0 1").unwrap();
    assert_eq!(
        select_material_display(&black_ahead, Player::Black, MaterialView::Difference),
        MaterialDisplay {
            pawns: 8,
            knights: 2,
            bishops: 2,
            rooks: 2,
            queens: 1,
            label: Some(MaterialPoints(-39)),
        }
    );
    assert_eq!(
        select_material_display(&black_ahead, Player::White, MaterialView::Difference),
        MaterialDisplay::default()
    );
}

#[test]
fn display_shows_captured_pieces_per_player_and_no_label_when_equal() {
    let white_ahead = count_material("4k3/8/8/8/8/8/PPPPPPPP/RNBQKBNR w - - 0 1").unwrap();
    assert_eq!(
        select_material_display(&white_ahead, Player::White, MaterialView::Captured),
        MaterialDisplay {
            pawns: 8,
            knights: 2,
            bishops: 2,
            rooks: 2,
            queens: 1,
            label: Some(MaterialPoints(39)),
        }
    );
    assert_eq!(
        select_material_display(&white_ahead, Player::Black, MaterialView::Captured),
        MaterialDisplay::default()
    );
    let black_ahead = count_material("rnbqkbnr/pppppppp/8/8/8/8/8/4K3 w - - 0 1").unwrap();
    assert_eq!(
        select_material_display(&black_ahead, Player::Black, MaterialView::Captured).pawns,
        8
    );
    assert_eq!(
        select_material_display(&black_ahead, Player::White, MaterialView::Captured).label,
        None
    );
    let equal = count_material(INITIAL).unwrap();
    for player in [Player::White, Player::Black] {
        assert_eq!(
            select_material_display(&equal, player, MaterialView::Difference).label,
            None
        );
    }
}
