//! The Report panel in the window before a review runs. Running reviews need a real runtime and
//! are covered by the journeys of `kingfisher-desktop`.

use kingfisher_app::review_game::{LIMIT_KEY, ONLY_MISTAKES_KEY, ReviewSettings};

use super::*;
use crate::edit_game::GamePanel;

fn harness_with_engine() -> Harness {
    let harness = Harness::new();
    seed_installed_engines(
        &harness,
        &[("/engines/first", "First"), ("/engines/second", "Second")],
    );
    harness
}

fn shows(visual: &mut VisualTestContext, id: &'static str) -> bool {
    draw(visual);
    visual.debug_bounds(id).is_some()
}

fn text_of_active(handle: &WindowHandle<Workspace>, visual: &mut VisualTestContext) -> String {
    workspace_click(handle, visual, |ws, _| {
        let tab = ws.tabs.active_tab().expect("tab");
        tab.content().as_game().expect("game").pgn()
    })
}

#[gpui::test]
async fn the_chosen_engine_and_options_are_remembered(cx: &mut TestAppContext) {
    let harness = harness_with_engine();
    let path = prepare_single(&harness, "game.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    // Two engines leave little room for the form beside the live analysis.
    visual.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(1200.0)));
    visual.simulate_keystrokes("r");
    click_debug(&mut visual, "review-engine-1");
    click_debug(&mut visual, "review-limit-depth");
    click_debug(&mut visual, "review-option-0");
    // Digits typed into the limit are no glyph commands of the game.
    click_debug(&mut visual, "text-input-root");
    visual.simulate_keystrokes("ctrl-a");
    visual.simulate_input("14");
    visual.simulate_keystrokes("enter");
    settle(&mut visual, &harness);
    let limit = harness.choices.read(LIMIT_KEY).expect("limit");
    assert!(limit.contains("\"plies\":14"), "{limit}");
    assert_eq!(
        harness.choices.read(ONLY_MISTAKES_KEY).as_deref(),
        Some("true")
    );
    assert!(!text_of_active(&handle, &mut visual).contains('!'));

    let next = harness.restarted();
    let (_handle, mut visual) = open_file_workspace(cx, &next, path).await;
    visual.simulate_keystrokes("r");
    settle(&mut visual, &next);
    let tree = a11y(&mut visual);
    assert!(tree.contains("\"value\": \"14\""), "{tree}");
    let engine = InstalledEngines::load(next.choices.as_ref()).0.entries()[1]
        .id()
        .clone();
    let settings = ReviewSettings::load(next.choices.as_ref()).settings;
    assert_eq!(settings.engine, Some(engine));
}

#[gpui::test]
async fn without_an_engine_the_report_leads_to_the_engines_page(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let path = prepare_single(&harness, "game.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path.clone()).await;
    visual.simulate_keystrokes("f12");
    settle(&mut visual, &harness);
    assert!(shows(&mut visual, "review-no-engines"));
    click_debug(&mut visual, "review-button-InstallEngine");
    settle(&mut visual, &harness);
    let page = workspace_click(&handle, &mut visual, |ws, _| ws.page());
    assert_eq!(page, super::super::Page::Engines);

    // The new engine is offered without opening the report again.
    harness
        .prompts
        .push_paths(Ok(Some(vec![PathBuf::from("/engines/new")])));
    click_debug(&mut visual, "engine-add");
    pump_ui(&mut visual);
    settle(&mut visual, &harness);
    click_debug(&mut visual, "sidebar-board");
    settle(&mut visual, &harness);
    assert!(shows(&mut visual, "review-engine-0"));
    let panel = workspace_click(&handle, &mut visual, |ws, cx| {
        ws.active
            .view
            .as_ref()
            .map(|(_, view)| view.read(cx).panel())
    });
    assert_eq!(panel, Some(GamePanel::Report));
}

#[gpui::test]
async fn every_game_tab_keeps_its_own_panel(cx: &mut TestAppContext) {
    let harness = harness_with_engine();
    let path = prepare_single(&harness, "game.pgn");
    let (handle, mut visual) = open_file_workspace(cx, &harness, path).await;
    visual.simulate_keystrokes("r");
    settle(&mut visual, &harness);
    let first = workspace_click(&handle, &mut visual, |ws, _| ws.tabs.active().expect("tab"));
    visual.simulate_keystrokes("ctrl-n");
    settle(&mut visual, &harness);
    assert!(shows(&mut visual, "edit-notation-panel"));
    let commands = workspace_click(&handle, &mut visual, |ws, cx| {
        let id = ws.tabs.active().expect("tab");
        ws.ensure_review(id, cx)
            .read(cx)
            .commands(Language::English)
    });
    assert!(commands.iter().all(|command| !command.enabled), "no moves");
    workspace_click(&handle, &mut visual, |ws, cx| ws.activate_tab(first, cx));
    settle(&mut visual, &harness);
    assert!(shows(&mut visual, "review-form"));
    visual.simulate_keystrokes("ctrl-w");
    settle(&mut visual, &harness);
    workspace_click(&handle, &mut visual, |ws, _| {
        assert!(!ws.panels.contains_key(&first));
    });
}
