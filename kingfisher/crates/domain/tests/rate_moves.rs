//! Win chance, accuracy, move quality, game phases and chart series.

use kingfisher_domain::rate_moves::{
    Accuracy, Centipawns, ChartMode, Eval, GamePhase, GamePhases, GameRating, INITIAL_EVAL,
    MoveContext, MoveQuality, PlotValue, RankedMove, RatedMove, TerminalKind, annotation_for_glyph,
    annotation_for_nag, annotations_from_nags, build_chart_series, calculate_accuracy,
    calculate_centipawn_loss, calculate_win_chance, count_majors_and_minors, detect_game_phases,
    gradient_offset, harmonic_mean, has_sparse_backrank, judge_move, mean, measure_mixedness,
    mixedness_region_score, normalize_score, rate_game, rate_move,
};
use proptest::prelude::*;
use shakmaty::{CastlingMode, Chess, Color, PositionError, fen::Fen};

fn score(value: f64) -> Eval {
    Eval::Centipawns(Centipawns(value))
}

fn parse_board(fen: &str) -> Result<Chess, ()> {
    let parsed: Fen = fen.parse().map_err(|_| ())?;
    parsed
        .as_setup()
        .clone()
        .position::<Chess>(CastlingMode::Standard)
        .or_else(PositionError::ignore_impossible_check)
        .or_else(PositionError::ignore_too_much_material)
        .map_err(|_| ())
}

fn parse_all(fens: &[&str]) -> Result<Vec<Chess>, ()> {
    fens.iter().map(|fen| parse_board(fen)).collect()
}

fn candidate(score_value: f64, san: &'static str) -> RankedMove<'static> {
    RankedMove {
        score: score(score_value),
        san: Some(san),
    }
}

fn empty_context(previous: Option<Eval>, current: Eval, mover: Color) -> MoveContext<'static> {
    MoveContext {
        two_moves_ago: None,
        previous,
        current,
        mover,
        previous_best: &[],
        sacrifice: false,
        played_san: None,
    }
}

#[test]
fn win_chance_matches_the_logistic_curve() {
    assert_eq!(calculate_win_chance(Centipawns(0.0)).value(), 50.0);
    assert!((calculate_win_chance(Centipawns(100.0)).value() - 59.1).abs() < 0.01);
    assert!((calculate_win_chance(Centipawns(-500.0)).value() - 13.69).abs() < 0.01);
    assert_eq!(
        calculate_win_chance(Centipawns(f64::INFINITY)).value(),
        100.0
    );
    assert_eq!(
        calculate_win_chance(Centipawns(f64::NEG_INFINITY)).value(),
        0.0
    );
    assert!(calculate_win_chance(Centipawns(f64::NAN)).value().is_nan());
}

#[test]
fn accuracy_and_centipawn_loss_match_the_formulas() {
    assert_eq!(
        calculate_accuracy(score(0.0), score(0.0), Color::White).value(),
        100.0
    );
    assert!(
        (calculate_accuracy(score(0.0), score(-500.0), Color::White).value() - 19.07).abs() < 0.01
    );
    assert_eq!(
        calculate_centipawn_loss(score(0.0), score(50.0), Color::Black),
        Centipawns(50.0)
    );
    assert_eq!(
        calculate_centipawn_loss(Eval::Mate(-1), score(0.0), Color::Black),
        Centipawns(1_000.0)
    );
    let rating = rate_move(score(0.0), score(-500.0), Color::White);
    assert_eq!(rating.centipawn_loss, Centipawns(500.0));
    assert!(rating.accuracy.value() > 0.0 && rating.accuracy.value() <= 100.0);
}

#[test]
fn normalize_score_clamps_mates_and_preserves_nan() {
    assert_eq!(
        normalize_score(Eval::Mate(0), Color::White),
        Centipawns(0.0)
    );
    assert_eq!(
        normalize_score(Eval::Mate(3), Color::White),
        Centipawns(1_000.0)
    );
    assert_eq!(
        normalize_score(Eval::Mate(-2), Color::White),
        Centipawns(-1_000.0)
    );
    assert_eq!(
        normalize_score(Eval::Mate(3), Color::Black),
        Centipawns(-1_000.0)
    );
    assert_eq!(
        normalize_score(score(2_500.0), Color::White),
        Centipawns(1_000.0)
    );
    assert_eq!(
        normalize_score(score(-2_500.0), Color::Black),
        Centipawns(1_000.0)
    );
    assert!(
        normalize_score(score(f64::NAN), Color::White)
            .value()
            .is_nan()
    );
}

#[test]
fn unusual_moves_are_graded_as_blunder_mistake_or_dubious() {
    for (value, mover, expected) in [
        (-500.0, Color::White, Some(MoveQuality::Blunder)),
        (500.0, Color::Black, Some(MoveQuality::Blunder)),
        (-200.0, Color::White, Some(MoveQuality::Mistake)),
        (200.0, Color::Black, Some(MoveQuality::Mistake)),
        (-100.0, Color::White, Some(MoveQuality::Dubious)),
        (100.0, Color::Black, Some(MoveQuality::Dubious)),
        (-50.0, Color::White, None),
        (50.0, Color::Black, None),
    ] {
        let context = empty_context(None, score(value), mover);
        assert_eq!(judge_move(&context), expected, "{value}");
    }
}

#[test]
fn a_sacrifice_best_move_is_brilliant_and_a_swing_is_good() {
    let best = [candidate(500.0, "Rxh7"), candidate(0.0, "Nf3")];
    let mut context = MoveContext {
        two_moves_ago: Some(score(100.0)),
        previous: Some(score(100.0)),
        current: score(500.0),
        mover: Color::White,
        previous_best: &best,
        sacrifice: true,
        played_san: Some("Rxh7"),
    };
    assert_eq!(judge_move(&context), Some(MoveQuality::Brilliant));
    context.sacrifice = false;
    assert_eq!(judge_move(&context), Some(MoveQuality::Good));
}

