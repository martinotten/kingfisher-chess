use super::*;

#[gpui::test]
async fn training_shows_context_turn_hints_commands_and_board_marks(cx: &mut TestAppContext) {
    let position = after_moves(&["e4", "e5"]);
    let mut state = training_state(Some(card(
        position,
        &["e4", "e5"],
        Some((Square::E7, Square::E5)),
    )));
    let training = training_mut(&mut state);
    training.hint = Some(Hint::Piece {
        roles: vec![PieceRole::Pawn],
    });
    training.hint_level = Some(HintLevel::One);
    training.totals.hint_level = Some(HintLevel::One);
    let (fixture, visual) = open(cx, state);
    draw(visual);
    assert!(visual.debug_bounds("practice-training").is_some());
    assert!(visual.debug_bounds("practice-board-column").is_some());
    assert!(visual.debug_bounds("practice-totals").is_some());
    let board = board_state(&fixture, visual);
    assert_eq!(board.last_move, Some((Square::E7, Square::E5)));
    assert_eq!(board.position.turn(), Color::White);
    let tree = a11y(visual);
    for expected in [
        "\"label\": \"Opening practice\"",
        "\"label\": \"Line: 1. e4 e5\"",
        "\"label\": \"White to move. Make your move on the board.\"",
        "Hint 1 of 3. Move a piece: pawn",
        "\"label\": \"Correct: 5\"",
        "\"label\": \"Wrong: 1\"",
        "\"label\": \"Streak: 2\"",
        "\"label\": \"Best streak: 4\"",
        "\"label\": \"Remaining: 8\"",
        "\"label\": \"Hint\"",
        "\"label\": \"Show answer\"",
        "\"label\": \"Overview\"",
    ] {
        assert!(tree.contains(expected), "missing {expected} in {tree}");
    }
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(command(&commands, CommandId::RevealHint).enabled);
    assert!(command(&commands, CommandId::ShowAnswer).enabled);
    assert!(!command(&commands, CommandId::Next).enabled);
    assert!(command(&commands, CommandId::BackToOverview).enabled);

    fixture.actions.borrow_mut().clear();
    right_circle(visual, BoardOrientation::WhiteBottom, "a1");
    assert!(actions(&fixture).is_empty());
    click_debug(visual, "practice-button-RevealHint");
    assert_eq!(last_action(&fixture), Some(PracticeAction::RevealHint));
    click_debug(visual, "practice-button-ShowAnswer");
    assert_eq!(last_action(&fixture), Some(PracticeAction::ShowAnswer));
    click_debug(visual, "practice-button-BackToOverview");
    assert_eq!(last_action(&fixture), Some(PracticeAction::BackToOverview));

    let mut state = fixture.state.borrow().clone().expect("state");
    let training = training_mut(&mut state);
    training.hint = Some(Hint::Squares {
        from: vec![Square::E2],
        to: vec![Square::E4],
    });
    training.hint_level = Some(HintLevel::Two);
    set_state(&fixture, visual, Some(state));
    assert!(a11y(visual).contains("Move from e2 to e4"));
    let board = board_state(&fixture, visual);
    assert_eq!(board.circles.len(), 2);
    assert_eq!(board.circles[0].square, Square::E2);
    assert_eq!(board.circles[1].square, Square::E4);

    let mut state = fixture.state.borrow().clone().expect("state");
    let training = training_mut(&mut state);
    training.hint = Some(Hint::Answer {
        moves: vec![kingfisher_app::practice_openings::ExpectedMove {
            chess_move: parse_move(&after_moves(&["e4", "e5"]), "Nf3"),
            san: "Nf3".to_owned(),
        }],
    });
    training.hint_level = Some(HintLevel::Three);
    set_state(&fixture, visual, Some(state));
    let tree = a11y(visual);
    assert!(tree.contains("Hint 3 of 3"), "{tree}");
    assert!(tree.contains("Answer: Nf3"), "{tree}");
    assert!(board_state(&fixture, visual).circles.is_empty());
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(!command(&commands, CommandId::RevealHint).enabled);
    assert!(!command(&commands, CommandId::ShowAnswer).enabled);
}

