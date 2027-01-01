//! The evaluation bar and the arrows of the engine lines.

use super::*;

fn square(name: &str) -> Square {
    Square::from_ascii(name.as_bytes()).unwrap()
}

fn manual_move(from: &str, to: &str) -> Move {
    Move::Normal {
        role: Role::Knight,
        from: square(from),
        capture: None,
        to: square(to),
        promotion: None,
    }
}

// --- evaluation and arrow helpers ----------------------------------------

fn eval_line(moves: &[(&str, &str)], win_chance: f64) -> EvalLine {
    EvalLine {
        pv: moves
            .iter()
            .map(|(from, to)| manual_move(from, to))
            .collect(),
        win_chance,
    }
}

#[test]
fn bar_evaluation_maps_centipawns_from_white_view_and_clamps() {
    let equal = evaluate_bar(Score::Centipawns(0));
    assert!((equal.white_percent - 50.0).abs() < 0.0001);
    assert_eq!(equal.mate, None);
    let winning = evaluate_bar(Score::Centipawns(100));
    assert!((winning.white_percent - 59.102_59).abs() < 0.001);
    let losing = evaluate_bar(Score::Centipawns(-100));
    assert!((losing.white_percent - 40.897_41).abs() < 0.001);
    let extreme = evaluate_bar(Score::Centipawns(1_000));
    assert!((extreme.white_percent - 97.544_74).abs() < 0.001);
    let clamped_high = evaluate_bar(Score::Centipawns(5_000));
    assert!((clamped_high.white_percent - extreme.white_percent).abs() < 0.001);
    let low = evaluate_bar(Score::Centipawns(-1_000));
    assert!((low.white_percent - 2.455_26).abs() < 0.001);
}

#[test]
fn bar_evaluation_reports_mate_distances() {
    let mate = evaluate_bar(Score::Mate(3));
    assert_eq!(
        mate,
        BarEvaluation {
            white_percent: 100.0,
            mate: Some(3)
        }
    );
    let mated = evaluate_bar(Score::Mate(-2));
    assert_eq!(
        mated,
        BarEvaluation {
            white_percent: 0.0,
            mate: Some(-2)
        }
    );
    assert_eq!(evaluate_bar(Score::Mate(0)).white_percent, 0.0);
}

#[test]
fn arrows_keep_priority_slots_and_unique_moves() {
    let engines = BTreeMap::from([
        (4, vec![eval_line(&[("a2", "a3")], 50.0)]),
        (1, vec![eval_line(&[("e2", "e4")], 50.0)]),
        (
            0,
            vec![
                eval_line(&[("e2", "e4")], 52.0),
                eval_line(&[("d2", "d4")], 48.0),
                eval_line(&[("c2", "c4")], 46.0),
            ],
        ),
    ]);
    let arrows = build_eval_arrows(&engines, false);
    assert_eq!(arrows.len(), 4);
    assert_eq!(
        (arrows[0].from, arrows[0].to, arrows[0].slot),
        (square("e2"), square("e4"), 0)
    );
    assert_eq!(arrows[1].slot, 0);
    assert_eq!(arrows[2].slot, 0);
    assert_eq!(arrows[3].slot, 4);
    assert_eq!(arrows[3].from, square("a2"));
}

#[test]
fn arrows_report_best_flag_and_win_chance_loss() {
    let engines = BTreeMap::from([(
        0,
        vec![
            eval_line(&[("e2", "e4")], 52.0),
            eval_line(&[("d2", "d4")], 48.0),
            eval_line(&[("c2", "c4")], 46.0),
        ],
    )]);
    let arrows = build_eval_arrows(&engines, false);
    assert!(arrows[0].best);
    assert_eq!(arrows[0].win_chance_loss, 0.0);
    assert!(!arrows[1].best);
    assert_eq!(arrows[1].win_chance_loss, 4.0);
    assert_eq!(arrows[2].win_chance_loss, 6.0);
}

#[test]
fn consecutive_arrows_follow_up_to_three_moves_of_the_same_piece() {
    let engines = BTreeMap::from([(
        0,
        vec![
            eval_line(
                &[
                    ("e2", "e4"),
                    ("a7", "a6"),
                    ("e4", "e5"),
                    ("a6", "a5"),
                    ("e5", "e6"),
                    ("h7", "h6"),
                    ("e6", "e7"),
                ],
                52.0,
            ),
            eval_line(&[("d2", "d4"), ("b7", "b6"), ("d4", "d5")], 50.0),
        ],
    )]);
    let moves: Vec<(Square, Square)> = build_eval_arrows(&engines, true)
        .into_iter()
        .map(|arrow| (arrow.from, arrow.to))
        .collect();
    assert_eq!(
        moves,
        vec![
            (square("e2"), square("e4")),
            (square("e4"), square("e5")),
            (square("e5"), square("e6")),
            (square("d2"), square("d4")),
        ]
    );
    let mut broken = engines;
    broken.get_mut(&0).unwrap()[0].pv[2] = manual_move("d2", "d4");
    assert_eq!(build_eval_arrows(&broken, true).len(), 2);
}

