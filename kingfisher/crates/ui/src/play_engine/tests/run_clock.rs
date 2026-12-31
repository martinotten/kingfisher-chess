//! Tests for clock.

use super::*;

#[gpui::test]
async fn clock_redraws_only_at_the_next_visible_digit(cx: &mut TestAppContext) {
    let tab = Rc::new(RefCell::new(TabState::new(Some(running_game()))));
    {
        let mut state = tab.borrow_mut();
        state.tick = Some(Box::new(|snapshot| {
            if let PlayScreen::Game(game) = &mut snapshot.screen {
                if let Some(white) = &mut game.white_clock {
                    white.remaining = Millis(12_000);
                    white.text = "00:12.0".into();
                }
                game.next_clock_change = Some(Millis(1000));
            }
        }));
    }
    let fixture = open_existing(cx, Rc::clone(&tab), OpenOptions::default());
    assert_eq!(tick_count(&fixture.tab), 0);
    visual_advance(fixture.visual, Duration::from_millis(99));
    assert_eq!(tick_count(&fixture.tab), 0);
    visual_advance(fixture.visual, Duration::from_millis(1));
    assert_eq!(tick_count(&fixture.tab), 1);
    let snapshot = fixture.tab.borrow().snapshot.clone().unwrap();
    let PlayScreen::Game(game) = snapshot.screen else {
        panic!("game expected");
    };
    assert_eq!(game.white_clock.unwrap().text, "00:12.0");
    visual_advance(fixture.visual, Duration::from_millis(999));
    assert_eq!(tick_count(&fixture.tab), 1);
    visual_advance(fixture.visual, Duration::from_millis(1));
    assert_eq!(tick_count(&fixture.tab), 2);
}

#[gpui::test]
async fn a_person_hears_once_a_game_that_time_runs_out(cx: &mut TestAppContext) {
    let tab = Rc::new(RefCell::new(TabState::new(Some(running_game()))));
    let fixture = open_existing(cx, Rc::clone(&tab), OpenOptions::default());
    let events = Rc::new(RefCell::new(Vec::new()));
    let heard = Rc::clone(&events);
    fixture.view.update(fixture.visual, |view, _| {
        view.set_event_handler(move |event, _| heard.borrow_mut().push(event));
    });
    // White is an engine and low already; only Black is a person.
    for (session, low, warned) in [
        (1, false, false),
        (1, true, true),
        (1, false, false),
        (1, true, false),
        (2, false, false),
        (2, true, true),
    ] {
        let mut next = running_game();
        next.session = PlaySessionId::new(session);
        if let PlayScreen::Game(game) = &mut next.screen {
            game.black_clock.as_mut().unwrap().low = low;
        }
        tab.borrow_mut().snapshot = Some(next);
        events.borrow_mut().clear();
        fixture
            .view
            .update(fixture.visual, |view, cx| view.reload(cx));
        let heard = events.borrow().contains(&PlayEvent::ClockLow);
        assert_eq!(heard, warned, "game {session}, low: {low}");
    }
}

#[gpui::test]
async fn old_clock_timer_is_ignored_after_a_new_game_session(cx: &mut TestAppContext) {
    let tab = Rc::new(RefCell::new(TabState::new(Some(running_game()))));
    let fixture = open_existing(cx, Rc::clone(&tab), OpenOptions::default());
    let mut next = running_game();
    next.session = PlaySessionId::new(2);
    if let PlayScreen::Game(game) = &mut next.screen {
        game.next_clock_change = Some(Millis(1000));
    }
    tab.borrow_mut().snapshot = Some(next);
    fixture
        .view
        .update(fixture.visual, |view, cx| view.reload(cx));
    draw(fixture.visual);
    visual_advance(fixture.visual, Duration::from_millis(100));
    assert_eq!(tick_count(&tab), 0);
}

#[gpui::test]
async fn clock_due_handles_missing_sessions_screens_and_empty_tab(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, None, OpenOptions::default());
    visual.update(|_window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.clock_due(PlaySessionId::new(1), cx);
        });
    });
    let setup = default_setup();
    fixture.tab.borrow_mut().snapshot = Some(setup);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    visual.update(|_window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.clock_due(PlaySessionId::new(1), cx);
        });
    });
    let mut paused = paused_game();
    if let PlayScreen::Game(game) = &mut paused.screen {
        game.next_clock_change = None;
    }
    fixture.tab.borrow_mut().snapshot = Some(paused);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    visual.update(|_window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.clock_due(PlaySessionId::new(1), cx);
        });
    });
    let running = running_game();
    fixture.tab.borrow_mut().snapshot = Some(running);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    visual.update(|_window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.clock_due(PlaySessionId::new(99), cx);
        });
    });
    assert_eq!(tick_count(&fixture.tab), 0);
    fixture.tab.borrow_mut().snapshot = None;
    visual.update(|_window, cx| {
        fixture.view.update(cx, |view, cx| {
            view.clock_due(PlaySessionId::new(1), cx);
        });
    });
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().is_none())
    );
}

