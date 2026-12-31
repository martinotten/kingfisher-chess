#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    reason = "behaviour tests cover complete editing flows with many assertions"
)]

use kingfisher_domain::edit_tree::Edit;
use kingfisher_domain::name_opening::{OpeningSuggestion, search_by_name};
use kingfisher_domain::parse_pgn::parse_game;
use kingfisher_domain::set_up_position::{FenProblem, PositionProblem, SetupPosition};
use shakmaty::{CastlingMode, CastlingSide, Chess, Color, Piece, Role, Square};

use super::{FenError, SetupAction, SetupIssue, SetupMode, SetupPositionFlow, SetupSnapshot};
use crate::edit_game::EditedGame;

fn square(name: &str) -> Square {
    name.parse().expect("valid square")
}

fn piece(color: Color, role: Role) -> Piece {
    Piece { color, role }
}

fn standard_fen() -> &'static str {
    "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
}

fn new_flow() -> SetupPositionFlow {
    SetupPositionFlow::new_game()
}

fn edit_flow(position: &Chess, has_moves: bool, flipped: bool) -> SetupPositionFlow {
    SetupPositionFlow::edit_game(position, has_moves, flipped)
}

#[test]
fn new_game_starts_standard_valid_with_a_white_pawn_brush() {
    let flow = new_flow();
    let snapshot = flow.snapshot();
    assert_eq!(snapshot.mode, SetupMode::NewGame);
    assert_eq!(snapshot.fen, standard_fen());
    assert_eq!(snapshot.fen_text, standard_fen());
    assert_eq!(snapshot.fen_error, None);
    assert_eq!(snapshot.halfmove_text, "0");
    assert_eq!(snapshot.fullmove_text, "1");
    assert_eq!(snapshot.brush, Some(piece(Color::White, Role::Pawn)));
    assert!(!snapshot.flipped);
    assert!(snapshot.can_apply);
    assert!(snapshot.issues.is_empty());
    assert!(!snapshot.confirm_apply);
    assert_eq!(snapshot.ep_square, None);
    assert_eq!(snapshot.ep_options, vec![None]);
    assert_eq!(snapshot.castling.len(), 4);
    for slot in snapshot.castling {
        assert!(slot.rook.is_some());
        assert!(slot.enabled);
    }
    assert_eq!(SetupPositionFlow::default().snapshot().fen, standard_fen());
}

#[test]
fn edit_game_starts_from_the_shown_position_with_orientation_and_move_flag() {
    let chess = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R b KQkq - 3 4"
        .parse::<shakmaty::fen::Fen>()
        .unwrap()
        .into_position::<Chess>(CastlingMode::Standard)
        .unwrap();
    let flow = edit_flow(&chess, true, true);
    let snapshot = flow.snapshot();
    assert_eq!(snapshot.mode, SetupMode::EditGame { has_moves: true });
    assert_eq!(
        snapshot.fen,
        shakmaty::fen::Fen::from_position(&chess, shakmaty::EnPassantMode::Legal).to_string()
    );
    assert!(snapshot.flipped);
    assert_eq!(
        snapshot.position.piece_at(square("c4")),
        Some(piece(Color::White, Role::Bishop))
    );
    assert_eq!(snapshot.position.fen(), snapshot.fen);
}

