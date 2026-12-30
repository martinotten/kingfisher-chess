use std::path::PathBuf;

use kingfisher_domain::edit_tree::{Edit, Shape, ShapeBrush};
use kingfisher_domain::game_tree::{Glyph, NodeId, Outcome, Step};
use kingfisher_domain::parse_pgn::parse_game;
use kingfisher_domain::write_pgn::PgnOptions;
use shakmaty::fen::ParseFenError;
use shakmaty::san::San;
use shakmaty::{Bitboard, Color, Piece, Position, PositionErrorKinds, Role, Square};

use super::edit_start::{map_fen_error, map_problems};
use super::*;
use crate::locate_game::{FilePlace, FileStamp, GameKey, OpenedGame};

fn tree_of(pgn: &str) -> GameTree {
    parse_game(pgn).tree
}

fn game_of(pgn: &str) -> EditedGame {
    EditedGame::from_tree(tree_of(pgn))
}

fn mv(game: &EditedGame, san: &str) -> shakmaty::Move {
    let move_value = San::from_ascii(san.as_bytes()).unwrap();
    move_value.to_move(game.position()).unwrap()
}

fn detached_id() -> NodeId {
    let mut other = game_of("1. e4 e5 2. Nf3 Nc6 3. Bb5 a6 4. Ba4 Nf6 5. O-O Be7 6. Re1 *");
    let id = node_named(&other, "Re1");
    other.delete(id).unwrap();
    id
}

fn node_named(game: &EditedGame, san: &str) -> NodeId {
    let tree = game.tree();
    let mut pending = vec![tree.root()];
    while let Some(id) = pending.pop() {
        let Some(node) = tree.node(id) else {
            continue;
        };
        if let Some(Step::Move(move_value)) = node.step() {
            let parent = node
                .parent()
                .and_then(|parent| tree.node(parent))
                .map(|item| item.position())
                .unwrap_or_else(|| tree.start().position());
            if shakmaty::san::SanPlus::from_move(parent.clone(), move_value).to_string() == san {
                return id;
            }
        }
        pending.extend(node.children().iter().rev().copied());
    }
    panic!("missing node {san}");
}

fn square(name: &str) -> Square {
    Square::from_ascii(name.as_bytes()).unwrap()
}

fn open_place() -> FilePlace {
    FilePlace {
        path: PathBuf::from("games.pgn"),
        index: 2,
        key: GameKey::of_text("1. e4 *"),
        stamp: FileStamp::new(1, Some(2), [3; 32]),
    }
}

#[test]
fn new_game_has_standard_start_origin_clean_and_white_orientation() {
    let game = EditedGame::default();
    assert_eq!(game.tree().start().fen(), StartPosition::standard().fen());
    assert_eq!(game.origin(), &GameOrigin::New);
    assert!(!game.is_unsaved());
    assert_eq!(game.revision().get(), 0);
    assert_eq!(game.orientation(), Orientation::White);
    assert_eq!(game.last_move(), None);
    assert_eq!(game.position().turn(), Color::White);
    assert_eq!(game.selected_path(), Vec::<usize>::new());
}

#[test]
fn orientation_flips_without_touching_content_and_root_is_selected() {
    let mut game = EditedGame::new();
    assert!(matches!(game.tree().node(game.selected()), Some(node) if node.is_root()));
    game.set_orientation(Orientation::Black);
    assert_eq!(game.orientation(), Orientation::Black);
    game.flip();
    assert_eq!(game.orientation(), Orientation::White);
    game.flip();
    assert_eq!(game.orientation(), Orientation::Black);
    assert_eq!(game.revision().get(), 0);
}

#[test]
fn opened_and_restored_constructors_keep_origin_and_dirty_state() {
    let place = open_place();
    let opened = OpenedGame {
        index: 2,
        tree: tree_of("1. e4 *"),
        notes: Vec::new(),
        place: place.clone(),
    };
    let game = EditedGame::from_opened(opened);
    assert_eq!(game.origin(), &GameOrigin::File(place.clone()));
    assert!(!game.is_unsaved());
    let clean = EditedGame::from_restored(tree_of("1. d4 *"), GameOrigin::File(place), false);
    assert!(!clean.is_unsaved());
    let dirty = EditedGame::from_restored(tree_of("1. d4 *"), GameOrigin::New, true);
    assert!(dirty.is_unsaved());
    let mut other = EditedGame::new();
    other.set_origin(GameOrigin::Database(DatabasePlace {
        path: PathBuf::from("db.duckdb"),
        game_id: 7,
    }));
    assert!(matches!(other.origin(), GameOrigin::Database(_)));
    assert_eq!(GameOrigin::default(), GameOrigin::New);
    assert_eq!(Orientation::default(), Orientation::White);
}

#[test]
fn saved_revision_marks_only_that_content_as_saved() {
    let mut game = EditedGame::new();
    game.play_move(mv(&game, "e4"), PlayChoice::NewVariation)
        .unwrap();
    let first = game.revision();
    assert!(game.is_unsaved());
    game.play_move(mv(&game, "e5"), PlayChoice::NewVariation)
        .unwrap();
    assert!(game.is_unsaved());
    game.mark_saved(first);
    assert_eq!(game.saved_revision(), Some(first));
    assert!(game.is_unsaved());
    game.undo();
    assert_eq!(game.revision(), first);
    assert!(!game.is_unsaved());
    game.redo();
    assert!(game.is_unsaved());
}

