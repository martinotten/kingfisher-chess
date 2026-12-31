//! Tests for game play.

use super::*;

#[gpui::test]
async fn game_shows_board_names_clocks_material_moves_and_status(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "Stockfish 17.1",
            "Engine",
            "Alice",
            "00:12.3",
            "Low time",
            "01:30",
            "+3",
            "White leads by 3 points",
            "1. e4 e5",
            "Move 1. e4 e5",
            "Black to move",
            "Take back",
            "Resign",
            "Abort",
            "Flip board",
        ],
    );
    assert!(visual.debug_bounds("enter-move-hit").is_some());
    assert!(visual.debug_bounds("play-clock-white").is_some());
    assert!(visual.debug_bounds("play-player-black").is_some());
    assert!(visual.debug_bounds("play-result").is_none());
    click(visual, "play-flip");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Flip))
    );
    let snapshot = fixture.tab.borrow().snapshot.clone().unwrap();
    let PlayScreen::Game(game) = snapshot.screen else {
        panic!("game expected");
    };
    assert_eq!(game.bottom, Color::White);
    assert!(focused_is_board(&fixture.view, visual));
}

#[gpui::test]
async fn game_board_click_plays_person_move_and_focus_stays_on_board(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(active_game()), OpenOptions::default());
    let board = bounds(visual, "enter-move-hit");
    let side = f32::from(board.size.width);
    let geometry = BoardGeometry::new(side, BoardOrientation::WhiteBottom);
    let square_point = |name: &str| {
        let square: Square = name.parse().unwrap_or(Square::A1);
        let (x, y) = geometry.square_center(square).unwrap_or((0.0, 0.0));
        point(board.origin.x + px(x), board.origin.y + px(y))
    };
    click_point(visual, square_point("e2"));
    click_point(visual, square_point("e4"));
    let moves: Vec<PlayAction> = fixture
        .tab
        .borrow()
        .actions
        .iter()
        .filter(|action| matches!(action, PlayAction::PlayMove(_)))
        .cloned()
        .collect();
    assert_eq!(moves.len(), 1);
    let PlayAction::PlayMove(mv) = moves[0] else {
        panic!("move expected");
    };
    assert_eq!(mv.from(), Some(Square::E2));
    assert_eq!(mv.to(), Square::E4);
    assert!(focused_is_board(&fixture.view, visual));
}

#[gpui::test]
async fn game_takeback_abort_and_premove_controls_send_actions(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    click(visual, "play-takeback");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::TakeBack))
    );
    assert!(focused_is_board(&fixture.view, visual));
    click(visual, "play-abort");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Abort))
    );
    assert!(focused_is_board(&fixture.view, visual));
    let mut premove_snapshot = active_game();
    let PlayScreen::Game(game) = &mut premove_snapshot.screen else {
        panic!("game expected");
    };
    game.black.name = "Alice".into();
    game.white.name = "Stockfish 17.1".into();
    game.white.engine = true;
    game.bottom = Color::Black;
    game.state = GameState::EngineThinking {
        side: Color::White,
        paused: None,
    };
    game.premove_allowed = true;
    game.resign_side = Some(Color::Black);
    let (fixture, visual) = open(cx, Some(premove_snapshot), OpenOptions::default());
    let board = bounds(visual, "enter-move-hit");
    let side = f32::from(board.size.width);
    let geometry = BoardGeometry::new(side, BoardOrientation::BlackBottom);
    let square_point = |name: &str| {
        let square: Square = name.parse().unwrap_or(Square::A1);
        let (x, y) = geometry.square_center(square).unwrap_or((0.0, 0.0));
        point(board.origin.x + px(x), board.origin.y + px(y))
    };
    click_point(visual, square_point("e7"));
    click_point(visual, square_point("e5"));
    assert!(fixture.tab.borrow().actions.iter().any(|action| {
        matches!(action, PlayAction::QueuePremove(uci) if uci.to_string() == "e7e5")
    }));
    let tree = a11y(visual);
    assert_contains(&tree, &["Premove: e7e5", "Cancel premove"]);
    click(visual, "play-cancel-premove");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::CancelPremove))
    );
    assert!(focused_is_board(&fixture.view, visual));
}

