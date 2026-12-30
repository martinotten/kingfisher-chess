#![allow(
    clippy::too_many_lines,
    clippy::too_many_arguments,
    clippy::cognitive_complexity,
    clippy::field_reassign_with_default,
    clippy::redundant_clone,
    reason = "tests build fixtures and assert many cases in one place"
)]

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use shakmaty::{Board, Chess, Color, Move, Piece, Position, Role, Square};

use kingfisher_domain::game_tree::Step as MoveStep;

use super::*;

#[derive(Debug)]
struct PlayedGame {
    positions: Vec<Chess>,
    steps: Vec<MoveStep>,
}

fn matcher_result(condition: &BoardCondition, game: &PlayedGame) -> Option<u32> {
    let mut matcher = ConditionMatcher::new(condition);
    for (ply, position) in game.positions.iter().enumerate() {
        let next = game.steps.get(ply);
        if let Some(matched) = matcher.advance(position, next, ply as u32) {
            return Some(matched);
        }
        if matcher.should_prune(position) {
            return None;
        }
    }
    None
}

#[test]
fn names_fold_case_and_accents_and_keep_symbols_literal() {
    assert_eq!(normalize_search_text("MÜLLER"), "muller");
    assert_eq!(normalize_search_text("Carlsen, Magnus"), "carlsen, magnus");
    assert_eq!(search_terms("magnus carlsen"), ["magnus", "carlsen"]);
    assert_eq!(search_terms("A%_O'Brien"), ["a%_o'brien"]);
    assert_eq!(LATIN_ACCENTED.chars().count(), LATIN_PLAIN.chars().count());
    assert_eq!(normalize_search_text("Straße"), "strasse");
    assert_eq!(normalize_search_text("Østergaard"), "ostergaard");
    assert_eq!(normalize_search_text("Łódź"), "lodz");
    assert_eq!(normalize_search_text("Æsir œuf"), "aesir oeuf");
    assert_eq!(normalize_search_text("Άλφα"), "άλφα");
    assert_eq!(normalize_search_text("Ёлка"), "ёлка");
}

#[test]
fn fold_modes_classify_ascii_strip_and_full_text() {
    assert_eq!(fold_mode_for_text("Carlsen"), FoldMode::Ascii);
    assert_eq!(fold_mode_for_text("Müller"), FoldMode::Strip);
    assert_eq!(fold_mode_for_text("Straße"), FoldMode::Full);
    assert_eq!(fold_mode_for_text("中文"), FoldMode::Full);
    assert_eq!(fold_mode_for_text("a\u{0301}"), FoldMode::Strip);
    assert_eq!(fold_mode_for_text("\u{052F}"), FoldMode::Strip);
    assert_eq!(fold_mode_for_text("\u{0530}"), FoldMode::Full);
    assert_eq!(normalize_search_text("a\u{0301}"), "a");
}

#[test]
fn partial_dates_parse_wildcards_and_bounds() {
    let date = PartialDate::parse("2024.??.??").unwrap();
    assert_eq!(date.bounds(), (20_240_101, 20_241_231));
    assert_eq!(
        PartialDate::parse("????.??.??").unwrap().bounds(),
        (10_101, 99_991_231)
    );
    assert!(PartialDate::parse("2024.13.01").is_err());
    assert!(PartialDate::parse("bad").is_err());
    assert!(PartialDate::parse("").is_err());
    assert!(
        PartialDate {
            year: Some(2024),
            month: None,
            day: Some(2)
        }
        .validate()
        .is_err()
    );
}

