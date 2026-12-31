//! Tests for layout.

use super::super::compute_layout::BOARD_MIN_SHARE;
use super::*;

#[gpui::test]
async fn layout_and_command_helpers_cover_all_sizes_and_commands(_cx: &mut TestAppContext) {
    let theme = Theme::default();
    for (width, height, stacked, narrow, expected) in [
        (700.0, 600.0, false, true, 458.0),
        (640.0, 480.0, false, true, 344.0),
        (620.0, 300.0, false, true, 165.0),
        (900.0, 600.0, false, true, 464.0),
        (1280.0, 820.0, false, false, 676.0),
        (1920.0, 1080.0, false, false, 936.0),
        (700.0, 820.0, true, false, 676.0),
    ] {
        let layout = BoardLayout::for_size(width, height);
        assert_eq!(layout.stacked, stacked, "{width}x{height}");
        assert_eq!(layout.narrow, narrow, "{width}x{height}");
        let actual = board_side_for(&layout, &theme);
        assert!((actual - expected).abs() < 0.1, "{actual} vs {expected}");
        let smaller = width.min(height);
        assert!(actual >= smaller * 0.55 - 0.1, "{width}x{height}: {actual}");
    }
    let setup = default_setup();
    assert!(command_enabled(CommandId::StartGame, Some(&setup)));
    assert!(command_enabled(CommandId::InstallEngine, Some(&setup)));
    assert!(!command_enabled(CommandId::Flip, Some(&setup)));
    assert!(!command_enabled(CommandId::CancelStart, Some(&setup)));
    assert_eq!(command_key(CommandId::Flip).keys, "F");
    assert_eq!(
        command_name(CommandId::StartGame, Language::English),
        "Start game"
    );
    assert_eq!(
        command_name(CommandId::StartGame, Language::German),
        "Partie starten"
    );
    let starting = PlaySnapshot {
        session: PlaySessionId::new(1),
        screen: PlayScreen::Starting,
        engines: Vec::new(),
    };
    assert!(command_enabled(CommandId::CancelStart, Some(&starting)));
    assert!(!command_enabled(CommandId::StartGame, Some(&starting)));
    let game = running_game();
    for id in [
        CommandId::Flip,
        CommandId::TakeBack,
        CommandId::Resign,
        CommandId::Abort,
        CommandId::OfferDraw,
    ] {
        assert!(command_enabled(id, Some(&game)), "{id:?}");
    }
    assert!(!command_enabled(CommandId::CancelPremove, Some(&game)));
    assert!(!command_enabled(CommandId::AcceptDraw, Some(&game)));
    assert!(!command_enabled(CommandId::ClaimDraw, Some(&game)));
    assert!(!command_enabled(CommandId::Analyse, Some(&game)));
    assert!(!command_enabled(CommandId::PlayAgain, Some(&game)));
    assert!(!command_enabled(CommandId::RestartEngine, Some(&game)));
    assert!(!command_enabled(CommandId::EndGame, Some(&game)));
    let mut claim = running_game();
    if let PlayScreen::Game(item) = &mut claim.screen {
        item.claimable_draw = Some(DrawReason::ThreefoldRepetition);
        item.draw_offer = Some(Color::White);
        item.can_offer_draw = false;
    }
    assert!(command_enabled(CommandId::ClaimDraw, Some(&claim)));
    assert!(command_enabled(CommandId::AcceptDraw, Some(&claim)));
    assert!(!command_enabled(CommandId::OfferDraw, Some(&claim)));
    let over = finished_game(GameResult::Draw(DrawReason::Agreement));
    assert!(command_enabled(CommandId::Analyse, Some(&over)));
    assert!(command_enabled(CommandId::PlayAgain, Some(&over)));
    assert!(!command_enabled(CommandId::Resign, Some(&over)));
    assert!(!command_enabled(CommandId::RestartEngine, Some(&over)));
    assert!(!command_enabled(CommandId::EndGame, Some(&over)));
    assert!(!command_enabled(CommandId::Flip, None));
    let paused = paused_game();
    assert!(command_enabled(CommandId::RestartEngine, Some(&paused)));
    assert!(command_enabled(CommandId::EndGame, Some(&paused)));
    assert!(!command_enabled(CommandId::Analyse, Some(&paused)));
    assert!(!command_enabled(CommandId::PlayAgain, Some(&paused)));
}