#[test]
fn playing_moves_selects_last_move_and_formats_pgn() {
    let mut game = EditedGame::new();
    let e4 = mv(&game, "e4");
    let applied = game.play_move(e4, PlayChoice::NewVariation).unwrap();
    assert!(applied.changed);
    assert_eq!(game.last_move(), Some(Step::Move(e4)));
    assert_eq!(game.position().turn(), Color::Black);
    let e5 = mv(&game, "e5");
    game.play_move(e5, PlayChoice::NewVariation).unwrap();
    assert!(game.pgn().contains("1. e4 e5"));
}

#[test]
fn pgn_export_honours_options() {
    let mut game = EditedGame::new();
    let e4 = mv(&game, "e4");
    game.play_move(e4, PlayChoice::NewVariation).unwrap();
    let plain = game.pgn_with(PgnOptions {
        comments: false,
        glyphs: false,
        variations: false,
        extra_markups: false,
    });
    assert!(plain.contains("1. e4"));
}

#[test]
fn undo_and_redo_walk_the_history_to_both_ends() {
    let mut game = EditedGame::new();
    let e4 = mv(&game, "e4");
    game.play_move(e4, PlayChoice::NewVariation).unwrap();
    let e5 = mv(&game, "e5");
    game.play_move(e5, PlayChoice::NewVariation).unwrap();
    assert!(game.undo());
    assert!(game.undo());
    assert!(!game.undo());
    assert!(game.redo());
    assert!(game.redo());
    assert!(!game.redo());
}

#[test]
fn new_main_line_promotes_a_new_step_and_keeps_existing_main() {
    let mut game = game_of("1. e4 e5 *");
    let e4 = node_named(&game, "e4");
    game.go_to(e4);
    let c5 = mv(&game, "c5");
    game.play_move(c5, PlayChoice::NewMainLine).unwrap();
    assert_eq!(game.selected_path(), vec![0, 0]);
    assert_eq!(game.tree().children(e4).unwrap().len(), 2);
    assert_eq!(
        game.tree().node(game.selected()).unwrap().step(),
        Some(Step::Move(c5))
    );

    let mut existing = game_of("1. e4 e5 (1... c5) *");
    existing.go_to(e4);
    existing.play_move(c5, PlayChoice::NewVariation).unwrap();
    existing.go_to(e4);
    existing.play_move(c5, PlayChoice::NewMainLine).unwrap();
    let children = existing.tree().children(e4).unwrap().to_vec();
    assert_eq!(children.len(), 2);
    assert_eq!(
        existing.tree().node(children[0]).unwrap().step(),
        Some(Step::Move(c5))
    );

    let mut main_only = game_of("1. e4 e5 *");
    main_only.go_to(e4);
    let e5_move = mv(&main_only, "e5");
    main_only
        .play_move(e5_move, PlayChoice::NewMainLine)
        .unwrap();
    assert_eq!(
        main_only.tree().node(main_only.selected()).unwrap().step(),
        Some(Step::Move(e5_move))
    );
    let mut leaf = game_of("1. e4 *");
    leaf.go_to(node_named(&leaf, "e4"));
    let leaf_e5 = mv(&leaf, "e5");
    leaf.play_move(leaf_e5, PlayChoice::NewMainLine).unwrap();
    assert_eq!(
        leaf.tree().node(leaf.selected()).unwrap().step(),
        Some(Step::Move(leaf_e5))
    );
}

#[test]
fn overwrite_replaces_only_the_main_next_move() {
    let mut game = game_of("1. e4 e5 2. Nf3 *");
    let e4_node = node_named(&game, "e4");
    game.go_to(e4_node);
    let e5_move = mv(&game, "e5");
    game.play_move(e5_move, PlayChoice::Overwrite).unwrap();
    assert_eq!(
        game.tree().node(game.selected()).unwrap().step(),
        Some(Step::Move(e5_move))
    );

    let mut replace = game_of("1. e4 e5 2. Nf3 *");
    replace.go_to(node_named(&replace, "e4"));
    let d5 = mv(&replace, "d5");
    replace.play_move(d5, PlayChoice::Overwrite).unwrap();
    assert_eq!(
        replace.tree().node(replace.selected()).unwrap().step(),
        Some(Step::Move(d5))
    );
    assert_eq!(
        replace
            .tree()
            .descendants(replace.tree().root())
            .unwrap()
            .count(),
        2
    );

    let mut at_end = game_of("1. e4 *");
    at_end.go_to(node_named(&at_end, "e4"));
    let e5 = mv(&at_end, "e5");
    at_end.play_move(e5, PlayChoice::Overwrite).unwrap();
    assert_eq!(
        at_end.tree().node(at_end.selected()).unwrap().step(),
        Some(Step::Move(e5))
    );
}

#[test]
fn overwrite_promotes_an_existing_variation_or_new_step_over_remaining_ones() {
    let mut game = game_of("1. e4 e5 (1... c5) (1... d5) *");
    game.go_to(node_named(&game, "e4"));
    let c5 = mv(&game, "c5");
    game.play_move(c5, PlayChoice::Overwrite).unwrap();
    let children = game.tree().children(node_named(&game, "e4")).unwrap();
    assert_eq!(game.selected(), children[0]);

    let mut fresh = game_of("1. e4 e5 (1... c5) *");
    fresh.go_to(node_named(&fresh, "e4"));
    let e6 = mv(&fresh, "e6");
    fresh.play_move(e6, PlayChoice::Overwrite).unwrap();
    assert_eq!(
        fresh.tree().node(fresh.selected()).unwrap().step(),
        Some(Step::Move(e6))
    );
}