#[test]
fn filter_validation_reports_each_bad_shape() {
    let mut filter = GameFilter::default();
    filter.min_plies = Some(4);
    filter.max_plies = Some(2);
    assert_eq!(
        validate_filter(&filter),
        Err(FilterError::InvalidLengthRange)
    );
    filter = GameFilter::default();
    filter.players.push(PlayerFilter::default());
    assert_eq!(
        validate_filter(&filter),
        Err(FilterError::EmptyPlayerFilter)
    );
    filter.players[0].name = Some("  ".into());
    assert_eq!(validate_filter(&filter), Err(FilterError::EmptyPlayerName));
    filter.players[0].name = Some("A".into());
    filter.players[0].rating = Some(RatingRange { min: 5, max: 1 });
    assert_eq!(
        validate_filter(&filter),
        Err(FilterError::InvalidRatingRange)
    );
    filter = GameFilter::default();
    filter.date_from = Some(PartialDate::parse("2024.06.01").unwrap());
    filter.date_to = Some(PartialDate::parse("2024.05.01").unwrap());
    assert_eq!(validate_filter(&filter), Err(FilterError::InvalidDateRange));
    filter = GameFilter::default();
    filter.event = Some(String::new());
    assert_eq!(validate_filter(&filter), Err(FilterError::EmptyPlayerName));
}

#[test]
fn every_filter_error_explains_itself() {
    let errors = [
        FilterError::InvalidRatingRange,
        FilterError::InvalidLengthRange,
        FilterError::EmptyPlayerFilter,
        FilterError::EmptyPlayerName,
        FilterError::InvalidDate("bad".into()),
        FilterError::InvalidDateRange,
        FilterError::ConflictingSquares,
        FilterError::EmptySteps,
        FilterError::EmptyStep,
        FilterError::DuplicateRule,
        FilterError::InvalidPosition("bad".into()),
    ];
    let needles = [
        "rating",
        "length",
        "player",
        "name",
        "date",
        "date range",
        "square",
        "steps",
        "step",
        "rule",
        "position",
    ];
    for (error, needle) in errors.iter().zip(needles) {
        assert!(error.to_string().contains(needle), "{error}");
    }
}

#[test]
fn condition_validation_rejects_conflicts_and_empty_steps() {
    let square = Square::A1;
    let pieces = BoardCondition::Pieces(PiecesCondition {
        occupied: vec![PieceOnSquare {
            square,
            piece: None,
        }],
        empty: vec![square],
    });
    assert_eq!(
        validate_condition(&pieces),
        Err(FilterError::ConflictingSquares)
    );
    let empty = BoardCondition::Steps {
        relation: StepRelation::Together,
        steps: Vec::new(),
    };
    assert_eq!(validate_condition(&empty), Err(FilterError::EmptySteps));
    let no_rules = BoardCondition::Steps {
        relation: StepRelation::Together,
        steps: vec![Step::default()],
    };
    assert_eq!(validate_condition(&no_rules), Err(FilterError::EmptyStep));
    let duplicate = BoardCondition::Steps {
        relation: StepRelation::Together,
        steps: vec![Step {
            rules: vec![
                BoardRule::SideToMove(Color::White),
                BoardRule::SideToMove(Color::Black),
            ],
        }],
    };
    assert_eq!(
        validate_condition(&duplicate),
        Err(FilterError::DuplicateRule)
    );
    let exact = BoardCondition::Exact(Chess::new());
    assert_eq!(validate_condition(&exact), Ok(()));
}