#[test]
fn a_sacrifice_that_is_not_best_is_interesting() {
    let best = [candidate(500.0, "Rxh7"), candidate(0.0, "Nf3")];
    let context = MoveContext {
        two_moves_ago: Some(score(100.0)),
        previous: Some(score(100.0)),
        current: score(100.0),
        mover: Color::White,
        previous_best: &best,
        sacrifice: true,
        played_san: Some("Qh5"),
    };
    assert_eq!(judge_move(&context), Some(MoveQuality::Interesting));
}

#[test]
fn no_praise_without_two_best_moves_or_a_real_swing() {
    let single = [candidate(500.0, "Rxh7")];
    let context = MoveContext {
        two_moves_ago: None,
        previous: None,
        current: score(500.0),
        mover: Color::White,
        previous_best: &single,
        sacrifice: true,
        played_san: Some("Rxh7"),
    };
    assert_eq!(judge_move(&context), None);
    let equal = [candidate(0.0, "Rxh7"), candidate(0.0, "Nf3")];
    let gate = MoveContext {
        two_moves_ago: Some(score(500.0)),
        previous: Some(score(500.0)),
        current: score(500.0),
        mover: Color::White,
        previous_best: &equal,
        sacrifice: true,
        played_san: Some("Rxh7"),
    };
    assert_eq!(judge_move(&gate), Some(MoveQuality::Interesting));
}

#[test]
fn praise_needs_a_better_fallback_and_a_real_swing() {
    let best = [candidate(100.0, "Rxh7"), candidate(-500.0, "Nf3")];
    let context = MoveContext {
        two_moves_ago: Some(score(100.0)),
        previous: Some(score(100.0)),
        current: score(100.0),
        mover: Color::White,
        previous_best: &best,
        sacrifice: false,
        played_san: Some("Rxh7"),
    };
    assert_eq!(judge_move(&context), None);
    let zero = [candidate(0.0, "a"), candidate(0.0, "b")];
    let boundary = MoveContext {
        two_moves_ago: Some(score(-200.0)),
        previous: Some(score(-200.0)),
        current: score(-200.0),
        mover: Color::White,
        previous_best: &zero,
        sacrifice: true,
        played_san: Some("a"),
    };
    assert_eq!(judge_move(&boundary), None);
}

#[test]
fn black_best_move_is_measured_against_the_zero_fallback() {
    let best = [candidate(-500.0, "Rxh7"), candidate(0.0, "Nf3")];
    let context = MoveContext {
        two_moves_ago: None,
        previous: Some(score(-500.0)),
        current: score(-500.0),
        mover: Color::Black,
        previous_best: &best,
        sacrifice: false,
        played_san: Some("Rxh7"),
    };
    assert_eq!(judge_move(&context), Some(MoveQuality::Good));
}

#[test]
fn qualities_map_to_glyphs_nags_names_and_indices() {
    for (quality, glyph, nag, name, index) in [
        (MoveQuality::Brilliant, "!!", 3, "Brilliant", 0),
        (MoveQuality::Good, "!", 1, "Good", 1),
        (MoveQuality::Interesting, "!?", 5, "Interesting", 2),
        (MoveQuality::Dubious, "?!", 6, "Dubious", 3),
        (MoveQuality::Mistake, "?", 2, "Mistake", 4),
        (MoveQuality::Blunder, "??", 4, "Blunder", 5),
    ] {
        assert_eq!(quality.glyph(), glyph);
        assert_eq!(quality.nag(), nag);
        assert_eq!(quality.name(), name);
        assert_eq!(quality.index(), index);
        assert_eq!(MoveQuality::from_glyph(glyph), Some(quality));
        assert_eq!(MoveQuality::BASIC[index], quality);
    }
    assert_eq!(MoveQuality::from_glyph("N"), None);
}

#[test]
fn annotations_map_all_known_nags_and_sort_by_canonical_nag() {
    let cases = [
        (1, "!", 1),
        (2, "?", 2),
        (3, "!!", 3),
        (4, "??", 4),
        (5, "!?", 5),
        (6, "?!", 6),
        (7, "□", 7),
        (9, "⊗", 9),
        (10, "=", 10),
        (13, "∞", 13),
        (14, "⩲", 14),
        (15, "⩱", 15),
        (16, "±", 16),
        (17, "∓", 17),
        (18, "+-", 18),
        (19, "-+", 19),
        (22, "⨀", 22),
        (23, "⨀", 22),
        (32, "↑↑", 32),
        (33, "↑↑", 32),
        (36, "↑", 36),
        (37, "↑", 36),
        (40, "→", 40),
        (41, "→", 40),
        (44, "=∞", 44),
        (45, "=∞", 44),
        (132, "⇆", 132),
        (133, "⇆", 132),
        (138, "⊕", 138),
        (139, "⊕", 138),
        (140, "∆", 140),
        (146, "N", 146),
    ];
    for (nag, glyph, canonical) in cases {
        let annotation = annotation_for_nag(nag).unwrap();
        assert_eq!(annotation.glyph, glyph, "nag {nag}");
        assert_eq!(annotation.nag, canonical, "nag {nag}");
    }
    assert_eq!(annotation_for_nag(0), None);
    assert_eq!(annotation_for_nag(99), None);
    assert_eq!(annotation_for_glyph("").map(|item| item.nag), Some(0));
    assert_eq!(annotation_for_glyph("missing"), None);
    let sorted: Vec<&str> = annotations_from_nags(&[146, 3, 22, 23])
        .into_iter()
        .map(|annotation| annotation.glyph)
        .collect();
    assert_eq!(sorted, vec!["!!", "⨀", "⨀", "N"]);
    assert!(annotations_from_nags(&[99]).is_empty());
}

#[test]
fn mean_matches_semantics() {
    assert_eq!(mean(&[1.0, 2.0, 3.0, 4.0]), 2.5);
    assert_eq!(mean(&[7.0]), 7.0);
    assert!(mean(&[]).is_nan());
    assert!(mean(&[f64::NAN]).is_nan());
}