#[gpui::test]
async fn engine_failure_shows_message_and_offers_restart_and_end(cx: &mut TestAppContext) {
    let mut snapshot = active_game();
    let PlayScreen::Game(game) = &mut snapshot.screen else {
        panic!("game expected");
    };
    game.white.name = "Stockfish 17.1".into();
    game.white.engine = true;
    game.state = GameState::EngineThinking {
        side: Color::White,
        paused: Some(EngineFailure::Engine(EngineError::Silent)),
    };
    game.resign_side = Some(Color::Black);
    let (fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "Stockfish 17.1: engine failed",
            "The engine did not answer in time.",
            "Restart the engine or end the game.",
            "Restart engine",
            "End game",
        ],
    );
    click(visual, "play-restart-engine");
    assert!(fixture.tab.borrow().actions.iter().any(|action| matches!(
        action,
        PlayAction::ResolveFailure(EngineFailureChoice::Restart)
    )));
    assert!(focused_is_board(&fixture.view, visual));
    let mut snapshot = active_game();
    let PlayScreen::Game(game) = &mut snapshot.screen else {
        panic!("game expected");
    };
    game.white.name = "Stockfish 17.1".into();
    game.white.engine = true;
    game.state = GameState::EngineThinking {
        side: Color::White,
        paused: Some(EngineFailure::IllegalMove {
            text: "e2e5".into(),
        }),
    };
    let (fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["The engine returned an illegal move: e2e5"]);
    click(visual, "play-end-game");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::ResolveFailure(EngineFailureChoice::End)))
    );
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &["Black wins", "Engine failure", "Analyse", "Play again"],
    );
}

#[gpui::test]
async fn finished_game_shows_result_reason_and_actions(cx: &mut TestAppContext) {
    let (fixture, visual) = open(
        cx,
        Some(finished_game(GameResult::WhiteWins(WinReason::Checkmate))),
        OpenOptions::default(),
    );
    let tree = a11y(visual);
    assert_contains(&tree, &["White wins", "Checkmate", "Analyse", "Play again"]);
    assert!(!fixture.view.read_with(visual, |view, _| {
        view.commands(Language::English)
            .iter()
            .find(|item| item.id == CommandId::TakeBack)
            .map(|item| item.enabled)
            .unwrap_or(true)
    }));
    click(visual, "play-play-again");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::PlayAgain))
    );
    assert!(focused_is_board(&fixture.view, visual));
    let snapshot = fixture.tab.borrow().snapshot.clone().unwrap();
    assert_eq!(snapshot.session, PlaySessionId::new(2));
    let tree = a11y(visual);
    assert_contains(&tree, &["White to move", "No moves yet."]);

    let (fixture, visual) = open(
        cx,
        Some(finished_game(GameResult::WhiteWins(WinReason::Checkmate))),
        OpenOptions::default(),
    );
    click(visual, "play-analyse");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Analyse))
    );
    let tree = a11y(visual);
    assert_contains(&tree, &["Set up a game"]);
}

#[gpui::test]
async fn abort_shows_aborted_result_and_play_again_restarts(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(active_game()), OpenOptions::default());
    click(visual, "play-abort");
    let tree = a11y(visual);
    assert_contains(&tree, &["Game aborted", "The game was aborted."]);
    click(visual, "play-play-again");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::PlayAgain))
    );
}