#[gpui::test]
async fn board_move_emits_answer_and_is_blocked_with_feedback(cx: &mut TestAppContext) {
    let state = training_state(Some(card(Chess::default(), &[], None)));
    let (fixture, visual) = open(cx, state);
    play_squares(visual, BoardOrientation::WhiteBottom, "e2", "e4");
    assert_eq!(
        last_action(&fixture),
        Some(PracticeAction::Answer(parse_move(&Chess::default(), "e4")))
    );

    let mut correct = fixture.state.borrow().clone().expect("state");
    training_mut(&mut correct).feedback = Some(PracticeFeedback::Correct {
        played: Some("e4".to_owned()),
        opponent: None,
    });
    set_state(&fixture, visual, Some(correct));
    let tree = a11y(visual);
    assert!(tree.contains("Correct: e4."), "{tree}");
    assert!(tree.contains("Next"), "{tree}");
    assert!(board_state(&fixture, visual).read_only);
    assert!(visual.debug_bounds("practice-feedback").is_some());
    fixture.actions.borrow_mut().clear();
    play_squares(visual, BoardOrientation::WhiteBottom, "e2", "e4");
    assert!(actions(&fixture).is_empty());
    click_debug(visual, "practice-button-Next");
    assert_eq!(last_action(&fixture), Some(PracticeAction::Next));
}

#[gpui::test]
async fn wrong_feedback_offers_show_answer_without_leaking_and_reveals_on_request(
    cx: &mut TestAppContext,
) {
    let position = after_moves(&["e4", "e5"]);
    let mut state = training_state(Some(card(
        position,
        &["e4", "e5"],
        Some((Square::E7, Square::E5)),
    )));
    let training = training_mut(&mut state);
    training.feedback = Some(PracticeFeedback::Wrong {
        played: Some("d4".to_owned()),
        answer: None,
    });
    training.totals.wrong = 2;
    training.totals.correct = 5;
    let (fixture, visual) = open(cx, state);
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("Wrong move: d4."), "{tree}");
    assert!(
        tree.contains("The card will be asked again later."),
        "{tree}"
    );
    assert!(visual.debug_bounds("practice-feedback-repeat").is_some());
    assert!(tree.contains("\"label\": \"Show answer\""), "{tree}");
    assert!(
        !tree.contains("Nf3"),
        "wrong feedback leaked solution: {tree}"
    );
    assert!(visual.debug_bounds("practice-hint").is_none());
    assert!(board_state(&fixture, visual).read_only);
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(command(&commands, CommandId::ShowAnswer).enabled);
    assert!(command(&commands, CommandId::Next).enabled);
    click_debug(visual, "practice-button-ShowAnswer");
    assert_eq!(last_action(&fixture), Some(PracticeAction::ShowAnswer));
    click_debug(visual, "practice-button-Next");
    assert_eq!(last_action(&fixture), Some(PracticeAction::Next));
    let next_width = visual
        .debug_bounds("practice-button-Next")
        .expect("next button")
        .size
        .width;
    assert!(
        f32::from(next_width) < 220.0,
        "next button stretched: {next_width:?}"
    );
    fixture.actions.borrow_mut().clear();
    play_squares(visual, BoardOrientation::WhiteBottom, "e2", "e4");
    assert!(actions(&fixture).is_empty());

    let mut answered = fixture.state.borrow().clone().expect("state");
    training_mut(&mut answered).feedback = Some(PracticeFeedback::Wrong {
        played: Some("d4".to_owned()),
        answer: Some(vec!["Nf3".to_owned()]),
    });
    set_state(&fixture, visual, Some(answered));
    let tree = a11y(visual);
    assert!(tree.contains("Wrong move: d4."), "{tree}");
    assert!(tree.contains("Answer: Nf3."), "{tree}");
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(!command(&commands, CommandId::ShowAnswer).enabled);
    assert!(command(&commands, CommandId::Next).enabled);
}

