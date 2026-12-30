//! Win chance, accuracy, move quality, game phases and chart series.

use kingfisher_domain::game_tree::Glyph;
use kingfisher_domain::position_score::{Score, Wdl, WinChance};
use kingfisher_domain::rate_moves::{
    Accuracy, Centipawns, ChartMode, ChartPoint, ChartSeries, GamePhase, GamePhases, GameRating,
    INITIAL_EVAL, MoveContext, MoveQuality, PlotValue, RankedMove, RatedMove, TerminalKind,
    annotation_for_glyph, annotations_from_glyphs, build_chart_series, calculate_accuracy,
    calculate_centipawn_loss, calculate_win_chance, count_majors_and_minors, detect_game_phases,
    gradient_offset, harmonic_mean, has_sparse_backrank, judge_move, judge_move_with, mean,
    measure_mixedness, mixedness_region_score, normalize_score, rate_game, rate_move,
};
use proptest::prelude::*;
use shakmaty::{CastlingMode, Chess, Color, PositionError, fen::Fen};

fn score(value: i32) -> Score {
    Score::Centipawns(value)
}

#[allow(clippy::unwrap_used, reason = "test helper receives finite constants")]
fn cp(value: f64) -> Centipawns {
    Centipawns::new(value).unwrap()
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

fn candidate(score_value: i32, san: &'static str) -> RankedMove<'static> {
    RankedMove {
        score: score(score_value),
        san: Some(san),
    }
}

fn empty_context(previous: Option<Score>, current: Score, mover: Color) -> MoveContext<'static> {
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
    assert_eq!(calculate_win_chance(cp(0.0)).value(), 50.0);
    assert!((calculate_win_chance(cp(100.0)).value() - 59.1).abs() < 0.01);
    assert!((calculate_win_chance(cp(-500.0)).value() - 13.69).abs() < 0.01);
    assert_eq!(WinChance::from_percent(150.0).unwrap().value(), 100.0);
    assert_eq!(WinChance::from_percent(-10.0).unwrap().value(), 0.0);
    assert_eq!(WinChance::from_percent(f64::NAN), None);
    assert_eq!(Centipawns::new(f64::NAN), None);
    assert_eq!(Centipawns::new(f64::INFINITY), None);
    assert_eq!(Centipawns::new(5.0).unwrap().value(), 5.0);
}

#[test]
fn accuracy_and_centipawn_loss_match_the_formulas() {
    assert_eq!(
        calculate_accuracy(score(0), score(0), Color::White)
            .unwrap()
            .value(),
        100.0
    );
    assert!(
        (calculate_accuracy(score(0), score(-500), Color::White)
            .unwrap()
            .value()
            - 19.07)
            .abs()
            < 0.01
    );
    assert_eq!(
        calculate_centipawn_loss(score(0), score(50), Color::Black),
        Some(cp(50.0))
    );
    assert_eq!(
        calculate_centipawn_loss(Score::Mate(-1), score(0), Color::Black),
        Some(cp(1_000.0))
    );
    let rating = rate_move(score(0), score(-500), Color::White).unwrap();
    assert_eq!(rating.centipawn_loss, cp(500.0));
    assert!(rating.accuracy.value() > 0.0 && rating.accuracy.value() <= 100.0);
    assert_eq!(Accuracy::from_percent(150.0).unwrap().value(), 100.0);
    assert_eq!(Accuracy::from_percent(-1.0).unwrap().value(), 0.0);
    assert_eq!(Accuracy::from_percent(f64::INFINITY), None);
}

#[test]
fn normalize_score_clamps_and_resolves_mate_zero_explicitly() {
    assert_eq!(
        normalize_score(Score::Mate(3), Color::White),
        Some(cp(1_000.0))
    );
    assert_eq!(
        normalize_score(Score::Mate(-2), Color::White),
        Some(cp(-1_000.0))
    );
    assert_eq!(
        normalize_score(Score::Mate(3), Color::Black),
        Some(cp(-1_000.0))
    );
    assert_eq!(
        normalize_score(score(2_500), Color::White),
        Some(cp(1_000.0))
    );
    assert_eq!(
        normalize_score(score(-2_500), Color::Black),
        Some(cp(1_000.0))
    );
    assert_eq!(normalize_score(Score::Mate(0), Color::White), None);
    let resolved = Score::Mate(0).resolve_mate_zero(Color::Black);
    assert_eq!(normalize_score(resolved, Color::White), Some(cp(1_000.0)));
}

#[test]
fn unusual_moves_are_graded_as_blunder_mistake_or_dubious() {
    for (value, mover, expected) in [
        (-500, Color::White, Some(MoveQuality::Blunder)),
        (500, Color::Black, Some(MoveQuality::Blunder)),
        (-200, Color::White, Some(MoveQuality::Mistake)),
        (200, Color::Black, Some(MoveQuality::Mistake)),
        (-100, Color::White, Some(MoveQuality::Dubious)),
        (100, Color::Black, Some(MoveQuality::Dubious)),
        (-50, Color::White, None),
        (50, Color::Black, None),
    ] {
        let context = empty_context(None, score(value), mover);
        assert_eq!(judge_move(&context), expected, "{value}");
    }
}

#[test]
fn judge_move_with_asks_for_sacrifice_only_when_the_grade_depends_on_it() {
    let bad = empty_context(Some(score(0)), score(-500), Color::White);
    let called = std::cell::Cell::new(false);
    assert_eq!(
        judge_move_with(&bad, || {
            called.set(true);
            true
        }),
        Some(MoveQuality::Blunder)
    );
    assert!(!called.get());
    let best = [candidate(500, "Rxh7"), candidate(0, "Nf3")];
    let good = MoveContext {
        two_moves_ago: Some(score(100)),
        previous: Some(score(100)),
        current: score(500),
        mover: Color::White,
        previous_best: &best,
        sacrifice: false,
        played_san: Some("Rxh7"),
    };
    let called = std::cell::Cell::new(false);
    assert_eq!(
        judge_move_with(&good, || {
            called.set(true);
            true
        }),
        Some(MoveQuality::Brilliant)
    );
    assert!(called.get());
}

#[test]
fn a_sacrifice_best_move_is_brilliant_and_a_swing_is_good() {
    let best = [candidate(500, "Rxh7"), candidate(0, "Nf3")];
    let mut context = MoveContext {
        two_moves_ago: Some(score(100)),
        previous: Some(score(100)),
        current: score(500),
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
    let best = [candidate(500, "Rxh7"), candidate(0, "Nf3")];
    let context = MoveContext {
        two_moves_ago: Some(score(100)),
        previous: Some(score(100)),
        current: score(100),
        mover: Color::White,
        previous_best: &best,
        sacrifice: true,
        played_san: Some("Qh5"),
    };
    assert_eq!(judge_move(&context), Some(MoveQuality::Interesting));
}

#[test]
fn no_praise_without_two_best_moves_or_a_real_swing() {
    let single = [candidate(500, "Rxh7")];
    let context = MoveContext {
        two_moves_ago: None,
        previous: None,
        current: score(500),
        mover: Color::White,
        previous_best: &single,
        sacrifice: true,
        played_san: Some("Rxh7"),
    };
    assert_eq!(judge_move(&context), None);
    let equal = [candidate(0, "Rxh7"), candidate(0, "Nf3")];
    let gate = MoveContext {
        two_moves_ago: Some(score(500)),
        previous: Some(score(500)),
        current: score(500),
        mover: Color::White,
        previous_best: &equal,
        sacrifice: true,
        played_san: Some("Rxh7"),
    };
    assert_eq!(judge_move(&gate), Some(MoveQuality::Interesting));
}

#[test]
fn praise_needs_a_better_fallback_and_a_real_swing() {
    let best = [candidate(100, "Rxh7"), candidate(-500, "Nf3")];
    let context = MoveContext {
        two_moves_ago: Some(score(100)),
        previous: Some(score(100)),
        current: score(100),
        mover: Color::White,
        previous_best: &best,
        sacrifice: false,
        played_san: Some("Rxh7"),
    };
    assert_eq!(judge_move(&context), None);
    let zero = [candidate(0, "a"), candidate(0, "b")];
    let boundary = MoveContext {
        two_moves_ago: Some(score(-200)),
        previous: Some(score(-200)),
        current: score(-200),
        mover: Color::White,
        previous_best: &zero,
        sacrifice: true,
        played_san: Some("a"),
    };
    assert_eq!(judge_move(&boundary), None);
}

#[test]
fn black_best_move_is_measured_against_the_zero_fallback() {
    let best = [candidate(-500, "Rxh7"), candidate(0, "Nf3")];
    let context = MoveContext {
        two_moves_ago: None,
        previous: Some(score(-500)),
        current: score(-500),
        mover: Color::Black,
        previous_best: &best,
        sacrifice: false,
        played_san: Some("Rxh7"),
    };
    assert_eq!(judge_move(&context), Some(MoveQuality::Good));
}

#[test]
fn quality_thresholds_are_strictly_greater_than_the_boundary() {
    let twenty = empty_context(Some(score(0)), Score::Centipawns(-230), Color::White);
    assert_eq!(judge_move(&twenty), Some(MoveQuality::Mistake));
    let ten = empty_context(Some(score(0)), Score::Centipawns(-110), Color::White);
    assert_eq!(judge_move(&ten), Some(MoveQuality::Dubious));
    let five = empty_context(Some(score(0)), Score::Centipawns(0), Color::White);
    assert_eq!(judge_move(&five), None);
}

#[test]
fn qualities_map_to_glyphs_and_indices() {
    for (quality, glyph, index) in [
        (MoveQuality::Brilliant, 3, 0),
        (MoveQuality::Good, 1, 1),
        (MoveQuality::Interesting, 5, 2),
        (MoveQuality::Dubious, 6, 3),
        (MoveQuality::Mistake, 2, 4),
        (MoveQuality::Blunder, 4, 5),
    ] {
        assert_eq!(quality.glyph(), Glyph(glyph));
        assert_eq!(quality.index(), index);
        assert_eq!(MoveQuality::from_glyph(Glyph(glyph)), Some(quality));
        assert_eq!(MoveQuality::BASIC[index], quality);
    }
    assert_eq!(MoveQuality::from_glyph(Glyph(146)), None);
}

#[allow(clippy::unwrap_used, reason = "test helper receives known glyphs")]
fn assert_annotation(number: u8, symbol: &str) {
    let glyph = Glyph(number);
    let annotation = annotation_for_glyph(glyph).unwrap();
    assert_eq!(annotation.glyph.symbol(), Some(symbol));
    assert_eq!(Glyph::from_symbol(symbol), Some(annotation.glyph));
}

#[test]
fn annotations_map_all_known_glyphs() {
    for (number, symbol) in [
        (1, "!"),
        (2, "?"),
        (3, "!!"),
        (4, "??"),
        (5, "!?"),
        (6, "?!"),
        (7, "□"),
        (9, "⊗"),
        (10, "="),
        (13, "∞"),
        (14, "⩲"),
        (15, "⩱"),
    ] {
        assert_annotation(number, symbol);
    }
    for (number, symbol) in [
        (16, "±"),
        (17, "∓"),
        (18, "+-"),
        (19, "-+"),
        (22, "⨀"),
        (23, "⨀"),
        (32, "↑↑"),
        (33, "↑↑"),
        (36, "↑"),
        (37, "↑"),
        (40, "→"),
        (41, "→"),
    ] {
        assert_annotation(number, symbol);
    }
    for (number, symbol) in [
        (44, "=∞"),
        (45, "=∞"),
        (132, "⇆"),
        (133, "⇆"),
        (138, "⊕"),
        (139, "⊕"),
        (140, "∆"),
        (146, "N"),
    ] {
        assert_annotation(number, symbol);
    }
    assert_eq!(annotation_for_glyph(Glyph(0)), None);
    assert_eq!(annotation_for_glyph(Glyph(99)), None);
}

#[test]
fn annotations_sort_by_canonical_number_and_skip_unknown() {
    let sorted: Vec<u8> = annotations_from_glyphs(&[Glyph(146), Glyph(3), Glyph(22), Glyph(23)])
        .into_iter()
        .map(|annotation| annotation.glyph.0)
        .collect();
    assert_eq!(sorted, vec![3, 22, 22, 146]);
    assert!(annotations_from_glyphs(&[Glyph(99)]).is_empty());
}

#[test]
fn mean_and_harmonic_mean_return_none_for_empty_input() {
    assert_eq!(mean(&[1.0, 2.0, 3.0, 4.0]), Some(2.5));
    assert_eq!(mean(&[7.0]), Some(7.0));
    assert_eq!(mean(&[]), None);
    assert!((harmonic_mean(&[1.0, 2.0, 4.0]).unwrap() - 3.0 / 1.75).abs() < 1e-10);
    assert_eq!(harmonic_mean(&[2.0, 2.0]), Some(2.0));
    assert_eq!(harmonic_mean(&[0.0, 0.0]), Some(1.0));
    assert_eq!(harmonic_mean(&[-5.0, 1.0]), Some(1.0));
    assert_eq!(harmonic_mean(&[]), None);
}

#[test]
fn empty_game_has_no_rating_and_no_accuracy_cards() {
    let rating = rate_game(&[], INITIAL_EVAL);
    assert_eq!(rating, GameRating::default());
    assert!(!rating.shows_accuracy_cards());
    assert_eq!(INITIAL_EVAL, score(15));
}

#[test]
fn rating_counts_basic_qualities_by_side() {
    let white_glyphs = [Glyph(3), Glyph(146), Glyph(99)];
    let black_glyphs = [Glyph(4)];
    let moves = [
        RatedMove {
            glyphs: &white_glyphs,
            ..RatedMove::new(Color::White, None)
        },
        RatedMove {
            glyphs: &black_glyphs,
            ..RatedMove::new(Color::Black, None)
        },
        RatedMove::new(Color::White, None),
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
    let glyphs = [Glyph(3), Glyph(1), Glyph(5), Glyph(6), Glyph(2), Glyph(4)];
    let mut moves = Vec::new();
    for index in 0..glyphs.len() {
        moves.push(RatedMove {
            glyphs: &glyphs[index..index + 1],
            ..RatedMove::new(Color::White, None)
        });
    }
    let rating = rate_game(&moves, INITIAL_EVAL);
    assert_eq!(rating.white_qualities, [1, 1, 1, 1, 1, 1]);
    for quality in MoveQuality::BASIC {
        assert_eq!(rating.quality_count(Color::White, quality), 1);
        assert_eq!(rating.quality_count(Color::Black, quality), 0);
    }
}

#[test]
fn rating_averages_centipawn_loss_and_accuracy_of_scored_moves() {
    let moves = [
        RatedMove::new(Color::White, Some(score(0))),
        RatedMove::new(Color::Black, Some(score(100))),
    ];
    let rating = rate_game(&moves, score(20));
    assert_eq!(rating.white_centipawn_loss, Some(cp(20.0)));
    assert_eq!(rating.black_centipawn_loss, Some(cp(100.0)));
    assert!(rating.white_accuracy.unwrap().value() > 0.0);
    assert!(rating.black_accuracy.unwrap().value() > 0.0);
    assert!(rating.shows_accuracy_cards());
}

#[test]
fn unscored_moves_are_skipped_while_keeping_the_previous_score() {
    let moves = [
        RatedMove::new(Color::White, Some(score(5))),
        RatedMove::new(Color::Black, Some(score(-20))),
        RatedMove::new(Color::White, None),
        RatedMove::new(Color::Black, Some(score(-10))),
    ];
    let rating = rate_game(&moves, score(15));
    assert_eq!(rating.white_centipawn_loss, Some(cp(10.0)));
    assert_eq!(rating.black_centipawn_loss, Some(cp(5.0)));
}

#[test]
fn hand_checked_game_fixture_matches_expected_numbers() {
    let white_glyphs = [Glyph(3), Glyph(146)];
    let black_glyphs = [Glyph(6)];
    let good_glyph = [Glyph(1)];
    let moves = [
        RatedMove {
            glyphs: &white_glyphs,
            ..RatedMove::new(Color::White, Some(score(5)))
        },
        RatedMove {
            glyphs: &black_glyphs,
            ..RatedMove::new(Color::Black, Some(score(-20)))
        },
        RatedMove::new(Color::White, Some(score(-70))),
        RatedMove {
            glyphs: &good_glyph,
            ..RatedMove::new(Color::Black, Some(score(-10)))
        },
    ];
    let rating = rate_game(&moves, score(15));
    assert_eq!(rating.white_centipawn_loss, Some(cp(30.0)));
    assert_eq!(rating.black_centipawn_loss, Some(cp(30.0)));
    assert!((rating.white_accuracy.unwrap().value() - 89.079_803_796_778_83).abs() < 1e-9);
    assert!((rating.black_accuracy.unwrap().value() - 88.313_823_307_313_06).abs() < 1e-9);
    assert_eq!(rating.white_qualities, [1, 0, 0, 0, 0, 0]);
    assert_eq!(rating.black_qualities, [0, 1, 0, 1, 0, 0]);
    assert!(rating.shows_accuracy_cards());
}

#[test]
fn game_with_moves_but_no_scores_has_no_rating() {
    let moves = [
        RatedMove::new(Color::White, None),
        RatedMove::new(Color::Black, None),
    ];
    let rating = rate_game(&moves, INITIAL_EVAL);
    assert_eq!(rating.white_centipawn_loss, None);
    assert_eq!(rating.black_centipawn_loss, None);
    assert_eq!(rating.white_accuracy, None);
    assert_eq!(rating.black_accuracy, None);
    assert!(!rating.shows_accuracy_cards());
}

#[test]
fn root_score_defaults_to_neutral_fifteen_centipawns() {
    let moves = [RatedMove::new(Color::White, Some(score(35)))];
    let rating = rate_game(&moves, INITIAL_EVAL);
    assert_eq!(rating.white_centipawn_loss, Some(cp(0.0)));
}

#[test]
fn mate_zero_counts_for_the_mating_side_in_game_rating() {
    let white_mate =
        parse_board("r1bqkb1r/pppp1Qpp/2n2n2/4p3/2B1P3/8/PPPP1PPP/RN1QKBNR b KQkq - 0 4").unwrap();
    let moves = [
        RatedMove::new(Color::White, None),
        RatedMove::new(Color::Black, None),
        RatedMove::new(Color::White, None),
        RatedMove::new(Color::Black, None),
        RatedMove::new(Color::White, None),
        RatedMove::new(Color::Black, Some(Score::Mate(1))),
        RatedMove {
            position: Some(&white_mate),
            ..RatedMove::new(Color::White, Some(Score::Mate(0)))
        },
    ];
    let rating = rate_game(&moves, INITIAL_EVAL);
    assert_eq!(rating.white_centipawn_loss, Some(cp(0.0)));
    assert_eq!(rating.white_accuracy.unwrap().value(), 100.0);
}

#[test]
fn accuracy_cards_require_positive_accuracy_for_both_sides() {
    let white_zero = GameRating {
        white_accuracy: Some(Accuracy::from_percent(0.0).unwrap()),
        black_accuracy: Some(Accuracy::from_percent(50.0).unwrap()),
        ..GameRating::default()
    };
    assert!(!white_zero.shows_accuracy_cards());
    let black_zero = GameRating {
        white_accuracy: Some(Accuracy::from_percent(50.0).unwrap()),
        black_accuracy: Some(Accuracy::from_percent(0.0).unwrap()),
        ..GameRating::default()
    };
    assert!(!black_zero.shows_accuracy_cards());
    assert!(!GameRating::default().shows_accuracy_cards());
    let positive = GameRating {
        white_accuracy: Some(Accuracy::from_percent(1.0).unwrap()),
        black_accuracy: Some(Accuracy::from_percent(1.0).unwrap()),
        ..GameRating::default()
    };
    assert!(positive.shows_accuracy_cards());
}

#[test]
fn accuracy_cards_need_both_sides_rated() {
    let moves = [
        RatedMove::new(Color::White, Some(score(20))),
        RatedMove::new(Color::Black, None),
    ];
    let rating = rate_game(&moves, INITIAL_EVAL);
    assert!(rating.white_accuracy.unwrap().value() > 0.0);
    assert_eq!(rating.black_accuracy, None);
    assert!(!rating.shows_accuracy_cards());
}

#[test]
fn unresolved_mate_zero_moves_do_not_enter_the_rating() {
    let moves = [RatedMove::new(Color::White, Some(Score::Mate(0)))];
    let rating = rate_game(&moves, score(15));
    assert_eq!(rating.white_centipawn_loss, None);
    assert_eq!(rating.white_accuracy, None);
    let moves = [RatedMove::new(Color::White, Some(score(20)))];
    let rating = rate_game(&moves, Score::Mate(0));
    assert_eq!(rating.white_centipawn_loss, None);
    assert_eq!(rating.white_accuracy, None);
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
    let boards = parse_all(&[mixed_165]).unwrap();
    assert_eq!(detect_game_phases(&boards).middlegame_ply, Some(0));
    let boards = parse_all(&[mixed_150]).unwrap();
    assert_eq!(detect_game_phases(&boards).middlegame_ply, None);
}

#[test]
fn phase_at_follows_phase_boundaries() {
    let phases = GamePhases {
        middlegame_ply: Some(8),
        endgame_ply: Some(30),
    };
    assert_eq!(phases.phase_at(0), GamePhase::Opening);
    assert_eq!(phases.phase_at(7), GamePhase::Opening);
    assert_eq!(phases.phase_at(8), GamePhase::Middlegame);
    assert_eq!(phases.phase_at(30), GamePhase::Endgame);
    let same = GamePhases {
        middlegame_ply: Some(1),
        endgame_ply: Some(1),
    };
    assert_eq!(same.phase_at(1), GamePhase::Endgame);
    assert_eq!(GamePhases::default().markers().len(), 0);
}

#[test]
fn phase_markers_list_starting_ply_and_phase() {
    let phases = GamePhases {
        middlegame_ply: Some(8),
        endgame_ply: Some(30),
    };
    let markers = phases.markers();
    assert_eq!(markers.len(), 2);
    assert_eq!(markers[0].phase, GamePhase::Middlegame);
    assert_eq!(markers[0].ply, 8);
    assert_eq!(markers[1].phase, GamePhase::Endgame);
    assert_eq!(markers[1].ply, 30);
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
fn chart_points_hold_derived_data_only() {
    let moves = [
        RatedMove::new(Color::White, Some(score(50))),
        RatedMove::new(Color::Black, Some(score(-200))),
    ];
    let series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(series.points.len(), 2);
    let point = &series.points[0];
    assert_eq!(point.score, Some(score(50)));
    assert_eq!(point.centipawns, Some(cp(50.0)));
    let expected = 2.0 / (1.0 + (-0.004 * 50.0_f64).exp()) - 1.0;
    assert!((point.y_value.unwrap() - expected).abs() < 1e-9);
    assert_eq!(point.win_chance, Some(calculate_win_chance(cp(50.0))));
    assert_eq!(
        point.plot_value(ChartMode::Cp),
        Some(PlotValue::Cp(point.y_value.unwrap()))
    );
    assert_eq!(series.point_at(1).unwrap().centipawns, Some(cp(-200.0)));
    assert!(series.point_at(9).is_none());
}

#[test]
fn chart_mate_values_pin_centipawns_and_height() {
    let moves = [
        RatedMove::new(Color::White, Some(Score::Mate(3))),
        RatedMove::new(Color::Black, Some(Score::Mate(-2))),
    ];
    let series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(series.points[0].mate, Some(3));
    assert_eq!(series.points[0].centipawns, Some(cp(1_000.0)));
    assert_eq!(series.points[0].y_value, Some(1.0));
    assert_eq!(series.points[1].mate, Some(-2));
    assert_eq!(series.points[1].centipawns, Some(cp(-1_000.0)));
    assert_eq!(series.points[1].y_value, Some(-1.0));
    assert_eq!(
        series.cp_values(),
        vec![series.points[0].y_value, series.points[1].y_value]
    );
}

#[test]
fn chart_cp_values_clamp_centipawns_but_not_y_value() {
    let moves = [
        RatedMove::new(Color::White, Some(score(2_500))),
        RatedMove::new(Color::Black, Some(score(-2_500))),
    ];
    let series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(series.points[0].centipawns, Some(cp(1_000.0)));
    assert_eq!(series.points[1].centipawns, Some(cp(-1_000.0)));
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
            ..RatedMove::new(Color::White, Some(Score::Mate(0)))
        }];
        let series = build_chart_series(&moves, ChartMode::Cp);
        let last = &series.points[0];
        assert_eq!(last.mate, Some(0));
        assert_eq!(last.terminal, Some(TerminalKind::Checkmate));
        assert_eq!(last.y_value, Some(sign));
        assert_eq!(last.centipawns, Some(cp(sign * 1_000.0)));
    }
}

#[test]
fn mate_zero_without_checkmate_is_a_chart_gap() {
    let quiet = parse_board("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").unwrap();
    for position in [None, Some(&quiet)] {
        let moves = [RatedMove {
            position,
            ..RatedMove::new(Color::White, Some(Score::Mate(0)))
        }];
        let series = build_chart_series(&moves, ChartMode::Cp);
        let point = &series.points[0];
        assert_eq!(point.mate, Some(0));
        assert_eq!(point.terminal, None);
        assert_eq!(point.y_value, None);
        assert_eq!(point.centipawns, None);
    }
}

#[test]
fn unscored_terminal_leaves_fall_back_to_checkmate_and_stalemate() {
    let mate =
        parse_board("rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3").unwrap();
    let white_mates =
        parse_board("r1bqkb1r/pppp1Qpp/2n2n2/4p3/2B1P3/8/PPPP1PPP/RN1QKBNR b KQkq - 0 4").unwrap();
    let stalemate = parse_board("7k/5K2/6Q1/8/8/8/8/8 b - - 1 1").unwrap();
    let cases: [(Chess, f64, TerminalKind); 3] = [
        (mate, -1.0, TerminalKind::Checkmate),
        (white_mates, 1.0, TerminalKind::Checkmate),
        (stalemate, 0.0, TerminalKind::Stalemate),
    ];
    for (position, y, terminal) in cases {
        let moves = [RatedMove {
            position: Some(&position),
            ..RatedMove::new(Color::White, None)
        }];
        let series = build_chart_series(&moves, ChartMode::Cp);
        assert_eq!(series.points[0].terminal, Some(terminal));
        assert_eq!(series.points[0].y_value, Some(y));
        assert_eq!(series.points[0].score, None);
    }
}

#[test]
fn non_last_unscored_positions_do_not_use_terminal_fallbacks() {
    let mate =
        parse_board("rnb1kbnr/pppp1ppp/8/4p3/6Pq/5P2/PPPPP2P/RNBQKBNR w KQkq - 1 3").unwrap();
    let moves = [
        RatedMove {
            position: Some(&mate),
            ..RatedMove::new(Color::Black, None)
        },
        RatedMove::new(Color::White, None),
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
        ..RatedMove::new(Color::Black, Some(score(-100)))
    }];
    let series = build_chart_series(&moves, ChartMode::Cp);
    let last = &series.points[0];
    assert_eq!(last.terminal, None);
    assert!((last.y_value.unwrap() - (2.0 / (1.0 + (0.004 * 100.0_f64).exp()) - 1.0)).abs() < 1e-9);
}