#[gpui::test]
async fn responsive_layout_keeps_board_priority_and_narrow_panel_at_short_height(
    cx: &mut TestAppContext,
) {
    for (width, height) in [
        (700.0, 600.0),
        (640.0, 480.0),
        (900.0, 600.0),
        (1280.0, 820.0),
        (1920.0, 1080.0),
    ] {
        let (_fixture, visual) = open(
            cx,
            Some(running_game()),
            OpenOptions {
                dark: false,
                width,
                height,
            },
        );
        let board = bounds(visual, "enter-move-hit");
        let side = f32::from(board.size.width);
        let smaller = width.min(height);
        assert!(
            side >= smaller * 0.55 - 0.2,
            "{width}x{height}: board {side} < {}",
            smaller * 0.55
        );
        _fixture.view.read_with(visual, |view, _| {
            let state = view.board_state.as_ref().expect("board state");
            assert_eq!(state.side, view.board_side, "{width}x{height}");
            assert!((state.side - side).abs() < 0.5, "{width}x{height}");
        });
        assert!(visual.debug_bounds("play-moves-box").is_some());
        if height < 700.0 {
            assert!(
                visual.debug_bounds("play-game-narrow").is_some(),
                "{width}x{height} should use narrow right panel"
            );
            let panel = bounds(visual, "play-panel");
            assert!(panel.origin.x > board.origin.x, "{width}x{height}");
        }
    }
    let (_fixture, visual) = open(
        cx,
        Some(running_game()),
        OpenOptions {
            dark: false,
            width: 700.0,
            height: 820.0,
        },
    );
    assert!(visual.debug_bounds("play-game-stacked").is_some());
    let board = bounds(visual, "enter-move-hit");
    assert!(f32::from(board.size.width) >= 700.0 * 0.55 - 0.2);
    let (_fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    assert!(visual.debug_bounds("play-game-wide").is_some());
}

#[gpui::test]
async fn layout_boundaries_keep_short_and_wide_modes_explicit(_cx: &mut TestAppContext) {
    let at_short_height = BoardLayout::for_size(700.0, 699.0);
    assert!(!at_short_height.stacked && at_short_height.narrow);
    let at_height = BoardLayout::for_size(700.0, 700.0);
    assert!(at_height.stacked && !at_height.narrow);
    let at_stack_width = BoardLayout::for_size(599.0, 800.0);
    assert!(at_stack_width.stacked && !at_stack_width.narrow);
    let at_breakpoint = BoardLayout::for_size(900.0, 800.0);
    assert!(!at_breakpoint.stacked && !at_breakpoint.narrow);
    let at_narrow_min = BoardLayout::for_size(600.0, 600.0);
    assert!(at_narrow_min.narrow && !at_narrow_min.stacked);
}

#[gpui::test]
async fn layout_bounds_change_requests_a_redraw_once(cx: &mut TestAppContext) {
    let (fixture, visual) = open(
        cx,
        Some(running_game()),
        OpenOptions {
            dark: false,
            width: 1280.0,
            height: 820.0,
        },
    );
    let notified = Rc::new(std::cell::Cell::new(0_usize));
    let count = Rc::clone(&notified);
    let _subscription = visual.update(|_, cx| {
        cx.observe(&fixture.view, move |_, _| {
            count.set(count.get() + 1);
        })
    });
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    visual.run_until_parked();
    assert_eq!(notified.get(), 0);
    visual.simulate_resize(size(px(700.0), px(820.0)));
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
    visual.run_until_parked();
    assert!(notified.get() >= 1, "bounds change did not notify the view");
    let layout = fixture.view.read_with(visual, |view, _| view.own_layout());
    assert!(layout.stacked);
}

#[gpui::test]
async fn board_floor_switches_at_the_share_boundary(_cx: &mut TestAppContext) {
    let theme = Theme::default();
    let threshold = 160.0 / BOARD_MIN_SHARE;
    for (width, expected) in [
        (threshold - 1.0, 160.0),
        (threshold, 160.0),
        (threshold + 1.0, (threshold + 1.0) * BOARD_MIN_SHARE),
    ] {
        let layout = BoardLayout {
            width,
            height: 2000.0,
            stacked: false,
            narrow: false,
        };
        let actual = board_side_for(&layout, &theme);
        assert!(
            (actual - expected).abs() < 0.05,
            "width {width}: {actual} vs {expected}"
        );
    }
}