#[gpui::test]
async fn show_answer_before_answering_and_saving_statuses(cx: &mut TestAppContext) {
    let mut state = training_state(Some(card(Chess::default(), &[], None)));
    training_mut(&mut state).feedback = Some(PracticeFeedback::AnswerShown {
        moves: vec!["e4".to_owned()],
    });
    state.save = PracticeSaveState::Saving;
    let (fixture, visual) = open(cx, state);
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("Answer: e4."), "{tree}");
    assert!(
        tree.contains("The card will be asked again later."),
        "{tree}"
    );
    assert!(tree.contains("Saving progress…"), "{tree}");
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(command(&commands, CommandId::Next).enabled);
    assert!(!command(&commands, CommandId::ShowAnswer).enabled);

    let mut saved = fixture.state.borrow().clone().expect("state");
    saved.save = PracticeSaveState::Saved;
    set_state(&fixture, visual, Some(saved));
    assert!(visual.debug_bounds("practice-save-status").is_some());
    assert!(a11y(visual).contains("Progress saved."));

    let mut failed = fixture.state.borrow().clone().expect("state");
    failed.save = PracticeSaveState::Failed(Arc::new(PracticeError::Write {
        path: PathBuf::from("/data/progress.json"),
        source: io::Error::new(io::ErrorKind::PermissionDenied, "read-only"),
    }));
    set_state(&fixture, visual, Some(failed));
    let tree = a11y(visual);
    assert!(
        tree.contains("Could not write progress to /data/progress.json"),
        "{tree}"
    );
    assert!(
        tree.contains("Check the progress file and retry."),
        "{tree}"
    );
    assert!(visual.debug_bounds("practice-save-error").is_some());
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(command(&commands, CommandId::RetrySave).enabled);
    fixture.actions.borrow_mut().clear();
    click_debug(visual, "practice-button-RetrySave");
    assert_eq!(last_action(&fixture), Some(PracticeAction::RetrySave));
    let retry_width = visual
        .debug_bounds("practice-button-RetrySave")
        .expect("retry button")
        .size
        .width;
    assert!(
        f32::from(retry_width) < 220.0,
        "retry button stretched: {retry_width:?}"
    );
}

#[gpui::test]
async fn training_without_card_black_orientation_and_zero_hint_level(cx: &mut TestAppContext) {
    let e4 = after_moves(&["e4"]);
    let mut black = training_state(Some(card(e4, &["e4"], Some((Square::E2, Square::E4)))));
    black.color = Color::Black;
    training_mut(&mut black).hint = Some(Hint::Piece {
        roles: vec![PieceRole::Knight],
    });
    let (fixture, visual) = open(cx, black);
    draw(visual);
    assert_eq!(
        board_state(&fixture, visual).orientation,
        BoardOrientation::BlackBottom
    );
    let tree = a11y(visual);
    assert!(tree.contains("Line: 1. e4"), "{tree}");
    assert!(
        tree.contains("Black to move. Make your move on the board."),
        "{tree}"
    );
    assert!(tree.contains("Hint 0 of 3"), "{tree}");
    assert!(tree.contains("Move a piece: knight"), "{tree}");

    let empty = training_state(None);
    set_state(&fixture, visual, Some(empty));
    draw(visual);
    assert!(visual.debug_bounds("practice-training-empty").is_some());
    assert!(a11y(visual).contains("No cards are waiting to be practised."));
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(!command(&commands, CommandId::RevealHint).enabled);
    assert!(!command(&commands, CommandId::Next).enabled);
}

#[gpui::test]
async fn board_size_follows_view_bounds_not_the_window(cx: &mut TestAppContext) {
    let state = training_state(Some(card(Chess::default(), &[], None)));
    let (fixture, visual) = open(cx, state);
    visual.simulate_resize(size(px(420.0), px(700.0)));
    settle(visual);
    let side = board_state(&fixture, visual).side;
    assert!(side < 340.0, "board did not follow 420-wide view: {side}");
    assert!(side > 200.0, "board collapsed at 420-wide view: {side}");
    visual.simulate_resize(size(px(340.0), px(500.0)));
    settle(visual);
    let side = board_state(&fixture, visual).side;
    assert!(side < 250.0, "board did not follow 340-wide view: {side}");
    assert!(side > 160.0, "board collapsed at 340-wide view: {side}");
    draw(visual);
    let view = visual
        .debug_bounds("practice-openings-view")
        .expect("view bounds");
    let board = visual.debug_bounds("enter-move-hit").expect("board bounds");
    assert!(board.origin.x >= view.origin.x);
    assert!(board.origin.x + board.size.width <= view.origin.x + view.size.width);
}

#[gpui::test]
async fn keyboard_focus_and_enter_activate_training_actions(cx: &mut TestAppContext) {
    let state = training_state(Some(card(Chess::default(), &[], None)));
    let (fixture, visual) = open(cx, state);
    fixture.actions.borrow_mut().clear();
    for _ in 0..10 {
        visual.update(|window, cx| window.focus_next(cx));
        settle(visual);
        visual.simulate_keystrokes("enter");
        settle(visual);
        if !actions(&fixture).is_empty() {
            break;
        }
    }
    let performed = actions(&fixture);
    assert!(
        performed.contains(&PracticeAction::RevealHint)
            || performed.contains(&PracticeAction::ShowAnswer)
            || performed.contains(&PracticeAction::BackToOverview),
        "{performed:?}"
    );
}

