use super::*;

#[test]
fn score_accuracy_loss_and_phase_formatting_use_language_rules() {
    assert_eq!(format_score(Language::English, None), "—");
    assert_eq!(
        format_score(Language::English, Some(Score::Centipawns(0))),
        "0.00"
    );
    assert_eq!(
        format_score(Language::English, Some(Score::Centipawns(120))),
        "+1.20"
    );
    assert_eq!(
        format_score(Language::English, Some(Score::Centipawns(-120))),
        "-1.20"
    );
    assert_eq!(
        format_score(Language::German, Some(Score::Centipawns(120))),
        "+1,20"
    );
    assert_eq!(
        format_score(Language::English, Some(Score::Mate(0))),
        "0.00"
    );
    assert_eq!(format_score(Language::English, Some(Score::Mate(3))), "M3");
    assert_eq!(
        format_score(Language::English, Some(Score::Mate(-4))),
        "-M4"
    );
    assert_eq!(format_accuracy(Language::English, 95.5), "95.5%");
    assert_eq!(format_accuracy(Language::German, 95.5), "95,5 %");
    assert_eq!(format_loss(Language::English, 123.45), "1.23");
    assert_eq!(
        phase_name(
            Language::English,
            kingfisher_domain::rate_moves::GamePhase::Opening
        ),
        "Opening"
    );
    assert_eq!(
        phase_name(
            Language::English,
            kingfisher_domain::rate_moves::GamePhase::Middlegame
        ),
        "Middlegame"
    );
    assert_eq!(
        phase_name(
            Language::English,
            kingfisher_domain::rate_moves::GamePhase::Endgame
        ),
        "Endgame"
    );
    assert_eq!(
        phase_name(
            Language::German,
            kingfisher_domain::rate_moves::GamePhase::Middlegame
        ),
        "Mittelspiel"
    );
    assert_eq!(accuracy_text(Language::English, None), "—");
    assert_eq!(loss_text(Language::English, None), "—");
    let rating = small_report();
    let report: &GameReport = rating.report.as_ref().expect("report");
    let phase: &PhaseReport = &report.phases[0];
    assert_eq!(
        accuracy_text(Language::English, phase.rating.white_accuracy),
        format!(
            "{}%",
            crate::translate_text::format_number(
                Language::English,
                phase.rating.white_accuracy.unwrap().value(),
                1
            )
        )
    );
    assert!(
        loss_text(Language::English, phase.rating.black_centipawn_loss)
            .chars()
            .all(|c| c.is_ascii_digit() || c == '.' || c == ',')
    );
}

#[test]
fn every_review_error_and_failure_has_a_message_and_next_step() {
    let errors = vec![
        (ReviewError::EmptyEngine, "No engine is selected."),
        (
            ReviewError::InvalidOption {
                name: "Threads".to_owned(),
            },
            "The engine option Threads is invalid.",
        ),
        (
            ReviewError::InvalidLimit,
            "The search limit must be positive.",
        ),
        (
            ReviewError::InvalidTree,
            "The game line cannot be reviewed.",
        ),
        (
            ReviewError::GameChanged,
            "The game changed while the review was running.",
        ),
        (
            ReviewError::NothingToContinue,
            "There is no stopped review to resume.",
        ),
        (
            ReviewError::Edit(EditError::RootNotRemovable),
            "The report could not be applied to the game.",
        ),
    ];
    for (error, message) in errors {
        let problem = error_problem(Language::English, &error);
        assert_eq!(problem.message, message);
        assert!(!problem.action.is_empty());
        let german = error_problem(Language::German, &error);
        assert!(!german.message.is_empty());
        assert!(!german.action.is_empty());
    }
    let failures = vec![
        (
            ReviewFailure::Engine(EngineError::NotFound(PathBuf::from("/x"))),
            "Engine program not found: /x",
        ),
        (
            ReviewFailure::Engine(EngineError::NotExecutable(PathBuf::from("/y"))),
            "The engine program cannot be started: /y",
        ),
        (
            ReviewFailure::Engine(EngineError::NotAnEngine),
            "The program is not a UCI chess engine.",
        ),
        (
            ReviewFailure::Engine(EngineError::Cancelled),
            "The search was cancelled.",
        ),
        (
            ReviewFailure::Engine(EngineError::Silent),
            "The engine did not answer in time.",
        ),
        (
            ReviewFailure::Engine(EngineError::Crashed {
                stderr: vec!["boom".to_owned()],
                stdout: Vec::new(),
            }),
            "The engine crashed during the search.",
        ),
        (
            ReviewFailure::Engine(EngineError::RejectedOption {
                name: "MultiPV".to_owned(),
                reason: OptionRejection::OutOfRange,
            }),
            "The engine rejected the option MultiPV.",
        ),
        (
            ReviewFailure::Engine(EngineError::InvalidRequest),
            "The position could not be sent to the engine.",
        ),
        (
            ReviewFailure::InvalidEvaluation,
            "The engine returned an evaluation that could not be used.",
        ),
        (
            ReviewFailure::JobFailed,
            "The review job stopped unexpectedly.",
        ),
    ];
    for (failure, message) in failures {
        let problem = failure_problem(Language::English, &failure);
        assert_eq!(problem.message, message);
        assert!(!problem.action.is_empty());
        let german = failure_problem(Language::German, &failure);
        assert!(!german.message.is_empty());
        assert!(!german.action.is_empty());
    }
}