#[test]
fn harmonic_mean_matches_semantics() {
    assert!((harmonic_mean(&[1.0, 2.0, 4.0]) - 3.0 / 1.75).abs() < 1e-10);
    assert_eq!(harmonic_mean(&[2.0, 2.0]), 2.0);
    assert_eq!(harmonic_mean(&[0.0, 0.0]), 1.0);
    assert_eq!(harmonic_mean(&[0.0, 1.0]), 1.0);
    assert_eq!(harmonic_mean(&[-5.0, 0.0]), 1.0);
}

#[test]
fn harmonic_mean_treats_negative_values_as_one_and_keeps_nan() {
    assert_eq!(harmonic_mean(&[-5.0, 1.0]), 1.0);
    assert!(harmonic_mean(&[]).is_nan());
    assert!(harmonic_mean(&[f64::NAN]).is_nan());
}

#[test]
fn empty_game_returns_zero_rating_without_accuracy_cards() {
    let rating = rate_game(&[], INITIAL_EVAL);
    assert_eq!(rating, Default::default());
    assert!(!rating.shows_accuracy_cards());
    assert_eq!(INITIAL_EVAL, score(15.0));
}

#[test]
fn rating_counts_basic_qualities_by_side() {
    let white_nags = [3u8, 146, 99];
    let black_nags = [4u8];
    let moves = [
        RatedMove {
            nags: &white_nags,
            ..RatedMove::new("e4", Color::White, 1, None)
        },
        RatedMove {
            nags: &black_nags,
            ..RatedMove::new("e5", Color::Black, 1, None)
        },
        RatedMove::new("Nf3", Color::White, 2, None),
    ];
    let rating = rate_game(&moves, INITIAL_EVAL);
    assert_eq!(rating.white_qualities, [1, 0, 0, 0, 0, 0]);
    assert_eq!(rating.black_qualities, [0, 0, 0, 0, 0, 1]);
    assert_eq!(
        rating.quality_count(Color::White, MoveQuality::Brilliant),
        1
    );
    assert_eq!(rating.quality_count(Color::Black, MoveQuality::Blunder), 1);
    assert_eq!(rating.quality_count(Color::White, MoveQuality::Mistake), 0);
}

#[test]
fn rating_counts_every_basic_quality_in_its_own_slot() {
    let all_nags = [[3u8], [1u8], [5u8], [6u8], [2u8], [4u8]];
    let moves: Vec<RatedMove<'_>> = all_nags
        .iter()
        .enumerate()
        .map(|(index, nags)| RatedMove {
            nags,
            ..RatedMove::new("e4", Color::White, index as u32 + 1, None)
        })
        .collect();
    let rating = rate_game(&moves, INITIAL_EVAL);
    assert_eq!(rating.white_qualities, [1, 1, 1, 1, 1, 1]);
    for quality in MoveQuality::BASIC {
        assert_eq!(rating.quality_count(Color::White, quality), 1);
        assert_eq!(rating.quality_count(Color::Black, quality), 0);
    }
}

#[test]
fn accuracy_cards_need_scores_from_both_sides() {
    let moves = [
        RatedMove::new("e4", Color::White, 1, Some(score(20.0))),
        RatedMove::new("e5", Color::Black, 1, None),
    ];
    let rating = rate_game(&moves, INITIAL_EVAL);
    assert!(rating.white_accuracy.value() > 0.0);
    assert!(!rating.shows_accuracy_cards());
}

#[test]
fn accuracy_cards_are_hidden_when_either_side_has_zero_accuracy() {
    let white_zero = GameRating {
        white_accuracy: Accuracy::from_percent(0.0),
        black_accuracy: Accuracy::from_percent(50.0),
        ..GameRating::default()
    };
    assert!(!white_zero.shows_accuracy_cards());
    let black_zero = GameRating {
        white_accuracy: Accuracy::from_percent(50.0),
        black_accuracy: Accuracy::from_percent(0.0),
        ..GameRating::default()
    };
    assert!(!black_zero.shows_accuracy_cards());
    assert_eq!(Accuracy::from_percent(-10.0).value(), 0.0);
    assert_eq!(Accuracy::from_percent(150.0).value(), 100.0);
    assert!(Accuracy::from_percent(f64::NAN).value().is_nan());
}

#[test]
fn quality_thresholds_are_strictly_greater_than_the_boundary() {
    let twenty = empty_context(
        Some(score(0.0)),
        score(-230.113_919_411_637_9),
        Color::White,
    );
    assert_eq!(judge_move(&twenty), Some(MoveQuality::Mistake));
    let ten = empty_context(
        Some(score(0.0)),
        score(-110.118_495_010_473_54),
        Color::White,
    );
    assert_eq!(judge_move(&ten), Some(MoveQuality::Dubious));
    let five = empty_context(
        Some(score(-684.0)),
        score(-999.819_944_743_022_9),
        Color::White,
    );
    assert_eq!(judge_move(&five), None);
}

#[test]
fn praise_boundaries_are_strictly_greater_than_ten_and_five() {
    let fallback = candidate(-110.118_495_010_473_54, "Nf3");
    let best = [candidate(0.0, "Rxh7"), fallback];
    let context = MoveContext {
        two_moves_ago: Some(score(0.0)),
        previous: Some(score(0.0)),
        current: score(0.0),
        mover: Color::White,
        previous_best: &best,
        sacrifice: true,
        played_san: Some("Rxh7"),
    };
    assert_eq!(judge_move(&context), Some(MoveQuality::Interesting));
    let swing_fallback = candidate(-1_000.0, "Nf3");
    let swing_best = [candidate(-471.0, "Rxh7"), swing_fallback];
    let swing = MoveContext {
        two_moves_ago: Some(score(-596.603_278_029_300_8)),
        previous: Some(score(-471.0)),
        current: score(-471.0),
        mover: Color::White,
        previous_best: &swing_best,
        sacrifice: false,
        played_san: Some("Rxh7"),
    };
    assert_eq!(judge_move(&swing), None);
}