#[gpui::test]
async fn clock_tick_keeps_400_ply_notation_and_is_fast(cx: &mut TestAppContext) {
    let mut snapshot = running_game();
    if let PlayScreen::Game(game) = &mut snapshot.screen {
        game.moves = Arc::new(ply_moves(400));
        game.next_clock_change = Some(Millis(100));
        game.state = GameState::WhoseTurn(Color::White);
    }
    let mut tab = TabState::new(Some(snapshot));
    let mut text_step = 0;
    tab.tick = Some(Box::new(move |snapshot| {
        text_step += 1;
        if let PlayScreen::Game(game) = &mut snapshot.screen {
            if let Some(clock) = &mut game.white_clock {
                clock.text = format!("00:12.{text_step}");
            }
            game.next_clock_change = Some(Millis(100));
        }
    }));
    let tab = Rc::new(RefCell::new(tab));
    let fixture = open_existing(cx, Rc::clone(&tab), OpenOptions::default());
    draw(fixture.visual);
    let before_rows = fixture
        .view
        .read_with(fixture.visual, |view, _| view.move_rows.clone());
    let before_source = fixture
        .view
        .read_with(fixture.visual, |view, _| view.moves_source.clone());
    assert_eq!(before_rows.len(), 200);
    let started = std::time::Instant::now();
    fixture.visual.update(|_, cx| {
        for _ in 0..20 {
            fixture.view.update(cx, |view, cx| {
                view.clock_due(PlaySessionId::new(1), cx);
            });
        }
    });
    let per_tick = started.elapsed() / 20;
    eprintln!("play 400-ply clock tick took {per_tick:?}");
    // Coverage instrumentation inflates wall time; the notation cache assertions
    // below are the regression guard while normal runs stay well under 0.5 ms.
    assert!(
        per_tick < Duration::from_millis(5),
        "clock tick took {per_tick:?}"
    );
    let after_rows = fixture
        .view
        .read_with(fixture.visual, |view, _| view.move_rows.clone());
    assert_eq!(before_rows, after_rows);
    fixture.view.read_with(fixture.visual, |view, _| {
        assert!(std::sync::Arc::ptr_eq(
            view.moves_source.as_ref().unwrap(),
            before_source.as_ref().unwrap()
        ));
    });
    let clock = fixture.view.read_with(fixture.visual, |view, cx| {
        view.white_clock.read(cx).face().cloned()
    });
    assert_eq!(clock.unwrap().text, "00:12.20");
    visual_advance(fixture.visual, Duration::from_millis(100));
    assert_eq!(tick_count(&tab), 21);
}

#[gpui::test]
async fn clock_tick_that_ends_the_game_installs_the_finished_snapshot(cx: &mut TestAppContext) {
    let tab = Rc::new(RefCell::new(TabState::new(Some(running_game()))));
    {
        let mut state = tab.borrow_mut();
        state.tick = Some(Box::new(|snapshot| {
            if let PlayScreen::Game(game) = &mut snapshot.screen {
                game.state = GameState::Over(GameResult::BlackWins(WinReason::Timeout));
                game.next_clock_change = None;
                game.resign_side = None;
            }
        }));
    }
    let fixture = open_existing(cx, Rc::clone(&tab), OpenOptions::default());
    fixture.visual.update(|_, cx| {
        fixture.view.update(cx, |view, cx| {
            view.clock_due(PlaySessionId::new(1), cx);
        });
    });
    draw(fixture.visual);
    fixture.view.read_with(fixture.visual, |view, cx| {
        let state = view.board_state.as_ref().expect("board state");
        assert!(state.read_only);
        assert!(
            view.white_clock
                .read(cx)
                .face()
                .is_some_and(|face| face.text == "00:12.3")
        );
    });
    let tree = a11y(fixture.visual);
    assert_contains(&tree, &["Black wins", "Timeout"]);
}