#[test]
fn overwrite_refuses_an_illegal_step_without_deleting_the_next_move() {
    let mut game = game_of("1. e4 e5 2. Nf3 *");
    game.go_to(node_named(&game, "e4"));
    let before = game.tree().clone();
    let revision = game.revision();
    let illegal = San::from_ascii(b"e4")
        .unwrap()
        .to_move(EditedGame::new().position())
        .unwrap();
    let result = game.play_move(illegal, PlayChoice::Overwrite);
    assert!(result.is_err());
    assert_eq!(game.tree(), &before);
    assert_eq!(game.revision(), revision);
}

#[test]
fn navigation_walks_children_and_parents() {
    let mut game = game_of("1. e4 e5 (1... c5 2. d4) (1... d6) 2. Nf3 *");
    assert!(game.next_move());
    assert_eq!(game.selected_path(), vec![0]);
    assert!(game.next_move());
    assert_eq!(game.selected_path(), vec![0, 0]);
    assert!(game.previous_move());
    assert_eq!(game.selected_path(), vec![0]);
}

#[test]
fn navigation_stops_at_leaves_root_only_siblings_and_unknown_nodes() {
    let mut game = game_of("1. e4 e5 (1... c5 2. d4) (1... d6) 2. Nf3 *");
    game.go_to_path(&[0]);
    assert!(!game.next_variation());
    assert!(game.next_move());
    assert!(game.next_move());
    assert_eq!(game.selected_path(), vec![0, 0, 0]);
    assert!(!game.next_move());
    let detached = detached_id();
    assert!(!game.go_to(detached));
}

#[test]
fn variations_cycle_through_siblings_and_wrap() {
    let mut game = game_of("1. e4 e5 (1... c5 2. d4) (1... d6) 2. Nf3 *");
    game.go_to_path(&[0, 0]);
    assert!(game.next_variation());
    assert_eq!(game.selected_path(), vec![0, 1]);
    assert!(game.previous_variation());
    assert_eq!(game.selected_path(), vec![0, 0]);
    assert!(game.previous_variation());
    assert_eq!(game.selected_path(), vec![0, 2]);
    assert!(game.next_variation());
    assert_eq!(game.selected_path(), vec![0, 0]);
}

#[test]
fn variation_start_and_end_follow_the_current_branch() {
    let mut game = game_of("1. e4 e5 (1... c5 2. Nf3) *");
    game.go_to_path(&[0, 1, 0]);
    assert_eq!(game.selected_path(), vec![0, 1, 0]);
    game.go_to_variation_start();
    assert_eq!(game.selected_path(), vec![0, 1]);
    game.go_to_variation_end();
    assert_eq!(game.selected_path(), vec![0, 1, 0]);
    game.go_to_path(&[0, 0, 0]);
    game.go_to_variation_start();
    assert_eq!(game.selected_path(), Vec::<usize>::new());
}

#[test]
fn branching_point_navigation_skips_single_child_chains() {
    let mut line = game_of("1. e4 e5 2. Nf3 Nc6 *");
    line.next_branching_point();
    assert_eq!(line.selected_path(), vec![0, 0, 0, 0]);
    line.go_to_path(&[0, 0, 0]);
    line.previous_branching_point();
    assert_eq!(line.selected_path(), Vec::<usize>::new());
    let mut branched = game_of("1. e4 e5 (1. d4 d5) *");
    branched.go_to_path(&[0]);
    branched.next_branching_point();
    assert_eq!(branched.selected_path(), vec![0, 0]);
    branched.go_to_path(&[0]);
    branched.previous_branching_point();
    assert_eq!(branched.selected_path(), Vec::<usize>::new());
}

#[test]
fn leaf_stays_put_for_branching_point_navigation_and_branch_start_wraps_to_root() {
    let mut leaf = game_of("1. e4 *");
    leaf.go_to_path(&[0]);
    let before = leaf.selected();
    assert_eq!(leaf.previous_branching_point(), before);
    assert_eq!(leaf.selected(), before);
    assert_eq!(leaf.next_branching_point(), before);
    assert_eq!(leaf.selected(), before);
    leaf.go_to_variation_start();
    assert_eq!(leaf.selected_path(), Vec::<usize>::new());
}

#[test]
fn branching_navigation_stops_at_non_main_branching_nodes_and_child_counts() {
    let mut deep = game_of("1. e4 e5 (1... c5) 2. Nf3 Nc6 *");
    deep.go_to_path(&[0, 0, 0]);
    deep.previous_branching_point();
    assert_eq!(deep.selected_path(), vec![0]);
    let mut branching = game_of("1. e4 e5 (1... c5) 2. Nf3 *");
    branching.next_branching_point();
    assert_eq!(branching.selected_path(), vec![0]);
    let mut root = game_of("1. e4 (1. d4) *");
    root.next_branching_point();
    assert_eq!(root.selected_path(), vec![0]);
    root.go_to_start();
    root.previous_branching_point();
    assert_eq!(root.selected_path(), Vec::<usize>::new());
}