#[gpui::test]
async fn keyboard_f_flips_the_board_and_is_ignored_in_setup(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(active_game()), OpenOptions::default());
    visual.simulate_keystrokes("f");
    draw(visual);
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Flip))
    );
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    visual.simulate_keystrokes("f");
    draw(visual);
    assert!(
        !fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Flip))
    );
    let wrapper = bounds(visual, "play-first-name-wrap");
    let target = point(
        wrapper.origin.x + wrapper.size.width / 2.0,
        wrapper.origin.y + wrapper.size.height - px(24.0),
    );
    visual.simulate_click(target, Modifiers::none());
    draw(visual);
    visual.simulate_keystrokes("f");
    draw(visual);
    assert_eq!(setup_form(&fixture).first.name, "f");
    let (fixture, visual) = open(cx, Some(active_game()), OpenOptions::default());
    for stroke in ["x", "ctrl-f", "alt-f", "shift-f", "cmd-f", "fn-f"] {
        visual.simulate_keystrokes(stroke);
        draw(visual);
    }
    visual.simulate_keystrokes("space");
    draw(visual);
    visual.simulate_keystrokes("f");
    draw(visual);
    assert!(
        !fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Flip))
    );
}

#[gpui::test]
async fn action_error_is_shown_and_can_be_dismissed(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    fixture.tab.borrow_mut().error = Some(PlayError::GameOver);
    click(visual, "play-takeback");
    let tree = a11y(visual);
    assert_contains(&tree, &["The game is already over.", "Dismiss"]);
    click(visual, "play-action-error-dismiss");
    assert!(visual.debug_bounds("play-action-error").is_none());
}

#[gpui::test]
async fn game_tab_order_reaches_board_and_buttons(cx: &mut TestAppContext) {
    let (_fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["\"role\": \"Button\"", "Chess board"]);
    let mut seen = BTreeSet::new();
    visual.update(|window, cx| {
        for _ in 0..12 {
            window.focus_next(cx);
            if let Some(focused) = window.focused(cx) {
                seen.insert(format!("{focused:?}"));
            }
        }
    });
    assert!(seen.len() >= 5, "visited only {} stops", seen.len());
}

#[gpui::test]
async fn game_shows_setting_up_thinking_no_clock_and_black_material(cx: &mut TestAppContext) {
    let mut game = base_game(GameState::SettingUp);
    game.white_clock = None;
    game.black_clock = None;
    game.material = MaterialPoints(-2);
    game.resign_side = None;
    let (_fixture, visual) = open(cx, Some(game_snapshot(1, game)), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "Getting ready…",
            "No clock",
            "+2",
            "Black leads by 2 points (+2)",
        ],
    );
    let mut game = base_game(GameState::EngineThinking {
        side: Color::White,
        paused: None,
    });
    game.white.name = "Stockfish 17.1".into();
    game.white.engine = true;
    game.resign_side = Some(Color::Black);
    let (_fixture, visual) = open(cx, Some(game_snapshot(1, game)), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["Stockfish 17.1 is thinking…"]);
}

#[gpui::test]
async fn board_intents_outside_turns_are_ignored(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(active_game()), OpenOptions::default());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.handle_intent(
                &crate::enter_move::Intent::QueuePremove(crate::enter_move::Premove::new(
                    Square::E7,
                    Square::E5,
                    None,
                )),
                window,
                cx,
            );
            view.handle_intent(
                &crate::enter_move::Intent::DrawCircle {
                    square: Square::E4,
                    color: crate::draw_board::ShapeColor::Green,
                },
                window,
                cx,
            );
        });
    });
    assert!(
        !fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::QueuePremove(_)))
    );
    let mut snapshot = active_game();
    if let PlayScreen::Game(game) = &mut snapshot.screen {
        game.state = GameState::EngineThinking {
            side: Color::Black,
            paused: None,
        };
        game.premove_allowed = true;
        game.resign_side = Some(Color::White);
    }
    let (fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            let mv = shakmaty::Move::Normal {
                role: shakmaty::Role::Pawn,
                from: Square::E2,
                capture: None,
                to: Square::E4,
                promotion: None,
            };
            view.handle_intent(&crate::enter_move::Intent::Move(mv), window, cx);
        });
    });
    assert!(
        !fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::PlayMove(_)))
    );
    let mut snapshot = active_game();
    if let PlayScreen::Game(game) = &mut snapshot.screen {
        game.state = GameState::EngineThinking {
            side: Color::Black,
            paused: None,
        };
        game.premove_allowed = false;
        game.resign_side = Some(Color::White);
    }
    let (fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.handle_intent(
                &crate::enter_move::Intent::QueuePremove(crate::enter_move::Premove::new(
                    Square::E7,
                    Square::E5,
                    None,
                )),
                window,
                cx,
            );
        });
    });
    assert!(
        !fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::QueuePremove(_)))
    );
}

