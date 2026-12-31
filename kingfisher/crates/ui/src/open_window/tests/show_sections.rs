//! The left bar: which entry is marked and where it leads.

use kingfisher_app::arrange_tabs::{ActivityKind, TabContent};

use super::*;

/// Labels of the entries marked as selected in the left bar.
fn marked(visual: &mut VisualTestContext) -> Vec<String> {
    let tree: serde_json::Value = serde_json::from_str(&a11y(visual)).expect("tree json");
    let nodes = tree["nodes"].as_object().expect("nodes");
    nodes
        .values()
        .filter(|node| node["aria"]["role"] == "Button" && node["aria"]["selected"] == true)
        .filter_map(|node| node["aria"]["label"].as_str().map(str::to_owned))
        .filter(|label| ["Board", "Play", "Files", "Engines"].contains(&label.as_str()))
        .collect()
}

fn press(visual: &mut VisualTestContext, harness: &Harness, keys: &str) {
    visual.simulate_keystrokes(keys);
    settle(visual, harness);
    draw(visual);
}

#[gpui::test]
async fn keys_lead_to_their_section_and_only_that_one_is_marked(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (_handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    draw(&mut visual);
    assert_eq!(marked(&mut visual), ["Board"]);
    for (keys, label) in [
        ("ctrl-shift-p", "Play"),
        ("ctrl-shift-f", "Files"),
        ("ctrl-shift-e", "Engines"),
        ("ctrl-shift-g", "Play"),
        ("ctrl-shift-g", "Board"),
    ] {
        press(&mut visual, &harness, keys);
        assert_eq!(marked(&mut visual), [label], "{keys}");
    }
}

#[gpui::test]
async fn board_leads_from_an_activity_to_the_last_game(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    press(&mut visual, &harness, "ctrl-n");
    let game = workspace_click(&handle, &mut visual, |ws, _| ws.tabs.active());
    press(&mut visual, &harness, "ctrl-shift-p");
    assert_ne!(
        workspace_click(&handle, &mut visual, |ws, _| ws.tabs.active()),
        game
    );
    press(&mut visual, &harness, "ctrl-shift-g");
    assert_eq!(
        workspace_click(&handle, &mut visual, |ws, _| ws.tabs.active()),
        game
    );
    // Pressed again it stays there, and the game has the keyboard.
    press(&mut visual, &harness, "ctrl-shift-g");
    assert_eq!(
        workspace_click(&handle, &mut visual, |ws, _| ws.tabs.active()),
        game
    );
}

#[gpui::test]
async fn board_opens_a_start_tab_when_only_activities_are_open(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    press(&mut visual, &harness, "ctrl-shift-p");
    workspace_click(&handle, &mut visual, |ws, _| {
        let all: Vec<bool> = ws
            .tabs
            .tabs()
            .iter()
            .map(|tab| {
                matches!(
                    tab.content(),
                    TabContent::Activity(ActivityKind::PlayEngine)
                )
            })
            .collect();
        assert_eq!(all, [true], "the start tab turns into the activity");
    });
    press(&mut visual, &harness, "ctrl-shift-g");
    workspace_click(&handle, &mut visual, |ws, _| {
        assert_eq!(ws.tabs.len(), 2);
        assert!(matches!(
            ws.tabs.active_tab().map(|tab| tab.content()),
            Some(TabContent::Start)
        ));
    });
}

#[gpui::test]
async fn another_page_takes_the_keyboard_from_an_activity_and_gives_it_back(
    cx: &mut TestAppContext,
) {
    let harness = Harness::new();
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    press(&mut visual, &harness, "ctrl-shift-p");
    press(&mut visual, &harness, "ctrl-shift-f");
    handle
        .update(&mut visual, |ws, window, cx| {
            let files = ws.browse_view.read(cx).focus_handle(cx);
            assert!(files.contains_focused(window, cx), "files page");
        })
        .expect("workspace open");
    press(&mut visual, &harness, "ctrl-shift-g");
    handle
        .update(&mut visual, |ws, window, cx| {
            let tab = ws.tabs.active().expect("tab");
            let play = ws.activities[&tab].focus_handle(cx);
            assert!(play.contains_focused(window, cx), "comes back as left");
        })
        .expect("workspace open");
}