#[test]
fn start_end_and_clamped_paths_select_expected_nodes() {
    let mut game = game_of("1. e4 e5 (1... c5 2. d4) (1... d6) 2. Nf3 *");
    game.go_to_end();
    assert_eq!(game.selected_path(), vec![0, 0, 0]);
    let root = game.tree().root();
    game.go_to_start();
    assert_eq!(game.selected(), root);
    game.go_to_path(&[0, 1, 0]);
    assert_eq!(game.selected_path(), vec![0, 1, 0]);
    game.go_to_path(&[0, 1, 99]);
    assert_eq!(game.selected_path(), vec![0, 1]);
}

#[test]
fn start_tag_path_is_used_when_valid_and_ignored_when_damaged() {
    let mut valid = game_of("[Start \"[0,1]\"]\n\n1. e4 e5 (1... c5) *");
    valid.go_to_end();
    assert_eq!(valid.selected_path(), vec![0, 0]);
    valid.go_to_start();
    assert_eq!(valid.selected_path(), vec![0, 1]);
    let mut invalid = game_of("[Start \"bad\"]\n\n1. e4 *");
    invalid.go_to_end();
    invalid.go_to_start();
    assert_eq!(invalid.selected(), invalid.tree().root());
    let mut no_start = game_of("1. e4 e5 *");
    no_start.go_to_end();
    no_start.go_to_start();
    assert_eq!(no_start.selected(), no_start.tree().root());
}

#[test]
fn promote_make_main_comment_glyph_and_shapes_edit_the_tree() {
    let mut game = game_of("1. e4 e5 (1... c5 2. Nf3) 2. Nf3 *");
    let c5 = node_named(&game, "c5");
    assert!(game.promote(c5).unwrap().changed);
    game.make_main(c5).unwrap();
    let e4 = node_named(&game, "e4");
    assert_eq!(game.tree().children(e4).unwrap()[0], c5);
    let e5 = node_named(&game, "e5");
    game.set_comment(e5, "note").unwrap();
    assert!(game.tree().node(e5).unwrap().comments()[0].contains("note"));
    game.toggle_glyph(e5, Glyph(1)).unwrap();
    assert_eq!(game.tree().node(e5).unwrap().glyphs(), &[Glyph(1)]);
    game.toggle_glyph(e5, Glyph(1)).unwrap();
    assert!(game.tree().node(e5).unwrap().glyphs().is_empty());
    let shape = Shape {
        from: square("e4"),
        to: Some(square("e5")),
        brush: ShapeBrush::Green,
    };
    game.set_shapes(e5, vec![shape]).unwrap();
    assert!(
        game.tree()
            .node(e5)
            .unwrap()
            .comments()
            .iter()
            .any(|c| c.contains("[%cal"))
    );
}

#[test]
fn tags_result_and_delete_edit_the_rest_of_the_game() {
    let mut game = game_of("1. e4 e5 (1... c5 2. Nf3) 2. Nf3 *");
    game.set_tag("White", "Alice").unwrap();
    assert!(
        game.tree()
            .tags()
            .iter()
            .any(|t| t.name == "White" && t.value == "Alice")
    );
    game.remove_tag("White").unwrap();
    assert!(!game.tree().tags().iter().any(|t| t.name == "White"));
    game.set_outcome(Outcome::BlackWins).unwrap();
    assert_eq!(game.tree().outcome(), Outcome::BlackWins);
    let deleted = node_named(&game, "Nf3");
    game.delete(deleted).unwrap();
    assert!(game.tree().node(deleted).is_none());
}

#[test]
fn failed_edit_and_invalid_tag_are_typed_errors() {
    let mut game = game_of("1. e4 *");
    let revision = game.revision();
    let detached = detached_id();
    assert!(matches!(
        game.promote(detached),
        Err(EditGameError::Edit(_))
    ));
    assert!(matches!(
        game.set_tag("Bad Name", "x"),
        Err(EditGameError::Edit(_))
    ));
    assert!(matches!(
        game.replace_start_fen("bad"),
        Err(EditGameError::FenProblem(_))
    ));
    assert_eq!(game.revision(), revision);
    game.apply(Edit::SetOutcome(Outcome::Draw)).unwrap();
    assert_eq!(game.tree().outcome(), Outcome::Draw);
}

#[test]
fn board_setup_edits_pieces_and_formats_fen() {
    let mut setup = BoardSetup::default();
    assert_eq!(setup.fen(), StartPosition::standard().fen());
    assert_eq!(
        setup.piece_at(square("e1")),
        Some(Piece {
            color: Color::White,
            role: Role::King
        })
    );
    setup.set_piece(
        square("e4"),
        Some(Piece {
            color: Color::White,
            role: Role::Pawn,
        }),
    );
    assert!(setup.fen().starts_with("rnbqkbnr/pppppppp/8/8/4P3"));
    setup.set_piece(square("e4"), None);
    assert_eq!(setup.piece_at(square("e4")), None);
    assert_eq!(BoardSetup::from_fen(&setup.fen()).unwrap(), setup);
}