#[test]
fn condition_rules_match_positions_and_moves() {
    let game = played("1. e4 e5 2. Nf3 *");
    let after_e4 = game.positions[1].clone();
    let material = BoardCondition::Steps {
        relation: StepRelation::Together,
        steps: vec![Step {
            rules: vec![BoardRule::Material(Material {
                white: counts(&after_e4, Color::White),
                black: counts(&after_e4, Color::Black),
            })],
        }],
    };
    assert_eq!(matcher_result(&material, &game), Some(0));
    let side = BoardCondition::Steps {
        relation: StepRelation::Together,
        steps: vec![Step {
            rules: vec![BoardRule::SideToMove(Color::Black)],
        }],
    };
    assert_eq!(matcher_result(&side, &game), Some(1));
    let captured = BoardCondition::Steps {
        relation: StepRelation::Together,
        steps: vec![Step {
            rules: vec![BoardRule::PieceCaptured(CapturedPiece::Quiet)],
        }],
    };
    assert_eq!(matcher_result(&captured, &game), Some(0));
    let moved = BoardCondition::Steps {
        relation: StepRelation::Together,
        steps: vec![Step {
            rules: vec![BoardRule::PieceMoved(PiecePattern {
                color: Some(Color::White),
                role: Some(Role::Pawn),
            })],
        }],
    };
    assert_eq!(matcher_result(&moved, &game), Some(0));
    let pieces = BoardCondition::Pieces(PiecesCondition {
        occupied: vec![PieceOnSquare {
            square: Square::E4,
            piece: Some(Piece {
                color: Color::White,
                role: Role::Pawn,
            }),
        }],
        empty: vec![Square::E2],
    });
    assert_eq!(matcher_result(&pieces, &game), Some(1));
    let exact = BoardCondition::Exact(after_e4);
    assert_eq!(matcher_result(&exact, &game), Some(1));
    let played = BoardCondition::Steps {
        relation: StepRelation::Together,
        steps: vec![Step {
            rules: vec![BoardRule::MovePlayed(PlayedMove::Move(chess_move(
                &game, 1,
            )))],
        }],
    };
    assert_eq!(matcher_result(&played, &game), Some(1));
}

#[test]
fn ordered_and_consecutive_relations_use_completion_ply() {
    let game = played("1. e4 e5 2. Nf3 Nc6 3. Bb5 *");
    let white = Step {
        rules: vec![BoardRule::SideToMove(Color::White)],
    };
    let black = Step {
        rules: vec![BoardRule::SideToMove(Color::Black)],
    };
    let in_order = BoardCondition::Steps {
        relation: StepRelation::InOrder,
        steps: vec![white.clone(), white.clone(), white.clone()],
    };
    assert_eq!(matcher_result(&in_order, &game), Some(4));
    let consecutive = BoardCondition::Steps {
        relation: StepRelation::Consecutive,
        steps: vec![white.clone(), black.clone(), white.clone()],
    };
    assert_eq!(matcher_result(&consecutive, &game), Some(2));
    let gap_is_not_consecutive = BoardCondition::Steps {
        relation: StepRelation::Consecutive,
        steps: vec![white.clone(), white],
    };
    assert_eq!(matcher_result(&gap_is_not_consecutive, &game), None);
}

fn counts(position: &Chess, color: Color) -> PieceCounts {
    let board = position.board();
    let own = board.by_color(color);
    PieceCounts {
        queens: (own & board.queens()).count() as u8,
        rooks: (own & board.rooks()).count() as u8,
        bishops: (own & board.bishops()).count() as u8,
        knights: (own & board.knights()).count() as u8,
        pawns: (own & board.pawns()).count() as u8,
    }
}

fn chess_move(game: &PlayedGame, ply: usize) -> Move {
    match game.steps[ply] {
        MoveStep::Move(chess_move) => chess_move,
        MoveStep::Null => unreachable!(),
    }
}

fn played(pgn: &str) -> PlayedGame {
    let parsed = kingfisher_domain::parse_pgn::parse_game(pgn);
    let mut positions = Vec::new();
    let mut steps = Vec::new();
    let mut current = parsed.tree.root();
    positions.push(parsed.tree.start().position().clone());
    for id in parsed.tree.main_line().skip(1) {
        let node = parsed.tree.node(id).unwrap();
        let step = node.step().unwrap();
        steps.push(step);
        let mut position = positions.last().unwrap().clone();
        match step {
            MoveStep::Move(chess_move) => position.play_unchecked(chess_move),
            MoveStep::Null => position = position.swap_turn().unwrap(),
        }
        positions.push(position);
        current = id;
    }
    let _ = current;
    PlayedGame { positions, steps }
}