#[test]
fn rating_averages_centipawn_loss_and_accuracy_of_scored_moves() {
    let moves = [
        RatedMove::new("e4", Color::White, 1, Some(score(0.0))),
        RatedMove::new("e5", Color::Black, 1, Some(score(100.0))),
    ];
    let rating = rate_game(&moves, score(20.0));
    assert_eq!(rating.white_centipawn_loss, Centipawns(20.0));
    assert_eq!(rating.black_centipawn_loss, Centipawns(100.0));
    assert!(rating.white_accuracy.value() > 0.0);
    assert!(rating.black_accuracy.value() > 0.0);
    assert!(rating.shows_accuracy_cards());
}

#[test]
fn unscored_moves_are_skipped_while_keeping_the_previous_score() {
    let moves = [
        RatedMove::new("e4", Color::White, 1, Some(score(5.0))),
        RatedMove::new("e5", Color::Black, 1, Some(score(-20.0))),
        RatedMove::new("Nf3", Color::White, 2, None),
        RatedMove::new("Nc6", Color::Black, 2, Some(score(-10.0))),
    ];
    let rating = rate_game(&moves, score(15.0));
    assert_eq!(rating.white_centipawn_loss, Centipawns(10.0));
    assert_eq!(rating.black_centipawn_loss, Centipawns(5.0));
}

#[test]
fn hand_checked_game_fixture_matches_expected_numbers() {
    let white_nags = [3u8, 146];
    let black_nags = [6u8];
    let good_nag = [1u8];
    let moves = [
        RatedMove {
            nags: &white_nags,
            ..RatedMove::new("e4", Color::White, 1, Some(score(5.0)))
        },
        RatedMove {
            nags: &black_nags,
            ..RatedMove::new("e5", Color::Black, 1, Some(score(-20.0)))
        },
        RatedMove::new("Nf3", Color::White, 2, Some(score(-70.0))),
        RatedMove {
            nags: &good_nag,
            ..RatedMove::new("Nc6", Color::Black, 2, Some(score(-10.0)))
        },
    ];
    let rating = rate_game(&moves, score(15.0));
    assert_eq!(rating.white_centipawn_loss, Centipawns(30.0));
    assert_eq!(rating.black_centipawn_loss, Centipawns(30.0));
    assert!((rating.white_accuracy.value() - 89.079_803_796_778_83).abs() < 1e-9);
    assert!((rating.black_accuracy.value() - 88.313_823_307_313_06).abs() < 1e-9);
    assert_eq!(rating.white_qualities, [1, 0, 0, 0, 0, 0]);
    assert_eq!(rating.black_qualities, [0, 1, 0, 1, 0, 0]);
    assert!(rating.shows_accuracy_cards());
}

#[test]
fn game_with_moves_but_no_scores_yields_nan_rating() {
    let moves = [
        RatedMove::new("e4", Color::White, 1, None),
        RatedMove::new("e5", Color::Black, 1, None),
    ];
    let rating = rate_game(&moves, INITIAL_EVAL);
    assert!(rating.white_centipawn_loss.value().is_nan());
    assert!(rating.black_centipawn_loss.value().is_nan());
    assert!(rating.white_accuracy.value().is_nan());
    assert!(rating.black_accuracy.value().is_nan());
    assert!(!rating.shows_accuracy_cards());
}

#[test]
fn root_score_defaults_to_neutral_fifteen_centipawns() {
    let moves = [RatedMove::new("e4", Color::White, 1, Some(score(35.0)))];
    let rating = rate_game(&moves, INITIAL_EVAL);
    assert_eq!(rating.white_centipawn_loss, Centipawns(0.0));
}

#[test]
fn mate_zero_counts_for_the_mating_side_in_game_rating() {
    let white_mate =
        parse_board("r1bqkb1r/pppp1Qpp/2n2n2/4p3/2B1P3/8/PPPP1PPP/RN1QKBNR b KQkq - 0 4").unwrap();
    let moves = [
        RatedMove::new("e4", Color::White, 1, None),
        RatedMove::new("e5", Color::Black, 1, None),
        RatedMove::new("Bc4", Color::White, 2, None),
        RatedMove::new("Nc6", Color::Black, 2, None),
        RatedMove::new("Qh5", Color::White, 3, None),
        RatedMove::new("Nf6", Color::Black, 3, Some(Eval::Mate(1))),
        RatedMove {
            position: Some(&white_mate),
            ..RatedMove::new("Qxf7#", Color::White, 4, Some(Eval::Mate(0)))
        },
    ];
    let rating = rate_game(&moves, INITIAL_EVAL);
    assert_eq!(rating.white_centipawn_loss, Centipawns(0.0));
    assert_eq!(rating.white_accuracy.value(), 100.0);
}

#[test]
fn count_majors_and_minors_matches_phase_fixtures() {
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    let knights = "rnb1kbnr/pppppppp/8/8/8/8/PPPPPPPP/RNB1KBNR w KQkq - 0 1";
    let naked = "1nb1kbn1/pppppppp/8/8/8/8/PPPPPPPP/1NB1KBN1 w - - 0 1";
    let kings = "8/8/8/4k3/8/8/8/4K3 w - - 0 1";
    let pawn = "8/5k2/8/8/8/8/4P3/4K3 w - - 0 1";
    let boards = parse_all(&[start, knights, naked, kings, pawn]).unwrap();
    assert_eq!(count_majors_and_minors(&boards[0]), 14);
    assert_eq!(count_majors_and_minors(&boards[1]), 12);
    assert_eq!(count_majors_and_minors(&boards[2]), 8);
    assert_eq!(count_majors_and_minors(&boards[3]), 0);
    assert_eq!(count_majors_and_minors(&boards[4]), 0);
}