#[test]
fn board_setup_edits_turn_rights_en_passant_and_clocks() {
    let mut setup = BoardSetup::default();
    setup.set_turn(Color::Black);
    setup.set_castling_rights(Bitboard::EMPTY);
    setup.set_ep_square(Some(square("e6")));
    setup.set_halfmoves(4);
    setup.set_fullmoves(12);
    assert_eq!(setup.turn(), Color::Black);
    assert_eq!(setup.castling_rights(), Bitboard::EMPTY);
    assert_eq!(setup.ep_square(), Some(square("e6")));
    assert_eq!(setup.halfmoves(), 4);
    assert_eq!(setup.fullmoves(), 12);
    assert!(setup.fen().contains(" b - e6 4 12"));
    setup.clear();
    assert_eq!(setup, BoardSetup::empty());
    assert_eq!(setup.fen(), "8/8/8/8/8/8/8/8 w - - 0 1");
}

#[test]
fn board_setup_zero_fullmove_formats_zero_and_fails_validation() {
    let mut setup = BoardSetup::new();
    setup.set_fullmoves(0);
    assert!(setup.fen().ends_with(" 0 0"));
    assert!(matches!(
        setup.validate(),
        Err(EditGameError::InvalidFullmove)
    ));
}

#[test]
fn board_setup_fen_error_maps_every_parse_problem() {
    let cases = [
        (ParseFenError::InvalidFen, FenProblem::InvalidFen),
        (ParseFenError::InvalidBoard, FenProblem::InvalidBoard),
        (ParseFenError::InvalidPocket, FenProblem::InvalidPocket),
        (ParseFenError::InvalidTurn, FenProblem::InvalidTurn),
        (ParseFenError::InvalidCastling, FenProblem::InvalidCastling),
        (
            ParseFenError::InvalidEpSquare,
            FenProblem::InvalidEnPassantSquare,
        ),
        (
            ParseFenError::InvalidRemainingChecks,
            FenProblem::InvalidRemainingChecks,
        ),
        (
            ParseFenError::InvalidHalfmoveClock,
            FenProblem::InvalidHalfmoveClock,
        ),
        (
            ParseFenError::InvalidFullmoves,
            FenProblem::InvalidFullmoves,
        ),
    ];
    for (error, expected) in cases {
        assert!(matches!(
            map_fen_error(&error),
            EditGameError::FenProblem(problem) if problem == expected
        ));
    }
    assert!(matches!(
        BoardSetup::from_fen("bad board"),
        Err(EditGameError::FenProblem(FenProblem::InvalidBoard))
    ));
}

#[test]
fn position_problem_mapping_names_every_shakmaty_reason() {
    let problems = map_problems(PositionErrorKinds::all());
    for expected in [
        PositionProblem::EmptyBoard,
        PositionProblem::MissingKing,
        PositionProblem::TooManyKings,
        PositionProblem::PawnsOnBackrank,
        PositionProblem::InvalidCastlingRights,
        PositionProblem::InvalidEnPassantSquare,
        PositionProblem::OppositeCheckInCheck,
        PositionProblem::ImpossibleCheck,
        PositionProblem::TooMuchMaterial,
        PositionProblem::Variant,
    ] {
        assert!(problems.contains(&expected));
    }
    assert!(map_problems(PositionErrorKinds::empty()).is_empty());
}

#[test]
fn board_setup_validation_reports_shakmaty_position_problems() {
    let empty = BoardSetup::empty();
    assert!(matches!(
        empty.validate(),
        Err(EditGameError::IllegalPosition(_))
    ));
    let missing = BoardSetup::from_fen("8/8/8/8/8/8/8/4K3 w - - 0 1").unwrap();
    assert!(matches!(
        missing.validate(),
        Err(EditGameError::IllegalPosition(_))
    ));
    let mut bad_ep = BoardSetup::from_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1").unwrap();
    bad_ep.set_ep_square(Some(square("e6")));
    assert!(matches!(
        bad_ep.validate(),
        Err(EditGameError::IllegalPosition(_))
    ));
    let mut lossy = BoardSetup::new();
    lossy.set_castling_rights(Bitboard::from_square(square("e4")));
    assert!(lossy.fen().contains(" w "));
    assert!(matches!(
        lossy.validate(),
        Err(EditGameError::IllegalPosition(_))
    ));
}

#[test]
fn a_valid_custom_position_builds_a_start() {
    let mut pawn = BoardSetup::from_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1").unwrap();
    pawn.set_piece(
        square("e2"),
        Some(Piece {
            color: Color::White,
            role: Role::Pawn,
        }),
    );
    let start = pawn.validate().unwrap();
    assert!(start.fen().contains("4P3"));
}

#[test]
fn replacing_the_start_position_clears_moves_and_updates_tags() {
    let mut game = game_of("[White \"A\"]\n\n1. e4 e5 *");
    assert_eq!(game.start_setup().unwrap(), BoardSetup::new());
    let applied = game
        .replace_start_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1")
        .unwrap();
    assert!(applied.changed);
    assert_eq!(game.tree().main_line().count(), 1);
    assert!(game.tree().tags().iter().any(|tag| tag.name == "FEN"));
    assert_eq!(game.tree().tags()[0].name, "White");
}