#[test]
fn seeded_random_conditions_match_the_slow_reference_on_random_games() {
    let mut rng = StdRng::seed_from_u64(0x51a7_c0de);
    for _ in 0..60 {
        let game = random_game(&mut rng);
        for _ in 0..12 {
            let condition = random_condition(&mut rng, &game);
            assert_eq!(
                matcher_result(&condition, &game),
                reference_match(&condition, &game),
                "condition {condition:?} game {game:?}"
            );
        }
    }
}

fn random_game(rng: &mut StdRng) -> PlayedGame {
    let mut position = Chess::new();
    let mut positions = vec![position.clone()];
    let mut steps: Vec<MoveStep> = Vec::new();
    let plies = rng.gen_range(1..14);
    for _ in 0..plies {
        let legal = position.legal_moves();
        if legal.is_empty() {
            break;
        }
        let mv = legal[rng.gen_range(0..legal.len())];
        position.play_unchecked(mv);
        steps.push(MoveStep::Move(mv));
        positions.push(position.clone());
    }
    PlayedGame { positions, steps }
}

fn random_condition(rng: &mut StdRng, game: &PlayedGame) -> BoardCondition {
    match rng.gen_range(0..3) {
        0 => {
            let ply = rng.gen_range(0..game.positions.len());
            BoardCondition::Exact(game.positions[ply].clone())
        }
        1 => BoardCondition::Pieces(random_pieces(rng)),
        _ => {
            let relation = match rng.gen_range(0..3) {
                0 => StepRelation::Together,
                1 => StepRelation::InOrder,
                _ => StepRelation::Consecutive,
            };
            let count = rng.gen_range(1..=3);
            let steps: Vec<Step> = (0..count).map(|_| random_step(rng, game)).collect();
            BoardCondition::Steps { relation, steps }
        }
    }
}

fn random_pieces(rng: &mut StdRng) -> PiecesCondition {
    let mut occupied = Vec::new();
    let mut empty = Vec::new();
    for _ in 0..rng.gen_range(0..3) {
        let square = random_square(rng);
        if empty.contains(&square)
            || occupied
                .iter()
                .any(|item: &PieceOnSquare| item.square == square)
        {
            continue;
        }
        occupied.push(PieceOnSquare {
            square,
            piece: random_piece(rng),
        });
    }
    for _ in 0..rng.gen_range(0..2) {
        let square = random_square(rng);
        if !occupied.iter().any(|item| item.square == square) && !empty.contains(&square) {
            empty.push(square);
        }
    }
    PiecesCondition { occupied, empty }
}

fn random_step(rng: &mut StdRng, game: &PlayedGame) -> Step {
    let kinds = rng.gen_range(1..=3);
    let mut rules: Vec<BoardRule> = Vec::new();
    for _ in 0..kinds {
        let rule = random_rule(rng, game);
        if !rules
            .iter()
            .any(|old| std::mem::discriminant(old) == std::mem::discriminant(&rule))
        {
            rules.push(rule);
        }
    }
    Step { rules }
}

fn random_rule(rng: &mut StdRng, game: &PlayedGame) -> BoardRule {
    match rng.gen_range(0..7) {
        0 => {
            let position = &game.positions[rng.gen_range(0..game.positions.len())];
            BoardRule::Material(Material {
                white: counts(position, Color::White),
                black: counts(position, Color::Black),
            })
        }
        1 => BoardRule::MaterialDifference(random_difference(rng)),
        2 => BoardRule::Pieces(random_pieces(rng)),
        3 => {
            if rng.gen_bool(0.5) {
                BoardRule::SideToMove(random_color(rng))
            } else {
                BoardRule::MovePlayed(random_played_move(rng, game))
            }
        }
        4 => BoardRule::PieceMoved(random_pattern(rng)),
        5 => BoardRule::PieceCaptured(match rng.gen_range(0..3) {
            0 => CapturedPiece::Quiet,
            1 => CapturedPiece::Any,
            _ => CapturedPiece::Role(random_role(rng)),
        }),
        _ => BoardRule::SideToMove(random_color(rng)),
    }
}