#[gpui::test]
async fn dismiss_and_press_keys_resign_without_open_dialog(cx: &mut TestAppContext) {
    let (_fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    visual.simulate_keystrokes("escape");
    draw(visual);
    assert!(visual.debug_bounds("play-resign-dialog").is_none());
}

#[gpui::test]
async fn settle_and_resign_edge_cases_are_safe(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(active_game()), OpenOptions::default());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.cancel_dialog(window, cx);
            view.confirm_dialog(window, cx);
        });
    });
    assert!(fixture.tab.borrow().actions.is_empty());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.open_dialog(ConfirmDialog::Resign, window, cx)
        });
    });
    draw(visual);
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.open_dialog(ConfirmDialog::Resign, window, cx)
        });
    });
    assert!(visual.debug_bounds("play-resign-dialog").is_some());
}

#[gpui::test]
async fn actions_cover_disabled_commands_none_snapshots_and_second_engine(cx: &mut TestAppContext) {
    let mut form = SetupForm::default();
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::Second,
        binary: Some(EngineBinary::new("/missing")),
    });
    let (fixture, visual) = open(cx, Some(setup_snapshot(form)), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["This engine is not installed any more."]);
    click(visual, "play-start-game");
    assert!(visual.debug_bounds("play-start-summary").is_some());
    fixture.tab.borrow_mut().error = Some(PlayError::GameOver);
    click(visual, "play-second-engine-1");
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.action_error.is_some())
    );
    fixture.tab.borrow_mut().snapshot = None;
    click(visual, "play-colours-swap");
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().is_none())
    );
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.execute_command(CommandId::StartGame, window, cx);
        });
    });
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::StartGame))
    );
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.execute_command(CommandId::InstallEngine, window, cx);
            view.start_game(window, cx);
        });
    });
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[PlayEvent::InstallEngine]
    );
    let (fixture, visual) = open(cx, Some(active_game()), OpenOptions::default());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.execute_command(CommandId::StartGame, window, cx);
            view.start_game(window, cx);
            view.execute_command(CommandId::CancelPremove, window, cx);
        });
    });
    assert!(fixture.tab.borrow().actions.is_empty());
    fixture.tab.borrow_mut().snapshot = None;
    fixture.view.update(visual, |view, cx| view.reload(cx));
    visual.update(|window, cx| {
        fixture
            .view
            .update(cx, |view, cx| view.start_game(window, cx));
    });
}

#[gpui::test]
async fn final_game_play_again_resets_move_list_and_input_text_covers_fields(
    cx: &mut TestAppContext,
) {
    let mut snap = running_game();
    if let PlayScreen::Game(game) = &mut snap.screen {
        game.state = GameState::Over(GameResult::WhiteWins(WinReason::Resignation));
        game.resign_side = None;
        game.next_clock_change = None;
    }
    let (fixture, visual) = open(cx, Some(snap), OpenOptions::default());
    click(visual, "play-play-again");
    let snapshot = fixture.tab.borrow().snapshot.clone().unwrap();
    assert_eq!(snapshot.session, PlaySessionId::new(2));
    let tree = a11y(visual);
    assert_contains(&tree, &["No moves yet."]);
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    click(visual, "play-second-engine");
    click(visual, "play-second-strength-nodes");
    type_into(visual, "play-second-strength-wrap", "42");
    fixture.view.read_with(visual, |view, cx| {
        for field in [
            FieldInput::FirstName,
            FieldInput::FirstStrength,
            FieldInput::FirstClockInitial,
            FieldInput::FirstClockIncrement,
            FieldInput::SecondName,
            FieldInput::SecondStrength,
            FieldInput::SecondClockInitial,
            FieldInput::SecondClockIncrement,
            FieldInput::Fen,
            FieldInput::BookPath,
            FieldInput::BookMaxPlies,
        ] {
            let _ = view.inputs.text(field, cx);
        }
        let _ = view.focus_handle(cx);
    });
    click(visual, "play-different-clocks");
    type_into(visual, "play-first-clock-initial-wrap", "30");
    type_into(visual, "play-first-clock-increment-wrap", "1");
    type_into(visual, "play-second-clock-initial-wrap", "45");
    type_into(visual, "play-second-clock-increment-wrap", "3");
    let form = setup_form(&fixture);
    assert!(form.first.name.is_empty());
    assert_eq!(
        form.first.clock,
        ClockForm::Timed {
            initial_minutes: "30".into(),
            increment_seconds: "1".into()
        }
    );
    assert_eq!(
        form.second.clock,
        ClockForm::Timed {
            initial_minutes: "45".into(),
            increment_seconds: "3".into()
        }
    );
}