#[test]
fn arrows_break_on_chain_gaps_drops_and_duplicates_and_keep_promotions() {
    let mut engines = BTreeMap::from([(
        0,
        vec![eval_line(
            &[
                ("e2", "e4"),
                ("e7", "e5"),
                ("e4", "e5"),
                ("d7", "d5"),
                ("d2", "d4"),
            ],
            50.0,
        )],
    )]);
    let arrows = build_eval_arrows(&engines, true);
    assert_eq!(arrows.len(), 2);
    engines.get_mut(&0).unwrap()[0].pv = vec![
        manual_move("e2", "e4"),
        manual_move("e7", "e5"),
        Move::Put {
            role: Role::Knight,
            to: square("d4"),
        },
    ];
    assert_eq!(build_eval_arrows(&engines, true).len(), 1);
    engines.get_mut(&0).unwrap()[0].pv = vec![manual_move("a7", "a8"), manual_move("a8", "a8")];
    engines.get_mut(&0).unwrap()[0].pv[0] = Move::Normal {
        role: Role::Pawn,
        from: square("a7"),
        capture: None,
        to: square("a8"),
        promotion: Some(Role::Queen),
    };
    assert_eq!(build_eval_arrows(&engines, true)[0].to, square("a8"));
    engines.get_mut(&0).unwrap()[0].pv = vec![manual_move("e2", "e4"), manual_move("e4", "e5")];
    let duplicate = BTreeMap::from([(
        0,
        vec![
            eval_line(&[("e2", "e4")], 50.0),
            eval_line(&[("e2", "e4")], 49.0),
            eval_line(&[("e2", "e8")], 48.0),
        ],
    )]);
    assert_eq!(build_eval_arrows(&duplicate, false).len(), 2);
}

#[test]
fn arrows_skip_empty_lines_and_pass_larger_slots_through() {
    let engine = BTreeMap::from([(0, vec![clear_line()])]);
    assert_eq!(build_eval_arrows(&engine, false).len(), 0);
    let engines = BTreeMap::from([(4, vec![eval_line(&[("a2", "a3")], 50.0)])]);
    let arrows = build_eval_arrows(&engines, false);
    assert_eq!(arrows.len(), 1);
    assert_eq!(arrows[0].slot, 4);
}

fn clear_line() -> EvalLine {
    EvalLine {
        pv: Vec::new(),
        win_chance: 50.0,
    }
}

#[test]
fn arrows_for_lines_filter_far_lines_and_use_white_win_chance() {
    let best = search_line(1, 10, 100, vec![uci_move(&start_position(), "e2e4")]);
    let close = search_line(2, 10, 95, vec![uci_move(&start_position(), "d2d4")]);
    let far = search_line(3, 10, -500, vec![uci_move(&start_position(), "c2c4")]);
    let lines = vec![best.clone(), close, far];
    let engines = BTreeMap::from([(0_usize, lines.as_slice())]);
    let arrows = arrows_for_lines(&engines, false);
    assert_eq!(arrows.len(), 2);
    assert_eq!(arrows[0].from, square("e2"));
    assert_eq!(arrows[1].from, square("d2"));
    assert!(arrows_for_lines(&BTreeMap::from([(0_usize, &[][..])]), true).is_empty());
    let mapped = EvalLine::from_search_line(&best);
    assert_eq!(mapped.pv.len(), 1);
    assert!(mapped.win_chance > 50.0);
}

#[test]
fn black_blunders_are_no_near_best_arrows() {
    let black = position("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1");
    let lines = [
        search_line(1, 10, -100, vec![uci_move(&black, "e7e5")]),
        search_line(2, 10, -60, vec![uci_move(&black, "c7c5")]),
        search_line(3, 10, 500, vec![uci_move(&black, "g7g5")]),
    ];
    let arrows = arrows_for_lines(&BTreeMap::from([(0_usize, &lines[..])]), false);
    let targets: Vec<_> = arrows.iter().map(|arrow| arrow.to).collect();
    assert_eq!(targets, [square("e5"), square("c5")]);
    assert!(arrows[1].win_chance_loss > 0.0);
}

#[test]
fn mate_scores_flow_through_eval_lines_and_empty_arrow_lists_are_skipped() {
    let winning = search_line(1, 1, 0, Vec::new());
    let mut winning = winning;
    winning.score = Score::Mate(2);
    let losing = SearchLine {
        score: Score::Mate(-3),
        ..winning.clone()
    };
    assert!((EvalLine::from_search_line(&winning).win_chance - 97.544_743_634).abs() < 0.0001);
    assert!((EvalLine::from_search_line(&losing).win_chance - 2.455_256_366).abs() < 0.0001);
    let zero_mate = SearchLine {
        score: Score::Mate(0),
        ..winning
    };
    assert!((EvalLine::from_search_line(&zero_mate).win_chance - 50.0).abs() < 0.0001);
    let empty = BTreeMap::from([(0_usize, Vec::new())]);
    assert!(build_eval_arrows(&empty, false).is_empty());
}

#[test]
fn arrow_cutoff_and_relative_loss_are_exact() {
    let engines = BTreeMap::from([(
        0,
        vec![
            eval_line(&[("e2", "e4")], 20.0),
            eval_line(&[("d2", "d4")], 17.5),
            eval_line(&[("c2", "c4")], 15.0),
        ],
    )]);
    let arrows: Vec<EvalArrow> = build_eval_arrows(&engines, false);
    assert_eq!(arrows.len(), 3);
    assert_eq!(arrows[1].win_chance_loss, 2.5);
    assert_eq!(arrows[2].win_chance_loss, 5.0);
    assert!(!super::super::build_arrows::within_arrow_cutoff(20.0, 10.0));
    assert!(super::super::build_arrows::within_arrow_cutoff(
        20.0, 10.001
    ));
    assert!(!super::super::build_arrows::within_arrow_cutoff(
        20.0, 9.999
    ));
}