#[test]
fn replacing_start_with_standard_removes_start_tags_and_refuses_illegal_board() {
    let mut game = game_of("1. e4 *");
    let mut custom = BoardSetup::from_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1").unwrap();
    custom.set_turn(Color::Black);
    game.replace_start(&custom).unwrap();
    assert!(game.tree().start().fen().contains(" b "));
    let mut standard = BoardSetup::new();
    game.replace_start(&standard).unwrap();
    assert!(game.tree().start().is_standard());
    assert!(!game.tree().tags().iter().any(|tag| tag.name == "FEN"));
    standard.set_piece(square("e1"), None);
    assert!(game.replace_start(&standard).is_err());
    assert_eq!(
        game.start_setup().unwrap().piece_at(square("e1")),
        Some(Piece {
            color: Color::White,
            role: Role::King
        })
    );
}

#[test]
fn notation_lists_moves_comments_glyphs_variations_result_and_unread() {
    let game = game_of(
        "{root} 1. e4 {after e4} $1 e5 (1... c5 {sic} 2. Nf3 (2. d4 exd4) 2... Nc6) 2. Nf3 Xx5 1-0",
    );
    let items = game.notation();
    assert!(items.iter().any(
        |item| matches!(item, NotationItem::Comment { depth: 0, text, .. } if text == "root")
    ));
    assert!(
        matches!(items.first(), Some(NotationItem::Comment { node, .. }) if *node == game.tree().root())
    );
    assert!(items.iter().any(|item| matches!(item, NotationItem::Move { san, glyphs, number: 1, side: Color::White, .. } if san == "e4" && glyphs == &vec![Glyph(1)])));
    assert!(
        items
            .iter()
            .any(|item| matches!(item, NotationItem::Comment { text, .. } if text == "after e4"))
    );
}

#[test]
fn notation_nests_variations_with_depth_and_ends_with_result_and_unread() {
    let game = game_of(
        "{root} 1. e4 {after e4} $1 e5 (1... c5 {sic} 2. Nf3 (2. d4 exd4) 2... Nc6) 2. Nf3 Xx5 1-0",
    );
    let items = game.notation();
    assert!(items.iter().any(
        |item| matches!(item, NotationItem::Move { san, side: Color::Black, .. } if san == "c5")
    ));
    assert!(
        items
            .iter()
            .any(|item| matches!(item, NotationItem::VariationStart { depth: 1, .. }))
    );
    assert!(
        items
            .iter()
            .any(|item| matches!(item, NotationItem::VariationStart { depth: 2, .. }))
    );
    assert!(
        items
            .iter()
            .any(|item| matches!(item, NotationItem::VariationEnd { depth: 2 }))
    );
    assert!(
        items
            .iter()
            .any(|item| matches!(item, NotationItem::Unread { text, .. } if text.contains("Xx5")))
    );
    assert_eq!(
        items.last(),
        Some(&NotationItem::Result(Outcome::WhiteWins))
    );
}

#[test]
fn notation_items_keep_move_numbers_for_black_and_null_moves() {
    let mut game = EditedGame::new();
    game.play_move(mv(&game, "e4"), PlayChoice::NewVariation)
        .unwrap();
    game.play_step(Step::Null, PlayChoice::NewVariation)
        .unwrap();
    let items = game.notation();
    let moves: Vec<&NotationItem> = items
        .iter()
        .filter(|item| matches!(item, NotationItem::Move { .. }))
        .collect();
    assert_eq!(moves.len(), 2);
    assert!(
        matches!(moves[0], NotationItem::Move { number: 1, side: Color::White, san, .. } if san == "e4")
    );
    assert!(
        matches!(moves[1], NotationItem::Move { number: 1, side: Color::Black, san, .. } if san == "--")
    );
}

#[test]
fn notation_is_cached_per_revision_and_survives_a_poisoned_lock() {
    let mut game = game_of("1. e4 e5 *");
    let first = game.notation();
    let second = game.notation();
    assert!(std::sync::Arc::ptr_eq(&first, &second));
    let e4 = node_named(&game, "e4");
    game.go_to(e4);
    let selected = game.notation();
    assert!(std::sync::Arc::ptr_eq(&first, &selected));
    game.set_comment(e4, "note").unwrap();
    let edited = game.notation();
    assert!(!std::sync::Arc::ptr_eq(&first, &edited));
    game.undo();
    let undone = game.notation();
    assert!(!std::sync::Arc::ptr_eq(&edited, &undone));
    let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = game.notation.lock().unwrap();
        panic!("poison");
    }));
    assert!(poisoned.is_err());
    assert!(!game.notation().is_empty());
}

#[test]
fn notation_of_fifty_thousand_nodes_is_built_in_one_pass() {
    let start = StartPosition::standard();
    let mut tree = GameTree::new(start.clone());
    let mut position = start.position().clone();
    let names = ["Nf3", "Nf6", "Ng1", "Ng8"];
    let mut moves = Vec::new();
    for name in names {
        let mv = San::from_ascii(name.as_bytes())
            .unwrap()
            .to_move(&position)
            .unwrap();
        moves.push(mv);
        position = position.clone().play(mv).unwrap();
    }
    let mut parent = tree.root();
    for index in 0..50_000_usize {
        let chosen = moves[index % moves.len()];
        parent = tree.add_step(parent, Step::Move(chosen)).unwrap();
    }
    let mut game = EditedGame::from_tree(tree);
    game.go_to_path(&vec![0_usize; 50_000]);
    let items = game.notation();
    assert_eq!(
        items
            .iter()
            .filter(|item| matches!(item, NotationItem::Move { .. }))
            .count(),
        50_000
    );
    assert_eq!(items.last(), Some(&NotationItem::Result(Outcome::Unknown)));
    let cached = game.notation();
    assert!(std::sync::Arc::ptr_eq(&items, &cached));
}