#[gpui::test]
async fn two_people_can_offer_accept_claim_draw_and_confirm_abort(cx: &mut TestAppContext) {
    let (_fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    click(visual, "play-offer-draw");
    assert!(visual.debug_bounds("play-draw-dialog").is_some());
    let tree = a11y(visual);
    assert_contains(&tree, &["Offer a draw?", "Offer draw", "Cancel"]);
    click(visual, "play-draw-cancel");
    assert!(visual.debug_bounds("play-draw-dialog").is_none());
    click(visual, "play-offer-draw");
    click(visual, "play-draw-confirm");
    let (fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    click(visual, "play-offer-draw");
    click(visual, "play-draw-confirm");
    let snapshot = fixture.tab.borrow().snapshot.clone().unwrap();
    let PlayScreen::Game(game) = snapshot.screen else {
        panic!("game expected");
    };
    assert_eq!(game.draw_offer, Some(Color::White));
    let tree = a11y(visual);
    assert_contains(&tree, &["White offered a draw.", "Accept draw"]);
    click(visual, "play-accept-draw");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::AcceptDraw))
    );
    let tree = a11y(visual);
    assert_contains(&tree, &["Draw", "Draw agreement"]);

    let mut claim = running_game();
    if let PlayScreen::Game(game) = &mut claim.screen {
        game.claimable_draw = Some(DrawReason::ThreefoldRepetition);
        game.can_offer_draw = false;
        game.abort_asks = true;
    }
    let (fixture, visual) = open(cx, Some(claim), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["Claim draw (Threefold repetition)"]);
    click(visual, "play-claim-draw");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::ClaimDraw))
    );
    let tree = a11y(visual);
    assert_contains(&tree, &["Draw", "Threefold repetition"]);

    let mut abort = running_game();
    if let PlayScreen::Game(game) = &mut abort.screen {
        game.abort_asks = true;
    }
    let (fixture, visual) = open(cx, Some(abort), OpenOptions::default());
    click(visual, "play-abort");
    assert!(visual.debug_bounds("play-abort-dialog").is_some());
    let tree = a11y(visual);
    assert_contains(&tree, &["Abort the game?", "Both sides have moved."]);
    click(visual, "play-abort-cancel");
    assert!(
        !fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Abort))
    );
    click(visual, "play-abort");
    click(visual, "play-abort-confirm");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Abort))
    );
}

#[gpui::test]
async fn empty_player_names_show_translated_placeholders(cx: &mut TestAppContext) {
    let mut snapshot = active_game();
    if let PlayScreen::Game(game) = &mut snapshot.screen {
        game.white.name.clear();
        game.black.name = "   ".into();
    }
    let (_fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "White player",
            "Black player",
            "White player (Player)",
            "Black player (Player)",
        ],
    );
}