#[test]
fn sparse_backranks_and_mixedness_match_phase_fixtures() {
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    let open = "rnbqkbnr/pppppppp/8/8/3QK3/R5NR/PPPPPPPP/1NB2B2 w - - 0 1";
    let four = "r1kbr3/8/8/8/8/8/8/R1KBR3 w - - 0 1";
    let five = "r1k1r3/8/8/8/8/8/8/R1KBR2N w - - 0 1";
    let mixed = "3k4/8/1nbq1bnr/8/PpPpPpPp/1NBQKBNR/8/8 w - - 0 1";
    let mixed_165 = "rnbqkbnr/8/1nbq1bnr/8/PpPpPpPp/1NBQKBNR/8/RNBQ1BN1 w - - 0 1";
    let mixed_150 = "rnbqkbnr/8/2n2b2/2N2B2/2n2b2/2N2B2/ppPp4/RNBQKBNR w - - 0 1";
    let boards = parse_all(&[start, open, four, five, mixed, mixed_165, mixed_150]).unwrap();
    assert!(!has_sparse_backrank(&boards[0]));
    assert!(has_sparse_backrank(&boards[1]));
    assert!(!has_sparse_backrank(&boards[2]));
    assert!(has_sparse_backrank(&boards[3]));
    assert_eq!(measure_mixedness(&boards[0]), 0);
    assert_eq!(measure_mixedness(&boards[4]), 157);
    assert_eq!(measure_mixedness(&boards[5]), 165);
    assert_eq!(measure_mixedness(&boards[6]), 150);
}

fn assert_region(y: i32, white: i32, black: i32, expected: i32) {
    assert_eq!(mixedness_region_score(y, white, black), expected);
}

#[test]
fn mixedness_region_scores_match_white_heavy_regions() {
    assert_region(4, 0, 0, 0);
    assert_region(0, 1, 0, 9);
    assert_region(4, 1, 0, 5);
    assert_region(7, 1, 0, 2);
    assert_region(2, 2, 0, 0);
    assert_region(3, 2, 0, 3);
    assert_region(6, 2, 0, 6);
    assert_region(1, 3, 0, 0);
    assert_region(4, 3, 0, 6);
    assert_region(1, 4, 0, 0);
    assert_region(4, 4, 0, 6);
    assert_region(4, 5, 0, 0);
}

#[test]
fn mixedness_region_scores_match_black_and_balanced_regions() {
    assert_region(0, 0, 1, 1);
    assert_region(6, 0, 1, 7);
    assert_region(0, 1, 1, 9);
    assert_region(4, 1, 1, 5);
    assert_region(7, 1, 1, 8);
    assert_region(1, 2, 1, 4);
    assert_region(5, 2, 1, 8);
    assert_region(1, 3, 1, 5);
    assert_region(5, 3, 1, 9);
    assert_region(0, 0, 2, 8);
    assert_region(5, 0, 2, 3);
    assert_region(6, 0, 2, 0);
    assert_region(0, 0, 3, 10);
    assert_region(6, 0, 3, 4);
    assert_region(7, 0, 3, 0);
    assert_region(0, 0, 4, 10);
    assert_region(6, 0, 4, 4);
    assert_region(7, 0, 4, 0);
    assert_region(0, 1, 2, 11);
    assert_region(3, 1, 2, 8);
    assert_region(0, 1, 3, 12);
    assert_region(3, 1, 3, 9);
    assert_region(1, 2, 2, 7);
    assert_region(6, 2, 2, 7);
    assert_region(4, 2, 3, 0);
    assert_region(4, 4, 4, 0);
}

#[test]
fn game_phases_detect_middlegame_and_endgame_dividers() {
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    let naked = "1nb1kbn1/pppppppp/8/8/8/8/PPPPPPPP/1NB1KBN1 w - - 0 1";
    let king = "8/8/8/4k3/8/8/8/4K3 w - - 0 1";
    assert_eq!(detect_game_phases(&[]), GamePhases::default());
    let full = parse_all(&[start, start, start]).unwrap();
    assert_eq!(detect_game_phases(&full), GamePhases::default());
    let boards = parse_all(&[start, start, naked, king]).unwrap();
    assert_eq!(detect_game_phases(&boards).middlegame_ply, Some(2));
    let boards = parse_all(&[start, naked, naked, king]).unwrap();
    assert_eq!(
        detect_game_phases(&boards),
        GamePhases {
            middlegame_ply: Some(1),
            endgame_ply: Some(3),
        }
    );
    let boards = parse_all(&[start, "8/5k2/8/8/8/8/4P3/4K3 w - - 0 1"]).unwrap();
    assert_eq!(
        detect_game_phases(&boards),
        GamePhases {
            middlegame_ply: Some(1),
            endgame_ply: Some(1),
        }
    );
}

#[test]
fn game_phases_respect_piece_backrank_and_mixedness_thresholds() {
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    let open = "rnbqkbnr/pppppppp/8/8/3QK3/R5NR/PPPPPPPP/1NB2B2 w - - 0 1";
    let mixed = "3k4/8/1nbq1bnr/8/PpPpPpPp/1NBQKBNR/8/8 w - - 0 1";
    let ten = "rrnqbk2/8/8/8/8/8/8/RRNBQK2 w - - 0 1";
    let six = "rrn1k3/8/8/8/8/8/8/RRN1K3 w - - 0 1";
    let mixed_165 = "rnbqkbnr/8/1nbq1bnr/8/PpPpPpPp/1NBQKBNR/8/RNBQ1BN1 w - - 0 1";
    let mixed_150 = "rnbqkbnr/8/2n2b2/2N2B2/2n2b2/2N2B2/ppPp4/RNBQKBNR w - - 0 1";
    let boards = parse_all(&[start, open]).unwrap();
    assert_eq!(detect_game_phases(&boards).middlegame_ply, Some(1));
    let boards = parse_all(&[start, mixed]).unwrap();
    assert_eq!(detect_game_phases(&boards).middlegame_ply, Some(1));
    let boards = parse_all(&[start, ten]).unwrap();
    assert_eq!(detect_game_phases(&boards).middlegame_ply, Some(1));
    let boards = parse_all(&[start, six]).unwrap();
    assert_eq!(
        detect_game_phases(&boards),
        GamePhases {
            middlegame_ply: Some(1),
            endgame_ply: Some(1),
        }
    );
    let boards = parse_all(&[
        start,
        "1nb1kbn1/pppppppp/8/8/8/8/PPPPPPPP/1NB1KBN1 w - - 0 1",
        "8/8/8/4k3/8/8/8/4K3 w - - 0 1",
        "1nb1kbn1/pppppppp/8/8/8/8/PPPPPPPP/1NB1KBN1 w - - 0 1",
    ])
    .unwrap();
    let phases = detect_game_phases(&boards);
    assert_eq!(phases.middlegame_ply, Some(1));
    assert_eq!(phases.endgame_ply, Some(2));
    let boards = parse_all(&[mixed_165]).unwrap();
    assert_eq!(detect_game_phases(&boards).middlegame_ply, Some(0));
    let boards = parse_all(&[mixed_150]).unwrap();
    assert_eq!(detect_game_phases(&boards).middlegame_ply, None);
}