#[test]
fn unsaved_restored_game_has_no_saved_revision() {
    let game = EditedGame::from_restored(parse_game("1. e4 *").tree, GameOrigin::New, true);
    assert_eq!(game.saved_revision(), None);
    assert!(game.is_unsaved());
    let clean = EditedGame::from_restored(parse_game("1. e4 *").tree, GameOrigin::New, false);
    assert_eq!(clean.saved_revision(), Some(Revision::from(0)));
    assert!(!clean.is_unsaved());
}

#[test]
fn play_line_adds_all_moves_in_one_undo_step_and_rejects_partial_lines() {
    let moves = san_line(&["e4", "e5", "Nf3"]);
    let mut game = EditedGame::new();
    let before = game.selected_path();
    let applied = game.play_line(&moves, PlayChoice::NewMainLine).unwrap();
    assert!(applied.changed);
    assert_eq!(game.tree().main_line().count(), 4);
    assert!(game.undo());
    assert_eq!(game.selected_path(), before);
    assert_eq!(game.tree().main_line().count(), 1);

    let mut invalid = EditedGame::new();
    let first = moves[0];
    assert!(
        invalid
            .play_line(&[first, first], PlayChoice::NewMainLine)
            .is_err()
    );
    assert_eq!(invalid.tree().main_line().count(), 1);
    assert_eq!(invalid.selected_path(), before);
}

#[test]
fn play_line_honours_variation_and_overwrite_choices() {
    let mut variation = game_of("1. e4 e5 *");
    variation.go_to(node_named(&variation, "e4"));
    let c5 = mv(&variation, "c5");
    variation
        .play_line(&[c5], PlayChoice::NewVariation)
        .unwrap();
    assert_eq!(
        variation
            .tree()
            .children(node_named(&variation, "e4"))
            .unwrap()
            .len(),
        2
    );
    let mut overwrite = game_of("1. e4 e5 *");
    overwrite.go_to(node_named(&overwrite, "e4"));
    let c5 = mv(&overwrite, "c5");
    overwrite.play_line(&[c5], PlayChoice::Overwrite).unwrap();
    assert_eq!(
        overwrite
            .tree()
            .children(node_named(&overwrite, "e4"))
            .unwrap()
            .len(),
        1
    );
    assert_eq!(overwrite.tree().main_line().count(), 3);
}

fn san_line(sans: &[&str]) -> Vec<shakmaty::Move> {
    let mut position = shakmaty::Chess::new();
    let mut moves = Vec::new();
    for san in sans {
        let mv = San::from_ascii(san.as_bytes())
            .unwrap()
            .to_move(&position)
            .unwrap();
        position = position.play(mv).unwrap();
        moves.push(mv);
    }
    moves
}

#[test]
fn play_choices_are_single_undo_steps() {
    let mut game = game_of("1. e4 e5 *");
    let e4 = node_named(&game, "e4");
    game.go_to(e4);
    let c5 = mv(&game, "c5");
    let before = game.tree().clone();
    game.play_move(c5, PlayChoice::NewMainLine).unwrap();
    assert_eq!(game.tree().children(e4).unwrap()[0], game.selected());
    assert!(game.undo());
    assert_eq!(game.tree(), &before);

    let mut overwrite = game_of("1. e4 e5 2. Nf3 *");
    overwrite.go_to(node_named(&overwrite, "e4"));
    let before = overwrite.tree().clone();
    let c5 = mv(&overwrite, "c5");
    overwrite.play_move(c5, PlayChoice::Overwrite).unwrap();
    assert_eq!(
        overwrite
            .tree()
            .children(node_named(&overwrite, "e4"))
            .unwrap()
            .len(),
        1
    );
    assert!(overwrite.undo());
    assert_eq!(overwrite.tree(), &before);
}

#[test]
fn chess960_start_setup_keeps_its_castling_mode() {
    let start = StartPosition::from_fen_with_mode(
        "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
        shakmaty::CastlingMode::Chess960,
    )
    .unwrap();
    let mut setup = BoardSetup::from_start(&start).unwrap();
    assert_eq!(setup.castling_mode(), shakmaty::CastlingMode::Chess960);
    let validated = setup.validate().unwrap();
    assert_eq!(validated.castling_mode(), shakmaty::CastlingMode::Chess960);
    let mut game = EditedGame::from_tree(parse_game("1. e4 *").tree);
    game.replace_start(&setup).unwrap();
    assert_eq!(
        game.tree().start().castling_mode(),
        shakmaty::CastlingMode::Chess960
    );
    setup.set_turn(shakmaty::Color::Black);
    assert_eq!(
        setup.validate().unwrap().castling_mode(),
        shakmaty::CastlingMode::Chess960
    );
    let from_fen = BoardSetup::from_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1").unwrap();
    assert_eq!(from_fen.castling_mode(), shakmaty::CastlingMode::Standard);
}