#[gpui::test]
async fn moves_are_paired_and_black_start_shows_ellipsis(cx: &mut TestAppContext) {
    let mut snapshot = active_game();
    if let PlayScreen::Game(game) = &mut snapshot.screen {
        game.moves = Arc::new(vec![
            MoveSnapshot {
                side: Color::Black,
                number: 1,
                san: "e5".into(),
            },
            MoveSnapshot {
                side: Color::White,
                number: 2,
                san: "Nf3".into(),
            },
            MoveSnapshot {
                side: Color::Black,
                number: 2,
                san: "Nc6".into(),
            },
            MoveSnapshot {
                side: Color::White,
                number: 3,
                san: "Bb5".into(),
            },
        ]);
    }
    let (fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &["1... e5", "2. Nf3 Nc6", "3. Bb5", "Move 2. Nf3 Nc6"],
    );
    assert!(visual.debug_bounds("play-move-0").is_some());
    assert!(visual.debug_bounds("play-move-1").is_some());
    assert!(visual.debug_bounds("play-move-2").is_some());
    assert_eq!(aria_selected(visual, "play-move-2"), Some(true));
    assert_eq!(aria_selected(visual, "play-move-1"), Some(false));
    fixture.view.update(visual, |view, cx| {
        view.move_rows.push(MoveRow {
            number: 9,
            white: None,
            black: None,
        });
        let _ = view.render_move_row(3, cx);
    });
    let mut updated = fixture.tab.borrow().snapshot.clone().unwrap();
    if let PlayScreen::Game(game) = &mut updated.screen {
        game.moves = Arc::new(vec![
            MoveSnapshot {
                side: Color::White,
                number: 1,
                san: "e4".into(),
            },
            MoveSnapshot {
                side: Color::Black,
                number: 1,
                san: "e5".into(),
            },
            MoveSnapshot {
                side: Color::White,
                number: 2,
                san: "Nf3".into(),
            },
            MoveSnapshot {
                side: Color::Black,
                number: 2,
                san: "Nc6".into(),
            },
        ]);
    }
    fixture
        .view
        .update(visual, |view, cx| view.install_snapshot(&updated, cx));
    draw(visual);
}

