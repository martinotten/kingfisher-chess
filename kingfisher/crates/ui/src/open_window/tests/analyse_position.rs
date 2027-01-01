//! The engine analysis of the shown position.

use super::*;

#[gpui::test]
async fn clicking_an_analysis_line_plays_moves_updates_eval_and_arrows(cx: &mut TestAppContext) {
    let harness = Harness::new();
    seed_installed_engines(&harness, &[("/engines/stockfish", "Stockfish 17.1")]);
    let path = prepare_single(&harness, "analyse.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    set_ready_analysis_line(&harness);
    workspace_click(&handle, &mut visual, |ws, cx| {
        let id = ws.tabs.active().expect("active");
        ws.refresh_analysis(id, cx);
    });
    draw(&mut visual);
    assert!(visual.debug_bounds("eval-bar").is_some());
    let root = handle.root(cx).expect("root");
    let score = root.read_with(cx, |ws, _| {
        ws.active
            .analysis
            .as_ref()
            .and_then(|a| a.eval.read_with(cx, |bar, _| bar.score()))
    });
    assert_eq!(score, Some(Score::Centipawns(35)));
    let token_id: &'static str = Box::leak(
        format!(
            "analysis-token-{}-0-1",
            stable_engine_id(Path::new("/engines/stockfish"))
        )
        .into_boxed_str(),
    );
    click_debug(&mut visual, token_id);
    settle(&mut visual, &harness);
    let selected = root.read_with(cx, |ws, _| {
        ws.tabs
            .active_tab()
            .and_then(|tab| tab.content().as_game())
            .map(|game| game.selected_path())
    });
    assert_eq!(selected, Some(vec![0, 0]));
    // The whole line up to the clicked move is one undo step.
    workspace_click(&handle, &mut visual, |ws, _| {
        let id = ws.tabs.active().expect("active");
        let game = ws
            .tabs
            .tab_mut(id)
            .and_then(|tab| tab.content_mut().as_game_mut())
            .expect("game");
        assert!(game.undo());
        assert_eq!(game.selected_path(), Vec::<usize>::new());
    });
}

#[gpui::test]
async fn unknown_analysis_engine_actions_return_errors(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    open_empty_game(&mut visual, &harness, &handle);
    let result = workspace_click(&handle, &mut visual, |ws, cx| {
        let id = ws.tabs.active().expect("active");
        ws.apply_analysis_action(
            id,
            &crate::analyse_position::AnalysisAction::SetEngineEnabled {
                engine: EngineId::new("absent"),
                enabled: true,
            },
            cx,
        )
    });
    assert!(result.is_err());
}

#[gpui::test]
async fn switching_tabs_or_closing_stops_the_analysis_and_start_failure_is_reported(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    click_debug(&mut visual, "start-new-game");
    settle(&mut visual, &harness);
    assert_eq!(harness.analysis.starts(), 1);
    assert_eq!(harness.analysis.drop_count(), 0);
    // Switching to another game tab drops the old analysis (and its engine control).
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    assert_eq!(harness.analysis.starts(), 2);
    assert_eq!(harness.analysis.drop_count(), 1);
    // Closing during analysis start stops that analysis too.
    let root = handle.root(cx).expect("root");
    let active = root.read_with(cx, |ws, _| ws.tabs.active().expect("active"));
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.request_close_tab(active, Some(active), cx)
    });
    settle(&mut visual, &harness);
    assert_eq!(harness.analysis.drop_count(), 2);
    // A failing analysis start is shown as a problem notice.
    harness.analysis.set_fail(true);
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert!(visual.debug_bounds("workspace-problem").is_some());
    let problems = root.read_with(cx, |ws, _| ws.problems.clone());
    assert!(
        problems
            .iter()
            .any(|p| p.message.contains("Analysis could not start"))
    );
}