#[test]
fn phase_at_and_markers_follow_phase_boundaries() {
    let phases = GamePhases {
        middlegame_ply: Some(8),
        endgame_ply: Some(30),
    };
    assert_eq!(phases.phase_at(0), GamePhase::Opening);
    assert_eq!(phases.phase_at(7), GamePhase::Opening);
    assert_eq!(phases.phase_at(8), GamePhase::Middlegame);
    assert_eq!(phases.phase_at(30), GamePhase::Endgame);
    let markers = phases.markers();
    assert_eq!(markers.len(), 2);
    assert_eq!(markers[0].phase, GamePhase::Middlegame);
    assert_eq!(markers[0].ply, 8);
    assert_eq!(markers[1].phase, GamePhase::Endgame);
    assert_eq!(markers[1].ply, 30);
}

#[test]
fn phase_labels_and_same_ply_endgame_boundary() {
    assert_eq!(GamePhase::Opening.label_key(), None);
    assert_eq!(
        GamePhase::Middlegame.label_key(),
        Some("Board.Analysis.Middlegame")
    );
    assert_eq!(
        GamePhase::Endgame.label_key(),
        Some("Board.Analysis.Endgame")
    );
    let same = GamePhases {
        middlegame_ply: Some(1),
        endgame_ply: Some(1),
    };
    assert_eq!(same.phase_at(1), GamePhase::Endgame);
    assert_eq!(GamePhases::default().markers().len(), 0);
    let middle = GamePhases {
        middlegame_ply: Some(2),
        endgame_ply: None,
    };
    assert_eq!(middle.markers().len(), 1);
    let end = GamePhases {
        middlegame_ply: None,
        endgame_ply: Some(4),
    };
    assert_eq!(end.markers()[0].phase, GamePhase::Endgame);
}

#[test]
fn chart_labels_and_indices_follow_moves() {
    let moves = [
        RatedMove::new("e4", Color::White, 1, None),
        RatedMove::new("e5", Color::Black, 1, None),
    ];
    let series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(series.points.len(), 2);
    assert_eq!(series.points[0].label, "1. e4");
    assert_eq!(series.points[1].label, "1... e5");
    assert_eq!(series.points[0].move_number, 1);
    assert_eq!(series.points[1].move_number, 1);
    assert_eq!(series.points[0].side, Color::White);
    assert_eq!(series.points[1].side, Color::Black);
    assert_eq!(series.points[0].san, "e4");
}

#[test]
fn chart_point_indices_and_lookup_match_data_order() {
    let moves = [
        RatedMove::new("e4", Color::White, 1, None),
        RatedMove::new("e5", Color::Black, 1, None),
    ];
    let series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(series.points[0].ply, 1);
    assert_eq!(series.points[1].ply, 2);
    assert_eq!(series.points[0].data_index, 0);
    assert_eq!(series.point_for_index(1).unwrap().san, "e5");
    assert!(series.point_for_index(9).is_none());
}

#[test]
fn chart_cp_values_follow_the_height_formula() {
    let moves = [
        RatedMove::new("e4", Color::White, 1, Some(score(50.0))),
        RatedMove::new("e5", Color::Black, 1, Some(score(-200.0))),
    ];
    let series = build_chart_series(&moves, ChartMode::Cp);
    let points = &series.points;
    assert_eq!(points[0].score, Some(score(50.0)));
    assert_eq!(points[0].centipawns, Some(Centipawns(50.0)));
    let expected = 2.0 / (1.0 + (-0.004 * 50.0_f64).exp()) - 1.0;
    assert!((points[0].y_value.unwrap() - expected).abs() < 1e-9);
    assert_eq!(points[1].centipawns, Some(Centipawns(-200.0)));
    assert_eq!(
        points[0].win_chance,
        Some(calculate_win_chance(Centipawns(50.0)))
    );
    let plotted = series.plot_values();
    assert_eq!(plotted[0], Some(PlotValue::Cp(points[0].y_value.unwrap())));
    assert_eq!(plotted[1], Some(PlotValue::Cp(points[1].y_value.unwrap())));
    assert_eq!(
        series.cp_values(),
        vec![points[0].y_value, points[1].y_value]
    );
}

#[test]
fn chart_mate_values_pin_centipawns_and_height() {
    let moves = [
        RatedMove::new("Nf3", Color::White, 1, Some(Eval::Mate(3))),
        RatedMove::new("Nc6", Color::Black, 1, Some(Eval::Mate(-2))),
    ];
    let series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(series.points[0].mate, Some(3));
    assert_eq!(series.points[0].centipawns, Some(Centipawns(1_000.0)));
    assert_eq!(series.points[0].y_value, Some(1.0));
    assert_eq!(series.points[1].mate, Some(-2));
    assert_eq!(series.points[1].centipawns, Some(Centipawns(-1_000.0)));
    assert_eq!(series.points[1].y_value, Some(-1.0));
}