#[gpui::test]
async fn training_shows_full_line_opponent_reply_and_ignores_shape_intent(cx: &mut TestAppContext) {
    let position = after_moves(&["e4", "e5", "Nf3"]);
    let mut state = training_state(Some(card(
        position,
        &["e4", "e5", "Nf3"],
        Some((Square::G1, Square::F3)),
    )));
    let (fixture, visual) = open(cx, state.clone());
    draw(visual);
    assert!(a11y(visual).contains("Line: 1. e4 e5 2. Nf3"));

    let training = training_mut(&mut state);
    training.feedback = Some(PracticeFeedback::Correct {
        played: Some("e4".to_owned()),
        opponent: Some("e5".to_owned()),
    });
    set_state(&fixture, visual, Some(state));
    let tree = a11y(visual);
    assert!(tree.contains("Correct: e4."), "{tree}");
    assert!(tree.contains("Opponent played e5."), "{tree}");

    fixture.actions.borrow_mut().clear();
    visual.update(|window, cx| {
        let weak = fixture.view.downgrade();
        crate::practice_openings::request_board_intent(
            &weak,
            &Intent::DrawCircle {
                square: Square::E4,
                color: ShapeColor::Yellow,
            },
            window,
            cx,
        );
    });
    settle(visual);
    assert!(actions(&fixture).is_empty());
}

#[gpui::test]
async fn correct_feedback_does_not_show_the_repeat_note(cx: &mut TestAppContext) {
    let mut state = training_state(Some(card(Chess::default(), &[], None)));
    training_mut(&mut state).feedback = Some(PracticeFeedback::Correct {
        played: Some("e4".to_owned()),
        opponent: None,
    });
    let (_fixture, visual) = open(cx, state);
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("Correct: e4."), "{tree}");
    assert!(
        !tree.contains("The card will be asked again later."),
        "correct feedback leaked repeat note: {tree}"
    );
    assert!(visual.debug_bounds("practice-feedback-repeat").is_none());
}

#[gpui::test]
async fn bounds_probe_refreshes_the_view_after_the_first_paint(cx: &mut TestAppContext) {
    let state = training_state(Some(card(Chess::default(), &[], None)));
    let (fixture, visual) = open(cx, state);
    visual.simulate_resize(size(px(420.0), px(700.0)));
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
        window.refresh();
    });
    visual.run_until_parked();
    assert!((board_state(&fixture, visual).side - 315.0).abs() < 0.01);
}

#[gpui::test]
async fn board_sizes_exactly_from_view_bounds_and_refresh_after_probe(cx: &mut TestAppContext) {
    let state = training_state(Some(card(Chess::default(), &[], None)));
    let (fixture, visual) = open(cx, state);
    for (width, height, expected) in [
        (420.0, 700.0, 315.0),
        (340.0, 500.0, 225.0),
        (420.0, 1200.0, 388.0),
        (900.0, 700.0, 572.0),
        (700.0, 700.0, 372.0),
        (900.0, 400.0, 368.0),
        (850.0, 450.0, 418.0),
    ] {
        visual.simulate_resize(size(px(width), px(height)));
        settle(visual);
        let side = board_state(&fixture, visual).side;
        assert!(
            (side - expected).abs() < 0.01,
            "at {width}x{height}: {side} != {expected}"
        );
    }
    visual.simulate_resize(size(px(420.0), px(700.0)));
    settle(visual);
    draw(visual);
    let bounds = visual
        .debug_bounds("practice-board-column")
        .expect("board column");
    let probe = visual.debug_bounds("practice-openings-view").expect("view");
    assert!(bounds.origin.x >= probe.origin.x);
}

#[gpui::test]
async fn training_layout_switches_at_the_exact_width_boundary(cx: &mut TestAppContext) {
    let state = training_state(Some(card(Chess::default(), &[], None)));
    let (_fixture, visual) = open(cx, state);
    visual.simulate_resize(size(px(700.0), px(700.0)));
    settle(visual);
    draw(visual);
    let board = visual
        .debug_bounds("practice-board-column")
        .expect("board column");
    let panel = visual
        .debug_bounds("practice-training-panel")
        .expect("panel");
    assert_eq!(board.origin.y, panel.origin.y);
    assert!(panel.origin.x > board.origin.x);
    visual.simulate_resize(size(px(699.0), px(700.0)));
    settle(visual);
    draw(visual);
    let board = visual
        .debug_bounds("practice-board-column")
        .expect("board column");
    let panel = visual
        .debug_bounds("practice-training-panel")
        .expect("panel");
    assert!(panel.origin.y > board.origin.y);
}