#[gpui::test]
async fn analysis_guards_position_and_event_failures_are_handled(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let start = AnalysisSnapshot {
        position: Chess::new(),
        engines: Vec::new(),
    };
    let path = prepare_single(&harness, "analysis-guards.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    let file_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs.active().expect("file")
    });
    let start_id = workspace_click(&handle, &mut visual, |ws, _| {
        ws.tabs
            .tabs()
            .iter()
            .map(|tab| tab.id())
            .find(|id| *id != file_id)
            .expect("start")
    });
    let first_snapshot = start.clone();
    let later_snapshot = start.clone();
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.start_active_analysis(file_id, cx);
        ws.active.analysis = None;
        ws.start_active_analysis(start_id, cx);
        let action = crate::analyse_position::AnalysisAction::SetEngineEnabled {
            engine: EngineId::new("none"),
            enabled: true,
        };
        assert!(ws.apply_analysis_action(file_id, &action, cx).is_ok());
        ws.refresh_analysis(start_id, cx);
        ws.apply_analysis_visuals(start_id, &first_snapshot, cx);
        ws.active.analysis = None;
        ws.start_active_analysis(file_id, cx);
        assert!(ws.apply_analysis_action(start_id, &action, cx).is_ok());
        ws.apply_analysis_visuals(start_id, &first_snapshot, cx);
        ws.refresh_analysis_at_active(cx);
        ws.on_position_changed(file_id, cx);
        ws.on_analysis_event(
            file_id,
            crate::analyse_position::AnalysisEvent::PlayLine { moves: Vec::new() },
            cx,
        );
    });
    let view = workspace_click(&handle, &mut visual, |ws, _| {
        ws.active.view.clone().expect("view").1
    });
    let snapshot_before = workspace_click(&handle, &mut visual, |ws, _| {
        ws.active
            .slot
            .as_ref()
            .and_then(|slot| slot.borrow().clone())
    });
    assert!(snapshot_before.is_some());
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.active.view = Some((start_id, view));
        ws.apply_analysis_visuals(file_id, &later_snapshot, cx);
        ws.active.view = None;
        ws.apply_analysis_visuals(file_id, &later_snapshot, cx);
    });
    // Simpler direct calls for no active analysis and wrong tab.
    let second_snapshot = start.clone();
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.active.analysis = None;
        ws.refresh_analysis(file_id, cx);
        ws.refresh_analysis_at_active(cx);
        let action = crate::analyse_position::AnalysisAction::SetEngineEnabled {
            engine: EngineId::new("none"),
            enabled: true,
        };
        assert!(ws.apply_analysis_action(file_id, &action, cx).is_ok());
        ws.apply_analysis_visuals(file_id, &second_snapshot, cx);
    });
    workspace_click(&handle, &mut visual, move |ws, cx| {
        ws.activate_tab(start_id, cx);
        ws.on_position_changed(file_id, cx);
        ws.on_analysis_event(
            file_id,
            crate::analyse_position::AnalysisEvent::PlayLine { moves: Vec::new() },
            cx,
        );
        ws.on_edit_event(file_id, crate::edit_game::EditGameEvent::ContentChanged, cx);
        ws.activate_tab(file_id, cx);
        ws.refresh_analysis(start_id, cx);
    });
    // A null move makes the position path unavailable and reports an analysis error.
    workspace_click(&handle, &mut visual, move |ws, cx| {
        let mut game = kingfisher_app::edit_game::EditedGame::new();
        game.play_step(
            kingfisher_domain::game_tree::Step::Null,
            kingfisher_app::edit_game::PlayChoice::NewMainLine,
        )
        .expect("null");
        game.go_to_path(&[0]);
        ws.tabs
            .replace_content(
                file_id,
                kingfisher_app::arrange_tabs::TabContent::game(game),
            )
            .expect("replace");
        let _ = ws.active.clear();
        ws.refresh_active_view(cx);
        ws.active.analysis = None;
        ws.start_active_analysis(file_id, cx);
        ws.on_position_changed(file_id, cx);
    });
    assert!(handle.root(cx).expect("root").read_with(cx, |ws, _| {
        ws.problems
            .iter()
            .any(|problem| problem.message.contains("not legal"))
    }));
}