#[test]
fn brush_placement_move_removal_clear_reset_flip_and_turn_change_snapshot() {
    let mut flow = new_flow();
    let queen = piece(Color::White, Role::Queen);
    let effects = flow.apply(SetupAction::SelectBrush(Some(queen)));
    assert!(effects.applied.is_none());
    flow.apply(SetupAction::PlacePiece {
        square: square("e4"),
        piece: queen,
    });
    let snapshot = flow.snapshot();
    assert_eq!(snapshot.position.piece_at(square("e4")), Some(queen));
    assert_eq!(snapshot.brush, Some(queen));
    assert_eq!(
        snapshot.fen,
        "rnbqkbnr/pppppppp/8/8/4Q3/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1"
    );
    flow.apply(SetupAction::MovePiece {
        from: square("e4"),
        to: Some(square("d5")),
    });
    assert_eq!(flow.snapshot().position.piece_at(square("d5")), Some(queen));
    flow.apply(SetupAction::RemovePiece(square("d5")));
    assert_eq!(flow.snapshot().position.piece_at(square("d5")), None);
    flow.apply(SetupAction::SelectBrush(None));
    assert_eq!(flow.snapshot().brush, None);
    flow.apply(SetupAction::SetTurn(Color::Black));
    assert_eq!(flow.snapshot().position.turn(), Color::Black);
    flow.apply(SetupAction::Flip);
    assert!(flow.snapshot().flipped);
    flow.apply(SetupAction::Clear);
    let cleared = flow.snapshot();
    assert_eq!(cleared.fen, "8/8/8/8/8/8/8/8 w - - 0 1");
    assert_eq!(cleared.brush, Some(piece(Color::White, Role::King)));
    assert!(!cleared.can_apply);
    assert!(
        cleared
            .issues
            .contains(&SetupIssue::Position(PositionProblem::EmptyBoard))
    );
    flow.apply(SetupAction::ResetStart);
    assert_eq!(flow.snapshot().fen, standard_fen());
    assert!(flow.snapshot().can_apply);
}

#[test]
fn castling_slots_follow_kings_rooks_and_toggle_chess960_rights() {
    let mut flow = new_flow();
    let snapshot = flow.snapshot();
    let white_king = snapshot
        .castling
        .iter()
        .find(|slot| slot.color == Color::White && slot.side == CastlingSide::KingSide)
        .copied()
        .unwrap();
    assert_eq!(white_king.rook, Some(square("h1")));
    assert!(white_king.enabled);

    flow.apply(SetupAction::ToggleCastling {
        color: Color::White,
        side: CastlingSide::KingSide,
    });
    assert!(!flow.snapshot().castling[0].enabled);
    flow.apply(SetupAction::ToggleCastling {
        color: Color::White,
        side: CastlingSide::KingSide,
    });
    assert!(flow.snapshot().castling[0].enabled);

    let mut custom = SetupPositionFlow::new_game();
    custom.apply(SetupAction::Clear);
    for (name, piece) in [
        ("e8", piece(Color::Black, Role::King)),
        ("d1", piece(Color::White, Role::King)),
        ("g1", piece(Color::White, Role::Rook)),
    ] {
        custom.apply(SetupAction::PlacePiece {
            square: square(name),
            piece,
        });
    }
    let before = custom.snapshot();
    let king_side = before
        .castling
        .iter()
        .find(|slot| slot.color == Color::White && slot.side == CastlingSide::KingSide)
        .copied()
        .unwrap();
    assert_eq!(king_side.rook, Some(square("g1")));
    assert!(!king_side.enabled);
    custom.apply(SetupAction::ToggleCastling {
        color: Color::Black,
        side: CastlingSide::KingSide,
    });
    assert!(!custom.snapshot().castling[2].enabled);
    custom.apply(SetupAction::ToggleCastling {
        color: Color::White,
        side: CastlingSide::KingSide,
    });
    let after = custom.snapshot();
    assert!(after.castling[0].enabled);
    assert_eq!(after.position.castling_mode(), CastlingMode::Chess960);
    assert!(
        after.position.fen().contains(" K "),
        "{}",
        after.position.fen()
    );
    let start = custom.apply(SetupAction::Apply).applied.unwrap().start;
    assert_eq!(start.castling_mode(), CastlingMode::Chess960);
}