#[test]
fn pgn_is_cached_per_revision_and_survives_a_poisoned_lock() {
    let mut game = game_of("1. e4 *");
    let first = game.cached_pgn();
    let second = game.cached_pgn();
    assert!(std::sync::Arc::ptr_eq(&first, &second));
    assert_eq!(game.pgn(), first.as_str());
    game.set_comment(game.selected(), "note").unwrap();
    let changed = game.cached_pgn();
    assert!(!std::sync::Arc::ptr_eq(&first, &changed));
    let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = game.pgn_cache.lock().unwrap();
        panic!("poison");
    }));
    assert!(poisoned.is_err());
    assert!(game.cached_pgn().contains("note"));
}

#[test]
fn can_undo_and_can_redo_follow_the_editor() {
    let mut game = game_of("1. e4 *");
    assert!(!game.can_undo());
    assert!(!game.can_redo());
    let root = game.tree().root();
    let edit = Edit::SetComment {
        node: root,
        text: "first".to_owned(),
    };
    assert!(game.apply(edit).unwrap().changed);
    assert!(game.can_undo());
    assert!(!game.can_redo());
    assert!(game.undo());
    assert!(game.can_redo());
    assert!(game.redo());
    assert!(game.can_undo());
}

#[test]
fn noop_edits_do_not_create_undo_history() {
    let mut game = game_of("1. e4 *");
    let root = game.tree().root();
    let edit = Edit::SetComment {
        node: root,
        text: "first".to_owned(),
    };
    assert!(game.apply(edit.clone()).unwrap().changed);
    let revision = game.revision();
    assert!(!game.apply(edit).unwrap().changed);
    assert_eq!(game.revision(), revision);
    assert!(game.undo());
    assert!(!game.can_undo());
}

#[test]
fn applying_a_newer_saved_place_records_order_revision_and_clears_issue() {
    let mut game = EditedGame::from_tree(parse_game("1. e4 *").tree);
    game.set_file_issue(Some(crate::locate_game::TabIssue::FileMissing {
        path: std::path::PathBuf::from("gone.pgn"),
    }));
    let place = crate::locate_game::FilePlace {
        path: std::path::PathBuf::from("games.pgn"),
        index: 1,
        key: crate::locate_game::GameKey::of_text("1. e4 *"),
        stamp: FileStamp::new(3, Some(4), [5; 32]),
    };
    let order = crate::locate_game::WriteOrder::new(2);
    assert!(game.apply_saved_place(
        kingfisher_domain::edit_tree::Revision::from(1),
        place.clone(),
        order
    ));
    assert_eq!(game.saved_order(), Some(order));
    assert_eq!(
        game.saved_revision(),
        Some(kingfisher_domain::edit_tree::Revision::from(1))
    );
    assert_eq!(game.origin(), &crate::edit_game::GameOrigin::File(place));
    assert!(game.file_issue().is_none());
    assert!(!game.apply_saved_place(
        kingfisher_domain::edit_tree::Revision::from(2),
        crate::locate_game::FilePlace {
            path: std::path::PathBuf::from("games.pgn"),
            index: 1,
            key: crate::locate_game::GameKey::of_text("1. e4 *"),
            stamp: FileStamp::new(3, Some(4), [5; 32]),
        },
        order
    ));
}

#[test]
fn opening_follows_the_selected_line_transpositions_and_custom_starts() {
    let mut game = game_of("1. e4 e5 2. Nf3 Nc6 3. Bc4 *");
    assert_eq!(
        game.opening().map(|opening| (opening.eco, opening.name)),
        Some(("Extra", "Starting Position"))
    );
    game.go_to_path(&[0]);
    assert_eq!(
        game.opening().map(|opening| (opening.eco, opening.name)),
        Some(("B00", "King's Pawn Game"))
    );
    game.go_to_path(&[0, 0]);
    assert_eq!(
        game.opening().map(|opening| (opening.eco, opening.name)),
        Some(("C20", "King's Pawn Game"))
    );
    game.go_to_path(&[0, 0, 0, 0, 0]);
    assert_eq!(
        game.opening().map(|opening| (opening.eco, opening.name)),
        Some(("C50", "Italian Game"))
    );
    let mut transposed = game_of("1. Nf3 Nf6 2. Ng1 Ng8 3. e4 e5 4. Nf3 Nc6 5. Bc4 *");
    transposed.go_to_path(&[0; 9]);
    assert_eq!(
        transposed
            .opening()
            .map(|opening| (opening.eco, opening.name)),
        Some(("C50", "Italian Game"))
    );
    let mut custom = EditedGame::new();
    custom
        .replace_start_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1")
        .unwrap();
    assert_eq!(custom.opening(), None);
}

#[test]
fn opening_is_cached_by_selection_and_revision_and_survives_a_poisoned_lock() {
    let mut game = game_of("1. e4 *");
    assert_eq!(
        game.opening().map(|opening| opening.name),
        Some("Starting Position")
    );
    game.go_to_path(&[0]);
    assert_eq!(
        game.opening().map(|opening| opening.name),
        Some("King's Pawn Game")
    );
    game.replace_start_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1")
        .unwrap();
    assert_eq!(game.opening(), None);
    game.replace_start_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1")
        .unwrap();
    assert_eq!(
        game.opening().map(|opening| opening.name),
        Some("Starting Position")
    );
    let poisoned = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _guard = game.opening.lock().unwrap();
        panic!("poison");
    }));
    assert!(poisoned.is_err());
    assert!(game.opening().is_some());
}