#[test]
fn quality_labels_cover_all_six_qualities() {
    for quality in MoveQuality::BASIC {
        let label = crate::review_game::render_mistakes::quality_label(Language::English, quality);
        assert!(!label.is_empty());
        assert!(
            !crate::review_game::render_mistakes::quality_label(Language::German, quality)
                .is_empty()
        );
    }
    assert_eq!(
        translate(Language::English, "review.mistakes.title"),
        "Mistakes"
    );
    assert_eq!(
        crate::review_game::render_mistakes::quality_label(Language::English, MoveQuality::Dubious),
        "Inaccuracy"
    );
}

#[test]
fn review_mistake_and_limit_helpers_cover_all_branches() {
    let report = MoveReport {
        node: NodeId::root(),
        side: Color::White,
        san: "e4".to_owned(),
        is_null: false,
        score_before: None,
        score_after: None,
        best_move: None,
        quality: Some(MoveQuality::Mistake),
        accuracy: None,
        centipawn_loss: None,
        phase: kingfisher_domain::rate_moves::GamePhase::Opening,
    };
    assert_eq!(move_text(0, &report), "1. e4");
    let black = MoveReport {
        side: Color::Black,
        san: "e5".to_owned(),
        ..report.clone()
    };
    assert_eq!(move_text(1, &black), "1... e5");
    assert_eq!(move_text(20, &report), "11. e4");

    assert_eq!(progress_fraction(ReviewProgress::default()), 1.0);
    assert_eq!(
        progress_fraction(ReviewProgress {
            completed: 1,
            total: 4,
        }),
        0.25
    );
    assert_eq!(
        progress_fraction(ReviewProgress {
            completed: 3,
            total: 4,
        }),
        0.75
    );

    assert_eq!(parse_limit("0", ReviewLimit::Time { millis: 500 }), None);
    assert_eq!(parse_limit("0", ReviewLimit::Depth { plies: 12 }), None);
    assert_eq!(parse_limit("0", ReviewLimit::Nodes { nodes: 100 }), None);
    assert_eq!(
        parse_limit(" 25 ", ReviewLimit::Time { millis: 500 }),
        Some(ReviewLimit::Time { millis: 25 })
    );
    assert_eq!(
        parse_limit("25", ReviewLimit::Depth { plies: 12 }),
        Some(ReviewLimit::Depth { plies: 25 })
    );
    assert_eq!(
        parse_limit("25", ReviewLimit::Nodes { nodes: 100 }),
        Some(ReviewLimit::Nodes { nodes: 25 })
    );
    assert_eq!(parse_limit("abc", ReviewLimit::Time { millis: 500 }), None);

    let labels: Vec<&str> = (0..=5)
        .map(|index| option_label(Language::English, index))
        .collect();
    assert_eq!(
        labels,
        vec![
            "Only mark mistakes and blunders",
            "Add the better move as a variation",
            "Add evaluations to comments",
            "Replace earlier marks and evaluations",
            "Compare with opening book",
            "Compare with opening book",
        ]
    );
    for index in 0..5 {
        assert!(!option_label(Language::German, index).is_empty());
    }
    let first = ReviewOptions {
        only_mark_mistakes: true,
        add_better_variation: false,
        add_evaluations: false,
        overwrite_earlier_marks: true,
        compare_with_book: true,
    };
    let second = ReviewOptions {
        only_mark_mistakes: false,
        add_better_variation: true,
        add_evaluations: true,
        overwrite_earlier_marks: false,
        compare_with_book: false,
    };
    assert!(option_value(&first, 0));
    assert!(!option_value(&first, 1));
    assert!(!option_value(&first, 2));
    assert!(option_value(&first, 3));
    assert!(option_value(&first, 4));
    assert!(!option_value(&second, 0));
    assert!(option_value(&second, 1));
    assert!(option_value(&second, 2));
    assert!(!option_value(&second, 3));
    assert!(!option_value(&second, 4));

    let mut review = state(true);
    assert!(!needs_engine(&review));
    review.settings.engine = None;
    assert!(needs_engine(&review));
    review.settings.engine = Some(kingfisher_app::run_engine::EngineId::new("missing"));
    assert!(needs_engine(&review));
    review.settings.engine = Some(kingfisher_app::run_engine::EngineId::new("sf"));
    assert!(!needs_engine(&review));
}