#[test]
fn en_passant_choices_only_offer_possible_squares() {
    let mut flow = new_flow();
    flow.apply(SetupAction::SetFen(
        "4k3/8/8/3pP3/8/8/8/4K3 w - - 0 1".into(),
    ));
    let snapshot = flow.snapshot();
    assert_eq!(snapshot.ep_options, vec![None, Some(square("d6"))]);
    flow.apply(SetupAction::SetEnPassant(Some(square("e6"))));
    assert_eq!(flow.snapshot().ep_square, None);
    flow.apply(SetupAction::SetEnPassant(Some(square("d6"))));
    let chosen = flow.snapshot();
    assert_eq!(chosen.ep_square, Some(square("d6")));
    assert!(chosen.fen.contains(" w - d6 "));
    flow.apply(SetupAction::SetTurn(Color::Black));
    assert_eq!(flow.snapshot().ep_square, None);
    flow.apply(SetupAction::SetEnPassant(None));
    assert_eq!(flow.snapshot().ep_square, None);
}

#[test]
fn fen_field_updates_board_and_keeps_invalid_text_with_a_reason() {
    let mut flow = new_flow();
    let custom = "4k3/8/8/8/8/8/8/4K3 b - - 4 12";
    flow.apply(SetupAction::SetFen(custom.into()));
    let loaded = flow.snapshot();
    assert_eq!(loaded.fen, custom);
    assert_eq!(loaded.fen_text, custom);
    assert_eq!(loaded.halfmove_text, "4");
    assert_eq!(loaded.fullmove_text, "12");
    assert_eq!(loaded.position.turn(), Color::Black);
    assert!(loaded.can_apply);

    flow.apply(SetupAction::SetFen("not a fen".into()));
    let invalid = flow.snapshot();
    assert_eq!(invalid.fen, custom);
    assert_eq!(invalid.fen_text, "not a fen");
    assert_eq!(
        invalid.fen_error,
        Some(FenError::Syntax(FenProblem::InvalidBoard))
    );
    assert!(!invalid.can_apply);
    assert!(flow.apply(SetupAction::Apply).applied.is_none());

    let illegal_fen = "8/8/8/8/8/8/8/8 w - - 0 1";
    flow.apply(SetupAction::SetFen(illegal_fen.into()));
    let illegal = flow.snapshot();
    assert_eq!(illegal.fen, custom);
    assert_eq!(illegal.fen_text, illegal_fen);
    assert_eq!(
        illegal.fen_error,
        Some(FenError::Illegal(vec![
            PositionProblem::EmptyBoard,
            PositionProblem::MissingKing
        ]))
    );
    assert!(!illegal.can_apply);

    flow.apply(SetupAction::SetTurn(Color::White));
    let recovered = flow.snapshot();
    assert_eq!(recovered.fen_error, None);
    assert_eq!(recovered.fen_text, recovered.fen);
    assert!(recovered.can_apply);
}

#[test]
fn fen_syntax_problems_are_reported() {
    let mut flow = new_flow();
    for (text, expected) in [
        ("", FenProblem::InvalidFen),
        ("8/8/8/8/8/8/8/8 x - - 0 1", FenProblem::InvalidTurn),
        ("8/8/8/8/8/8/8/8 w Z - 0 1", FenProblem::InvalidCastling),
        (
            "8/8/8/8/8/8/8/8 w - z9 0 1",
            FenProblem::InvalidEnPassantSquare,
        ),
        (
            "8/8/8/8/8/8/8/8 w - - x 1",
            FenProblem::InvalidHalfmoveClock,
        ),
        ("8/8/8/8/8/8/8/8 w - - 0 x", FenProblem::InvalidFullmoves),
        ("8/8/8/8/8/8/8/8 w - - 0 0", FenProblem::InvalidFullmoves),
    ] {
        flow.apply(SetupAction::SetFen(text.into()));
        assert_eq!(
            flow.snapshot().fen_error,
            Some(FenError::Syntax(expected)),
            "{text}"
        );
        assert_eq!(flow.snapshot().fen, standard_fen());
    }
}