#[gpui::test]
async fn move_list_aligns_white_and_black_columns(cx: &mut TestAppContext) {
    let mut snapshot = active_game();
    if let PlayScreen::Game(game) = &mut snapshot.screen {
        game.moves = Arc::new(vec![
            MoveSnapshot {
                side: Color::White,
                number: 1,
                san: "e4".into(),
            },
            MoveSnapshot {
                side: Color::Black,
                number: 1,
                san: "e5".into(),
            },
            MoveSnapshot {
                side: Color::White,
                number: 2,
                san: "Nf3".into(),
            },
            MoveSnapshot {
                side: Color::Black,
                number: 2,
                san: "Nc6".into(),
            },
        ]);
    }
    let (_fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    let number0 = bounds(visual, "play-move-0-number");
    let number1 = bounds(visual, "play-move-1-number");
    let white0 = bounds(visual, "play-move-0-white");
    let white1 = bounds(visual, "play-move-1-white");
    let black0 = bounds(visual, "play-move-0-black");
    let black1 = bounds(visual, "play-move-1-black");
    assert_eq!(number0.origin.x, number1.origin.x);
    assert_eq!(white0.origin.x, white1.origin.x);
    assert_eq!(black0.origin.x, black1.origin.x);
    assert!(
        f32::from(black0.origin.x) >= f32::from(white0.origin.x) + 80.0,
        "black column must start after the white column"
    );
}

#[gpui::test]
async fn material_zero_shows_no_advantage_badge(cx: &mut TestAppContext) {
    let snapshot = active_game();
    let (_fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    assert!(visual.debug_bounds("play-material-white").is_none());
    assert!(visual.debug_bounds("play-material-black").is_none());
    let tree = a11y(visual);
    assert!(!tree.contains("leads by"));
}

#[gpui::test]
async fn game_session_changes_request_board_focus_and_same_session_reload_does_not(
    cx: &mut TestAppContext,
) {
    use gpui::AppContext as _;
    install(cx, false);
    let initial_tab = Rc::new(RefCell::new(TabState::new(Some(active_game()))));
    let initial_access = access(Rc::clone(&initial_tab));
    let empty = cx.add_empty_window();
    let initial_view = empty.update(|_, cx| cx.new(|cx| PlayEngineView::new(initial_access, cx)));
    assert!(
        initial_view.read_with(empty, |view, _| view.pending_focus_board),
        "initial game snapshot must focus the board"
    );

    let (fixture, visual) = open(cx, Some(active_game()), OpenOptions::default());
    assert!(focused_is_board(&fixture.view, visual));
    let other = fixture
        .view
        .read_with(visual, |view, _| view.view_focus.clone());
    visual.update(|window, cx| window.focus(&other, cx));
    assert!(!focused_is_board(&fixture.view, visual));
    fixture.view.update(visual, |view, cx| view.reload(cx));
    assert!(
        !focused_is_board(&fixture.view, visual),
        "same session reload must not steal focus"
    );
    let mut next = active_game();
    next.session = PlaySessionId::new(2);
    fixture.tab.borrow_mut().snapshot = Some(next);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    assert!(
        focused_is_board(&fixture.view, visual),
        "new game session must focus the board"
    );
}

#[gpui::test]
async fn move_rows_update_when_moves_grow_shrink_and_change(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    assert_eq!(fixture.view.read_with(visual, |view, _| view.list_len), 1);
    let mut grown = running_game();
    if let PlayScreen::Game(game) = &mut grown.screen {
        game.moves = Arc::new(ply_moves(4));
    }
    fixture.tab.borrow_mut().snapshot = Some(grown);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    draw(visual);
    assert_eq!(fixture.view.read_with(visual, |view, _| view.list_len), 2);
    let tree = a11y(visual);
    assert_contains(&tree, &["1. Nf3 Nf3", "2. Nf3 Nf3"]);
    let mut changed = running_game();
    if let PlayScreen::Game(game) = &mut changed.screen {
        game.moves = Arc::new(vec![
            MoveSnapshot {
                side: Color::White,
                number: 1,
                san: "d4".into(),
            },
            MoveSnapshot {
                side: Color::Black,
                number: 1,
                san: "d5".into(),
            },
        ]);
    }
    fixture.tab.borrow_mut().snapshot = Some(changed);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    draw(visual);
    let tree = a11y(visual);
    assert_contains(&tree, &["1. d4 d5"]);
    let mut shrunk = running_game();
    if let PlayScreen::Game(game) = &mut shrunk.screen {
        game.moves = Arc::new(Vec::new());
    }
    fixture.tab.borrow_mut().snapshot = Some(shrunk);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    draw(visual);
    assert_eq!(fixture.view.read_with(visual, |view, _| view.list_len), 0);
    assert!(visual.debug_bounds("play-move-0").is_none());
}

#[gpui::test]
async fn premove_snapshot_draws_shapes_on_the_board(cx: &mut TestAppContext) {
    use crate::draw_board::ShapeColor;
    let mut snapshot = active_game();
    if let PlayScreen::Game(game) = &mut snapshot.screen {
        game.state = GameState::EngineThinking {
            side: Color::White,
            paused: None,
        };
        game.premove_allowed = true;
        game.premove = Some("e7e5".parse().expect("uci"));
        game.bottom = Color::Black;
    }
    let (fixture, _visual) = open(cx, Some(snapshot), OpenOptions::default());
    fixture.view.read_with(_visual, |view, _| {
        let state = view.board_state.as_ref().expect("board state");
        assert_eq!(state.circles.len(), 2);
        assert_eq!(state.arrows.len(), 1);
        assert_eq!(state.circles[0].square, Square::E7);
        assert_eq!(state.circles[1].square, Square::E5);
        assert_eq!(state.arrows[0].from, Square::E7);
        assert_eq!(state.arrows[0].to, Square::E5);
        assert_eq!(state.circles[0].color, ShapeColor::Yellow);
        assert_eq!(state.orientation, BoardOrientation::BlackBottom);
        assert!(!state.read_only);
    });
}

#[gpui::test]
async fn move_entry_keeps_f_from_flipping_the_board(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(active_game()), OpenOptions::default());
    visual.simulate_keystrokes("space");
    draw(visual);
    assert!(
        fixture
            .view
            .read_with(visual, |view, cx| view.board.read(cx).is_entering())
    );
    visual.simulate_keystrokes("f");
    draw(visual);
    assert!(
        !fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::Flip))
    );
}