fn random_difference(rng: &mut StdRng) -> MaterialDifference {
    MaterialDifference {
        queens: rng.gen_range(-2..=2),
        rooks: rng.gen_range(-2..=2),
        bishops: rng.gen_range(-2..=2),
        knights: rng.gen_range(-2..=2),
        pawns: rng.gen_range(-3..=3),
    }
}

fn random_piece(rng: &mut StdRng) -> Option<Piece> {
    if rng.gen_bool(0.35) {
        return None;
    }
    Some(Piece {
        color: random_color(rng),
        role: random_role(rng),
    })
}

fn random_color(rng: &mut StdRng) -> Color {
    if rng.gen_bool(0.5) {
        Color::White
    } else {
        Color::Black
    }
}

fn random_role(rng: &mut StdRng) -> Role {
    [
        Role::Pawn,
        Role::Knight,
        Role::Bishop,
        Role::Rook,
        Role::Queen,
        Role::King,
    ][rng.gen_range(0..6)]
}

fn random_square(rng: &mut StdRng) -> Square {
    Square::new(rng.gen_range(0..64))
}

fn random_pattern(rng: &mut StdRng) -> PiecePattern {
    PiecePattern {
        color: rng.gen_bool(0.5).then(|| random_color(rng)),
        role: rng.gen_bool(0.5).then(|| random_role(rng)),
    }
}

fn random_played_move(rng: &mut StdRng, game: &PlayedGame) -> PlayedMove {
    let Some(step) = game.steps.get(rng.gen_range(0..game.steps.len().max(1))) else {
        return PlayedMove::Null;
    };
    match step {
        MoveStep::Move(mv) => PlayedMove::Move(*mv),
        MoveStep::Null => PlayedMove::Null,
    }
}

fn reference_match(condition: &BoardCondition, game: &PlayedGame) -> Option<u32> {
    match condition {
        BoardCondition::Exact(target) => first_ply(game, |position, _| position == target),
        BoardCondition::Pieces(pieces) => first_ply(game, |position, _| {
            reference_pieces(pieces, position.board())
        }),
        BoardCondition::Steps { relation, steps } => reference_steps(*relation, steps, game),
    }
}

fn reference_steps(relation: StepRelation, steps: &[Step], game: &PlayedGame) -> Option<u32> {
    match relation {
        StepRelation::Together => first_ply(game, |position, next| {
            steps
                .iter()
                .all(|step| reference_step(step, position, next))
        }),
        StepRelation::InOrder => reference_in_order(steps, game),
        StepRelation::Consecutive => reference_consecutive(steps, game),
    }
}

fn reference_in_order(steps: &[Step], game: &PlayedGame) -> Option<u32> {
    let mut best: Option<u32> = None;
    let mut chosen = Vec::new();
    walk_order(steps, game, 0, 0, &mut chosen, &mut best);
    best
}

fn walk_order(
    steps: &[Step],
    game: &PlayedGame,
    step_index: usize,
    start: usize,
    chosen: &mut Vec<usize>,
    best: &mut Option<u32>,
) {
    if step_index == steps.len() {
        if let Some(last) = chosen.last() {
            let last = *last as u32;
            *best = Some(best.map_or(last, |old| old.min(last)));
        }
        return;
    }
    for ply in start..game.positions.len() {
        let next = game.steps.get(ply);
        if reference_step(&steps[step_index], &game.positions[ply], next) {
            chosen.push(ply);
            walk_order(steps, game, step_index + 1, ply + 1, chosen, best);
            chosen.pop();
        }
    }
}