#[test]
fn chart_cp_values_clamp_centipawns_but_not_y_value() {
    let moves = [
        RatedMove::new("e4", Color::White, 1, Some(score(2_500.0))),
        RatedMove::new("e5", Color::Black, 1, Some(score(-2_500.0))),
    ];
    let series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(series.points[0].centipawns, Some(Centipawns(1_000.0)));
    assert_eq!(series.points[1].centipawns, Some(Centipawns(-1_000.0)));
    assert!(
        (series.points[0].y_value.unwrap() - (2.0 / (1.0 + (-0.004 * 2_500.0_f64).exp()) - 1.0))
            .abs()
            < 1e-9
    );
}

#[test]
fn mate_zero_resolves_from_a_checkmate_position() {
    let white_mate =
        parse_board("r1bqkb1r/pppp1Qpp/2n2n2/4p3/2B1P3/8/PPPP1PPP/RN1QKBNR b KQkq - 0 4").unwrap();
    let black_mate =
        parse_board("rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3").unwrap();
    for (position, sign) in [(&white_mate, 1.0), (&black_mate, -1.0)] {
        let moves = [RatedMove {
            position: Some(position),
            ..RatedMove::new("Q#", Color::White, 1, Some(Eval::Mate(0)))
        }];
        let series = build_chart_series(&moves, ChartMode::Cp);
        let last = &series.points[0];
        assert_eq!(last.score, Some(Eval::Mate(0)));
        assert_eq!(last.mate, Some(0));
        assert_eq!(last.terminal, Some(TerminalKind::Checkmate));
        assert_eq!(last.y_value, Some(sign));
        assert_eq!(last.centipawns, Some(Centipawns(sign * 1_000.0)));
    }
}