#[gpui::test]
async fn move_numbers_show_black_start_and_fen_move_number(cx: &mut TestAppContext) {
    let mut black_start = active_game();
    let PlayScreen::Game(game) = &mut black_start.screen else {
        panic!("game expected");
    };
    game.moves = Arc::new(vec![
        MoveSnapshot {
            side: Color::Black,
            number: 1,
            san: "e5".into(),
        },
        MoveSnapshot {
            side: Color::White,
            number: 2,
            san: "Nf3".into(),
        },
        MoveSnapshot {
            side: Color::Black,
            number: 2,
            san: "Nc6".into(),
        },
    ]);
    let tree = {
        let (_fixture, visual) = open(cx, Some(black_start), OpenOptions::default());
        let tree = a11y(visual);
        assert!(tree.contains("\"label\": \"1...\""), "{tree}");
        assert!(tree.contains("\"label\": \"2.\""), "{tree}");
        tree
    };
    assert!(tree.contains("Move 2. Nf3 Nc6"), "{tree}");

    let mut fen_game = active_game();
    let PlayScreen::Game(game) = &mut fen_game.screen else {
        panic!("game expected");
    };
    game.position = shakmaty::fen::Fen::from_ascii(b"4k3/8/8/8/8/8/8/4K3 b - - 0 17")
        .expect("fen")
        .into_position::<Chess>(shakmaty::CastlingMode::Standard)
        .expect("position");
    game.moves = Arc::new(vec![
        MoveSnapshot {
            side: Color::Black,
            number: 17,
            san: "e5".into(),
        },
        MoveSnapshot {
            side: Color::White,
            number: 18,
            san: "Nf3".into(),
        },
        MoveSnapshot {
            side: Color::Black,
            number: 18,
            san: "Nc6".into(),
        },
    ]);
    let (_fixture, visual) = open(cx, Some(fen_game), OpenOptions::default());
    let tree = a11y(visual);
    assert!(tree.contains("\"label\": \"17...\""), "{tree}");
    assert!(tree.contains("\"label\": \"18.\""), "{tree}");
}

#[gpui::test]
async fn escape_and_the_right_button_give_a_premove_up(cx: &mut TestAppContext) {
    let mut snapshot = running_with_premove();
    if let PlayScreen::Game(game) = &mut snapshot.screen {
        game.state = GameState::EngineThinking {
            side: Color::White,
            paused: None,
        };
        game.premove_allowed = true;
    }
    let cancelled = |fixture: &Fixture| {
        let tab = fixture.tab.borrow();
        let actions = tab.actions.iter();
        actions
            .filter(|action| matches!(action, PlayAction::CancelPremove))
            .count()
    };
    let (fixture, visual) = open(cx, Some(snapshot.clone()), OpenOptions::default());
    visual.simulate_keystrokes("shift-escape");
    assert_eq!(cancelled(&fixture), 0);
    visual.simulate_keystrokes("escape");
    draw(visual);
    assert_eq!(cancelled(&fixture), 1);
    // Without a premove the key is left to others.
    visual.simulate_keystrokes("escape");
    assert_eq!(cancelled(&fixture), 1);

    let (fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    let at = bounds(visual, "enter-move-hit").center();
    let none = Modifiers::none();
    for _ in 0..2 {
        visual.simulate_mouse_down(at, gpui::MouseButton::Right, none);
        visual.simulate_mouse_up(at, gpui::MouseButton::Right, none);
        draw(visual);
        assert_eq!(cancelled(&fixture), 1);
    }
}