#[test]
fn numeric_drafts_validate_disable_apply_and_update_fen_when_valid() {
    let mut flow = new_flow();
    flow.apply(SetupAction::SetHalfmove("4".into()));
    assert_eq!(flow.snapshot().halfmove_text, "4");
    assert!(flow.snapshot().fen.ends_with(" 4 1"));
    flow.apply(SetupAction::SetFullmove("12".into()));
    let full = flow.snapshot();
    assert_eq!(full.fullmove_text, "12");
    assert!(full.fen.ends_with(" - 4 12"));
    assert!(full.can_apply);

    flow.apply(SetupAction::SetHalfmove("4x".into()));
    assert_eq!(flow.snapshot().issues, vec![SetupIssue::InvalidHalfmove]);
    assert!(!flow.snapshot().can_apply);
    flow.apply(SetupAction::SetHalfmove("6".into()));
    assert_eq!(flow.snapshot().issues, Vec::new());
    flow.apply(SetupAction::SetFullmove("0".into()));
    let zero = flow.snapshot();
    assert_eq!(zero.issues, vec![SetupIssue::InvalidFullmove]);
    assert!(zero.fen.ends_with(" - 6 0"));
    assert!(!zero.can_apply);
    flow.apply(SetupAction::SetFullmove("nope".into()));
    assert_eq!(flow.snapshot().issues, vec![SetupIssue::InvalidFullmove]);
    flow.apply(SetupAction::SetFullmove("9".into()));
    assert!(flow.snapshot().can_apply);
}

#[test]
fn illegal_positions_never_apply_and_list_each_reason() {
    let mut flow = new_flow();
    flow.apply(SetupAction::Clear);
    flow.apply(SetupAction::PlacePiece {
        square: square("e8"),
        piece: piece(Color::Black, Role::King),
    });
    flow.apply(SetupAction::PlacePiece {
        square: square("e1"),
        piece: piece(Color::White, Role::King),
    });
    flow.apply(SetupAction::PlacePiece {
        square: square("a1"),
        piece: piece(Color::White, Role::Pawn),
    });
    let snapshot = flow.snapshot();
    assert!(
        snapshot
            .issues
            .contains(&SetupIssue::Position(PositionProblem::PawnsOnBackrank))
    );
    assert!(!snapshot.can_apply);
    assert!(flow.apply(SetupAction::Apply).applied.is_none());
    assert!(!flow.snapshot().confirm_apply);
}

#[test]
fn opening_choice_loads_position_and_resets_the_fen_field() {
    let suggestions = search_by_name("bongcloud");
    let opening: OpeningSuggestion = suggestions.first().cloned().expect("bongcloud");
    let mut flow = new_flow();
    flow.apply(SetupAction::SetFen("bad".into()));
    flow.apply(SetupAction::UseOpening(opening));
    let snapshot = flow.snapshot();
    assert_eq!(snapshot.fen_error, None);
    assert_eq!(snapshot.fen, snapshot.position.fen());
    assert_eq!(snapshot.fen_text, snapshot.fen);
    assert!(snapshot.can_apply);
    assert_eq!(
        snapshot.halfmove_text,
        snapshot.position.halfmoves().to_string()
    );
    assert_eq!(
        snapshot.fullmove_text,
        snapshot.position.fullmoves().to_string()
    );
}

#[test]
fn new_game_apply_emits_one_result_and_finishes_the_session() {
    let mut flow = new_flow();
    flow.apply(SetupAction::Flip);
    flow.apply(SetupAction::SetTurn(Color::Black));
    let effects = flow.apply(SetupAction::Apply);
    let applied = effects.applied.expect("applied");
    assert!(!effects.cancelled);
    assert!(applied.flipped);
    assert!(applied.start.fen().contains(" b "));
    assert_eq!(applied.start.fen(), flow.snapshot().position.fen());
    assert!(flow.apply(SetupAction::Apply).applied.is_none());
    assert!(!flow.apply(SetupAction::Cancel).cancelled);
}

#[test]
fn edit_without_moves_applies_directly() {
    let mut flow = edit_flow(&Chess::new(), false, false);
    let effects = flow.apply(SetupAction::Apply);
    assert!(effects.applied.is_some());
    assert!(!flow.snapshot().confirm_apply);
}