#[test]
fn mate_zero_without_checkmate_is_a_chart_gap() {
    let moves = [RatedMove::new("e4", Color::White, 1, Some(Eval::Mate(0)))];
    let series = build_chart_series(&moves, ChartMode::Cp);
    let point = &series.points[0];
    assert_eq!(point.mate, Some(0));
    assert_eq!(point.terminal, None);
    assert_eq!(point.y_value, None);
    assert_eq!(point.centipawns, Some(Centipawns(0.0)));
    let quiet = parse_board("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
    let moves = [RatedMove {
        position: Some(&quiet),
        ..RatedMove::new("e4", Color::White, 1, Some(Eval::Mate(0)))
    }];
    let series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(series.points[0].y_value, None);
    assert_eq!(series.points[0].terminal, None);
}

#[test]
fn unscored_terminal_leaves_fall_back_to_checkmate_and_stalemate() {
    let mate =
        parse_board("rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3").unwrap();
    let moves = [RatedMove {
        position: Some(&mate),
        ..RatedMove::new("Qh4#", Color::Black, 1, None)
    }];
    let series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(series.points[0].terminal, Some(TerminalKind::Checkmate));
    assert_eq!(series.points[0].y_value, Some(-1.0));
    assert_eq!(series.points[0].score, None);
    let white_mates =
        parse_board("r1bqkb1r/pppp1Qpp/2n2n2/4p3/2B1P3/8/PPPP1PPP/RN1QKBNR b KQkq - 0 4").unwrap();
    let moves = [RatedMove {
        position: Some(&white_mates),
        ..RatedMove::new("Qxf7#", Color::White, 1, None)
    }];
    let series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(series.points[0].terminal, Some(TerminalKind::Checkmate));
    assert_eq!(series.points[0].y_value, Some(1.0));
    let stalemate = parse_board("7k/5K2/6Q1/8/8/8/8/8 b - - 1 1").unwrap();
    let moves = [RatedMove {
        position: Some(&stalemate),
        ..RatedMove::new("Qg6", Color::White, 1, None)
    }];
    let series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(series.points[0].terminal, Some(TerminalKind::Stalemate));
    assert_eq!(series.points[0].y_value, Some(0.0));
}

#[test]
fn non_last_unscored_positions_do_not_use_terminal_fallbacks() {
    let mate =
        parse_board("rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3").unwrap();
    let moves = [
        RatedMove {
            position: Some(&mate),
            ..RatedMove::new("Qh4#", Color::Black, 1, None)
        },
        RatedMove::new("Nf3", Color::White, 2, None),
    ];
    let series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(series.points[0].terminal, None);
    assert_eq!(series.points[0].y_value, None);
}

#[test]
fn terminal_fallback_is_ignored_when_a_score_exists() {
    let mate =
        parse_board("rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3").unwrap();
    let moves = [RatedMove {
        position: Some(&mate),
        ..RatedMove::new("Qh4#", Color::Black, 1, Some(score(-100.0)))
    }];
    let series = build_chart_series(&moves, ChartMode::Cp);
    let last = &series.points[0];
    assert_eq!(last.terminal, None);
    assert!((last.y_value.unwrap() - (2.0 / (1.0 + (0.004 * 100.0_f64).exp()) - 1.0)).abs() < 1e-9);
}

#[test]
fn gradient_offset_matches_area_split_math() {
    let moves = [RatedMove::new("e4", Color::White, 1, Some(score(100.0)))];
    let series = build_chart_series(&moves, ChartMode::Cp);
    let mut points = vec![
        {
            let mut point = series.points[0].clone();
            point.y_value = Some(0.5);
            point
        },
        {
            let mut point = series.points[0].clone();
            point.y_value = Some(-0.5);
            point
        },
    ];
    assert!((gradient_offset(&points) - 0.5).abs() < 1e-9);
    points[0].y_value = Some(0.25);
    points[1].y_value = Some(0.75);
    assert_eq!(gradient_offset(&points), 1.0);
    points[0].y_value = Some(-0.25);
    points[1].y_value = Some(-0.75);
    assert_eq!(gradient_offset(&points), 0.0);
    assert_eq!(gradient_offset(&[]), 0.0);
    points[1].y_value = Some(f64::NAN);
    assert!(gradient_offset(&points).is_nan());
}

#[test]
fn gradient_offset_treats_missing_values_as_zero() {
    let moves = [
        RatedMove::new("e4", Color::White, 1, None),
        RatedMove::new("e5", Color::Black, 1, None),
    ];
    let mut series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(series.gradient_offset, 0.0);
    series.points[0].y_value = Some(0.25);
    assert!((gradient_offset(&series.points) - 1.0).abs() < 1e-9);
    series.points[1].y_value = Some(-0.25);
    assert!((gradient_offset(&series.points) - 0.5).abs() < 1e-9);
}

#[test]
fn chart_annotations_follow_first_sorted_nag() {
    let first_nags = [1u8, 146];
    let second_nags = [6u8];
    let moves = [
        RatedMove {
            nags: &first_nags,
            ..RatedMove::new("e4", Color::White, 1, Some(score(20.0)))
        },
        RatedMove {
            nags: &second_nags,
            ..RatedMove::new("e5", Color::Black, 1, None)
        },
    ];
    let series = build_chart_series(&moves, ChartMode::Cp);
    let e4 = &series.points[0];
    assert_eq!(e4.annotation, Some("!"));
    assert_eq!(e4.annotation_nag, Some(1));
    assert_eq!(e4.quality, Some(MoveQuality::Good));
    assert_eq!(e4.label, "1. e4!,N");
    let e5 = &series.points[1];
    assert_eq!(e5.annotation, Some("?!"));
    assert_eq!(e5.annotation_nag, Some(6));
    assert_eq!(e5.quality, Some(MoveQuality::Dubious));
    assert_eq!(e5.label, "1... e5?!");
}

#[test]
fn non_basic_and_missing_annotations_have_no_quality() {
    let novelty = [146u8];
    let advantage = [16u8];
    let moves = [
        RatedMove {
            nags: &novelty,
            ..RatedMove::new("e4", Color::White, 1, None)
        },
        RatedMove {
            nags: &advantage,
            ..RatedMove::new("e5", Color::Black, 1, None)
        },
        RatedMove::new("Nf3", Color::White, 2, None),
    ];
    let series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(series.points[0].annotation, Some("N"));
    assert_eq!(series.points[0].annotation_nag, Some(146));
    assert_eq!(series.points[0].quality, None);
    assert_eq!(series.points[1].annotation, Some("±"));
    assert_eq!(series.points[1].quality, None);
    assert_eq!(series.points[2].annotation, None);
    assert_eq!(series.points[2].annotation_nag, None);
    assert_eq!(series.points[2].quality, None);
}

#[test]
fn wdl_series_plots_supplied_triples_and_ignores_zeros() {
    let mut first = RatedMove::new("e4", Color::White, 1, Some(score(50.0)));
    let mut second = RatedMove::new("e5", Color::Black, 1, Some(score(-20.0)));
    let without_wdl = [first, second];
    let cp = build_chart_series(&without_wdl, ChartMode::Cp);
    assert!(!cp.is_wdl_available());
    assert_eq!(cp.wdl_values(), vec![None, None]);
    first.wdl = Some([700.0, 200.0, 100.0]);
    second.wdl = Some([200.0, 500.0, 300.0]);
    let moves = [first, second];
    let series = build_chart_series(&moves, ChartMode::Wdl);
    assert!(series.is_wdl_available());
    assert_eq!(
        series.plot_values(),
        vec![
            Some(PlotValue::Wdl([700.0, 200.0, 100.0])),
            Some(PlotValue::Wdl([200.0, 500.0, 300.0])),
        ]
    );
    assert_eq!(series.points[0].wdl_percentages(), Some([70.0, 20.0, 10.0]));
    assert!(series.cp_values()[0].is_some());
    first.wdl = Some([0.0, 0.0, 0.0]);
    second.wdl = None;
    let zeros = build_chart_series(&[first, second], ChartMode::Wdl);
    assert!(!zeros.is_wdl_available());
    assert_eq!(ChartMode::default(), ChartMode::Cp);
}

#[test]
fn chart_series_derives_phases_from_supplied_positions() {
    let naked = parse_board("1nb1kbn1/pppppppp/8/8/8/8/PPPPPPPP/1NB1KBN1 w - - 0 1").unwrap();
    let kings = parse_board("8/8/8/4k3/8/8/8/4K3 w - - 0 1").unwrap();
    let moves = [
        RatedMove {
            position: Some(&naked),
            ..RatedMove::new("e4", Color::White, 1, None)
        },
        RatedMove {
            position: Some(&kings),
            ..RatedMove::new("e5", Color::Black, 1, None)
        },
    ];
    let series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(
        series.phases,
        GamePhases {
            middlegame_ply: Some(0),
            endgame_ply: Some(1),
        }
    );
}

proptest! {
    #[test]
    fn win_chance_is_bounded_and_monotonic(
        first in -100_000i32..100_000,
        second in -100_000i32..100_000,
    ) {
        let low = first.min(second) as f64;
        let high = first.max(second) as f64;
        let low_chance = calculate_win_chance(Centipawns(low)).value();
        let high_chance = calculate_win_chance(Centipawns(high)).value();
        prop_assert!((0.0..=100.0).contains(&low_chance));
        prop_assert!((0.0..=100.0).contains(&high_chance));
        prop_assert!(low_chance <= high_chance);
    }

    #[test]
    fn accuracy_is_bounded_and_centipawn_loss_is_non_negative(
        previous_cp in -2_000i32..2_000,
        next_cp in -2_000i32..2_000,
        previous_mate in prop::option::of(-10i32..10),
        next_mate in prop::option::of(-10i32..10),
        white in any::<bool>(),
    ) {
        let previous = score(f64::from(previous_cp));
        let next = match (previous_mate, next_mate) {
            (Some(_), Some(mate)) | (None, Some(mate)) => Eval::Mate(mate),
            _ => score(f64::from(next_cp)),
        };
        let mover = if white { Color::White } else { Color::Black };
        let accuracy = calculate_accuracy(previous, next, mover).value();
        prop_assert!((0.0..=100.0).contains(&accuracy));
        prop_assert!(calculate_centipawn_loss(previous, next, mover).value() >= 0.0);
    }
}