#[test]
fn gradient_offset_matches_area_split_math() {
    let point = ChartPoint {
        score: None,
        centipawns: None,
        mate: None,
        y_value: Some(0.5),
        win_chance: None,
        wdl: None,
        annotation: None,
        quality: None,
        terminal: None,
    };
    let mut points = vec![
        point.clone(),
        ChartPoint {
            y_value: Some(-0.5),
            ..point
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
}

#[test]
fn gradient_offset_treats_missing_values_as_zero() {
    let moves = [
        RatedMove::new(Color::White, None),
        RatedMove::new(Color::Black, None),
    ];
    let mut series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(series.gradient_offset, 0.0);
    series.points[0].y_value = Some(0.25);
    assert!((gradient_offset(&series.points) - 1.0).abs() < 1e-9);
    series.points[1].y_value = Some(-0.25);
    assert!((gradient_offset(&series.points) - 0.5).abs() < 1e-9);
}

#[test]
fn chart_annotations_come_from_the_first_sorted_glyph() {
    let first_glyphs = [Glyph(1), Glyph(146)];
    let second_glyphs = [Glyph(6)];
    let moves = [
        RatedMove {
            glyphs: &first_glyphs,
            ..RatedMove::new(Color::White, Some(score(20)))
        },
        RatedMove {
            glyphs: &second_glyphs,
            ..RatedMove::new(Color::Black, None)
        },
    ];
    let series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(series.points[0].annotation, Some(Glyph(1)));
    assert_eq!(series.points[0].quality, Some(MoveQuality::Good));
    assert_eq!(series.points[1].annotation, Some(Glyph(6)));
    assert_eq!(series.points[1].quality, Some(MoveQuality::Dubious));
}

#[test]
fn non_basic_and_missing_annotations_have_no_quality() {
    let novelty = [Glyph(146)];
    let advantage = [Glyph(16)];
    let moves = [
        RatedMove {
            glyphs: &novelty,
            ..RatedMove::new(Color::White, None)
        },
        RatedMove {
            glyphs: &advantage,
            ..RatedMove::new(Color::Black, None)
        },
        RatedMove::new(Color::White, None),
    ];
    let series = build_chart_series(&moves, ChartMode::Cp);
    assert_eq!(series.points[0].annotation, Some(Glyph(146)));
    assert_eq!(series.points[0].quality, None);
    assert_eq!(series.points[1].annotation, Some(Glyph(16)));
    assert_eq!(series.points[1].quality, None);
    assert_eq!(series.points[2].annotation, None);
    assert_eq!(series.points[2].quality, None);
}

#[test]
fn wdl_series_plots_supplied_expectations_and_ignores_zeros() {
    let mut first = RatedMove::new(Color::White, Some(score(50)));
    let mut second = RatedMove::new(Color::Black, Some(score(-20)));
    let without_wdl = [first, second];
    let cp_series = build_chart_series(&without_wdl, ChartMode::Cp);
    assert!(!cp_series.is_wdl_available());
    assert_eq!(cp_series.wdl_values(), vec![None, None]);
    let wdl = Wdl {
        win: 700,
        draw: 200,
        loss: 100,
    };
    first.wdl = Some(wdl);
    second.wdl = Some(Wdl {
        win: 200,
        draw: 500,
        loss: 300,
    });
    let moves = [first, second];
    let series = build_chart_series(&moves, ChartMode::Wdl);
    assert!(series.is_wdl_available());
    assert_eq!(
        series.plot_values(),
        vec![
            Some(PlotValue::Wdl(wdl)),
            Some(PlotValue::Wdl(moves[1].wdl.unwrap())),
        ]
    );
    assert!(series.cp_values()[0].is_some());
    first.wdl = Some(Wdl {
        win: 0,
        draw: 0,
        loss: 0,
    });
    second.wdl = None;
    let zeros = build_chart_series(&[first, second], ChartMode::Wdl);
    assert!(!zeros.is_wdl_available());
    let mut only_loss = RatedMove::new(Color::White, None);
    only_loss.wdl = Some(Wdl {
        win: 0,
        draw: 0,
        loss: 1,
    });
    let single = build_chart_series(&[only_loss], ChartMode::Wdl);
    assert!(single.is_wdl_available());
    assert_eq!(ChartMode::default(), ChartMode::Cp);
}

#[test]
fn chart_series_derives_phases_from_supplied_positions() {
    let naked = parse_board("1nb1kbn1/pppppppp/8/8/8/8/PPPPPPPP/1NB1KBN1 w - - 0 1").unwrap();
    let kings = parse_board("8/8/8/4k3/8/8/8/4K3 w - - 0 1").unwrap();
    let moves = [
        RatedMove {
            position: Some(&naked),
            ..RatedMove::new(Color::White, None)
        },
        RatedMove {
            position: Some(&kings),
            ..RatedMove::new(Color::Black, None)
        },
    ];
    let series: ChartSeries = build_chart_series(&moves, ChartMode::Cp);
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
        let low = first.min(second);
        let high = first.max(second);
        let low_chance = calculate_win_chance(Centipawns::new(f64::from(low)).unwrap()).value();
        let high_chance = calculate_win_chance(Centipawns::new(f64::from(high)).unwrap()).value();
        prop_assert!((0.0..=100.0).contains(&low_chance));
        prop_assert!((0.0..=100.0).contains(&high_chance));
        prop_assert!(low_chance <= high_chance);
    }

    #[test]
    fn accuracy_is_bounded_and_centipawn_loss_is_non_negative(
        previous_cp in -2_000i32..2_000,
        next_cp in -2_000i32..2_000,
        previous_mate in any::<bool>(),
        next_mate in any::<bool>(),
        white in any::<bool>(),
    ) {
        let previous = if previous_mate { Score::Mate(2) } else { score(previous_cp) };
        let next = if next_mate { Score::Mate(-3) } else { score(next_cp) };
        let mover = if white { Color::White } else { Color::Black };
        let accuracy = calculate_accuracy(previous, next, mover).unwrap().value();
        prop_assert!((0.0..=100.0).contains(&accuracy));
        prop_assert!(calculate_centipawn_loss(previous, next, mover).unwrap().value() >= 0.0);
    }
}