fn reference_consecutive(steps: &[Step], game: &PlayedGame) -> Option<u32> {
    if steps.len() > game.positions.len() {
        return None;
    }
    for start in 0..=game.positions.len() - steps.len() {
        let matched = steps.iter().enumerate().all(|(offset, step)| {
            let ply = start + offset;
            reference_step(step, &game.positions[ply], game.steps.get(ply))
        });
        if matched {
            return Some((start + steps.len() - 1) as u32);
        }
    }
    None
}

fn first_ply(
    game: &PlayedGame,
    mut predicate: impl FnMut(&Chess, Option<&MoveStep>) -> bool,
) -> Option<u32> {
    for (ply, position) in game.positions.iter().enumerate() {
        if predicate(position, game.steps.get(ply)) {
            return Some(ply as u32);
        }
    }
    None
}

fn reference_step(step: &Step, position: &Chess, next: Option<&MoveStep>) -> bool {
    step.rules
        .iter()
        .all(|rule| reference_rule(rule, position, next))
}

fn reference_rule(rule: &BoardRule, position: &Chess, next: Option<&MoveStep>) -> bool {
    let board = position.board();
    match rule {
        BoardRule::Material(material) => {
            reference_counts(board, Color::White) == material.white
                && reference_counts(board, Color::Black) == material.black
        }
        BoardRule::MaterialDifference(diff) => {
            let white = reference_counts(board, Color::White);
            let black = reference_counts(board, Color::Black);
            i16::from(white.queens) - i16::from(black.queens) == i16::from(diff.queens)
                && i16::from(white.rooks) - i16::from(black.rooks) == i16::from(diff.rooks)
                && i16::from(white.bishops) - i16::from(black.bishops) == i16::from(diff.bishops)
                && i16::from(white.knights) - i16::from(black.knights) == i16::from(diff.knights)
                && i16::from(white.pawns) - i16::from(black.pawns) == i16::from(diff.pawns)
        }
        BoardRule::Pieces(pieces) => reference_pieces(pieces, board),
        BoardRule::MovePlayed(played) => reference_move(played, next),
        BoardRule::PieceMoved(pattern) => next.is_some_and(|step| match step {
            MoveStep::Move(mv) => {
                pattern.color.is_none_or(|c| c == position.turn())
                    && pattern.role.is_none_or(|r| r == mv.role())
            }
            MoveStep::Null => false,
        }),
        BoardRule::PieceCaptured(captured) => next.is_some_and(|step| match step {
            MoveStep::Move(mv) => match captured {
                CapturedPiece::Quiet => mv.capture().is_none(),
                CapturedPiece::Any => mv.capture().is_some(),
                CapturedPiece::Role(role) => mv.capture() == Some(*role),
            },
            MoveStep::Null => false,
        }),
        BoardRule::SideToMove(color) => position.turn() == *color,
    }
}

fn reference_move(played: &PlayedMove, next: Option<&MoveStep>) -> bool {
    matches!((played, next), (PlayedMove::Move(a), Some(MoveStep::Move(b))) if *a == *b)
        || matches!((played, next), (PlayedMove::Null, Some(MoveStep::Null)))
}

fn reference_pieces(pieces: &PiecesCondition, board: &Board) -> bool {
    pieces.occupied.iter().all(|item| match item.piece {
        Some(piece) => board.piece_at(item.square) == Some(piece),
        None => board.piece_at(item.square).is_some(),
    }) && pieces
        .empty
        .iter()
        .all(|square| board.piece_at(*square).is_none())
}

fn reference_counts(board: &Board, color: Color) -> PieceCounts {
    let mut counts = PieceCounts::default();
    board.occupied().for_each(|square| {
        if let Some(piece) = board.piece_at(square)
            && piece.color == color
        {
            match piece.role {
                Role::Queen => counts.queens += 1,
                Role::Rook => counts.rooks += 1,
                Role::Bishop => counts.bishops += 1,
                Role::Knight => counts.knights += 1,
                Role::Pawn => counts.pawns += 1,
                Role::King => {}
            }
        }
    });
    counts
}