#[test]
fn edit_with_moves_asks_once_before_applying() {
    let mut flow = edit_flow(&Chess::new(), true, false);
    let first = flow.apply(SetupAction::Apply);
    assert!(first.applied.is_none());
    assert!(flow.snapshot().confirm_apply);
    assert_eq!(flow.mode(), SetupMode::EditGame { has_moves: true });
    assert!(flow.mode().is_edit());

    let dismissed = flow.apply(SetupAction::DismissConfirm);
    assert!(dismissed.applied.is_none());
    assert!(!flow.snapshot().confirm_apply);

    flow.apply(SetupAction::Apply);
    assert!(flow.snapshot().confirm_apply);
    flow.apply(SetupAction::SetTurn(Color::Black));
    assert!(!flow.snapshot().confirm_apply);
    flow.apply(SetupAction::Apply);
    assert!(flow.snapshot().confirm_apply);
    let confirmed = flow.apply(SetupAction::ConfirmApply);
    assert!(confirmed.applied.is_some());
    assert!(!flow.snapshot().confirm_apply);
    assert!(flow.apply(SetupAction::ConfirmApply).applied.is_none());
}

#[test]
fn invalid_and_unconfirmed_confirmations_do_nothing() {
    let mut flow = edit_flow(&Chess::new(), true, false);
    flow.apply(SetupAction::Clear);
    assert!(flow.apply(SetupAction::ConfirmApply).applied.is_none());
    flow.apply(SetupAction::SetFen(standard_fen().into()));
    assert!(flow.apply(SetupAction::ConfirmApply).applied.is_none());
    assert!(!flow.snapshot().confirm_apply);
}

#[test]
fn cancel_emits_cancel_and_blocks_later_actions() {
    let mut flow = new_flow();
    let effects = flow.apply(SetupAction::Cancel);
    assert!(effects.cancelled);
    assert!(effects.applied.is_none());
    assert!(flow.apply(SetupAction::Apply).applied.is_none());
    assert!(!flow.apply(SetupAction::Cancel).cancelled);
}

#[test]
fn confirmed_setup_replaces_a_game_as_one_undo_step_and_keeps_player_tags() {
    let mut game =
        EditedGame::from_tree(parse_game("[White \"Alice\"]\n[Black \"Bob\"]\n\n1. e4 e5 *").tree);
    let before = game.tree().clone();
    let mut flow = SetupPositionFlow::edit_game(game.position(), true, false);
    let custom = "4k3/8/8/8/8/8/8/4K3 w - - 0 1";
    flow.apply(SetupAction::SetFen(custom.into()));
    assert!(flow.apply(SetupAction::Apply).applied.is_none());
    let applied = flow
        .apply(SetupAction::ConfirmApply)
        .applied
        .expect("confirmed");
    let revision = game.revision();
    game.apply(Edit::ReplaceStart(applied.start)).unwrap();
    assert_eq!(game.tree().start().fen(), custom);
    assert_eq!(game.tree().main_line().count(), 1);
    assert!(
        game.tree()
            .tags()
            .iter()
            .any(|tag| tag.name == "White" && tag.value == "Alice")
    );
    assert!(
        game.tree()
            .tags()
            .iter()
            .any(|tag| tag.name == "FEN" && tag.value == custom)
    );
    assert_eq!(game.revision().get(), revision.get() + 1);
    assert!(game.undo());
    assert_eq!(game.tree(), &before);
}

#[test]
fn snapshot_clone_and_eq_and_position_edits_keep_fields_in_sync() {
    let flow = new_flow();
    let left = flow.snapshot();
    let right: SetupSnapshot = left.clone();
    assert_eq!(left, right);
    let position = SetupPosition::from_fen("4k3/8/8/3pP3/8/8/8/4K3 w - d6 4 12").unwrap();
    let validated = position.validate().unwrap();
    let mut other = edit_flow(validated.position(), true, false);
    other.apply(SetupAction::SetEnPassant(Some(square("d6"))));
    let snapshot = other.snapshot();
    assert_eq!(snapshot.ep_square, Some(square("d6")));
    assert_eq!(snapshot.halfmove_text, "4");
    assert_eq!(snapshot.fullmove_text, "12");
}
