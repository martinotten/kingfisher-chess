//! Changing keys on the settings page, and the menu bar that offers the same commands.

use super::*;
use crate::assign_keys::{ASSIGNED_KEYS_KEY, KeyAssignments, KeyRefusal, check_key};
use crate::open_window::list_commands::{RunCommand, WindowCommand, window_commands};
use crate::open_window::show_menus::PressKey;
use crate::show_settings::all_commands;

struct Keys {
    harness: Harness,
    handle: WindowHandle<Workspace>,
    visual: VisualTestContext,
}

impl Keys {
    async fn open(cx: &mut TestAppContext, harness: Harness) -> Self {
        let (handle, visual) = open_workspace(cx, harness.services()).await;
        let mut keys = Self {
            harness,
            handle,
            visual,
        };
        keys.settle();
        keys
    }

    fn settle(&mut self) {
        settle(&mut self.visual, &self.harness);
        draw(&mut self.visual);
    }

    fn press(&mut self, keys: &str) {
        self.visual.simulate_keystrokes(keys);
        self.settle();
    }

    /// Opens the settings and waits for a new key of one command.
    fn change(&mut self, command: &str, name: &str) {
        self.find(name);
        click_debug(&mut self.visual, &format!("settings-key-{command}-change"));
        self.settle();
    }

    /// Finds a command by its name, because the whole list is longer than the window.
    fn find(&mut self, name: &str) {
        self.press("ctrl-, ctrl-a");
        self.visual.simulate_input(name);
        self.settle();
    }

    fn click(&mut self, id: &str) {
        click_debug(&mut self.visual, id);
        self.settle();
    }

    fn shown(&mut self, command: &str) -> String {
        let id = format!("key-{command}");
        workspace_click(&self.handle, &mut self.visual, move |workspace, cx| {
            workspace.settings.view.read(cx).shown_value(&id)
        })
    }

    fn tabs(&mut self) -> usize {
        workspace_click(&self.handle, &mut self.visual, |workspace, _| {
            workspace.tabs.tabs().len()
        })
    }

    fn sidebar(&mut self) -> bool {
        workspace_click(&self.handle, &mut self.visual, |workspace, _| {
            workspace.sidebar_visible()
        })
    }
}

#[gpui::test]
async fn a_new_key_works_at_once_and_after_a_restart_and_the_old_one_does_not(
    cx: &mut TestAppContext,
) {
    let mut keys = Keys::open(cx, Harness::new()).await;
    keys.change("window.sidebar", "left bar");
    assert_eq!(
        keys.shown("window.sidebar"),
        "Press the new key. Escape cancels."
    );
    keys.press("ctrl-j");
    assert_eq!(keys.shown("window.sidebar"), "Ctrl+J");
    keys.press("ctrl-shift-b");
    assert!(keys.sidebar());
    keys.press("ctrl-j");
    assert!(!keys.sidebar());
    let stored = keys.harness.choices.read(ASSIGNED_KEYS_KEY);
    assert_eq!(stored.as_deref(), Some(r#"{"window.sidebar":"Main+J"}"#));

    let harness = keys.harness.restarted();
    let mut keys = Keys::open(cx, harness).await;
    assert!(!keys.sidebar());
    keys.press("ctrl-j");
    assert!(keys.sidebar());
    keys.find("left bar");
    keys.click("settings-key-window.sidebar-restore");
    assert_eq!(keys.shown("window.sidebar"), "Ctrl+Shift+B");
    keys.press("ctrl-j");
    assert!(keys.sidebar());
    keys.press("ctrl-shift-b");
    assert!(!keys.sidebar());
    let stored = keys.harness.choices.read(ASSIGNED_KEYS_KEY);
    assert_eq!(stored.as_deref(), Some("{}"));
}

#[gpui::test]
async fn a_refused_key_says_why_and_waits_for_another_one(cx: &mut TestAppContext) {
    let mut keys = Keys::open(cx, Harness::new()).await;
    let before = keys.tabs();
    keys.change("window.sidebar", "left bar");
    for (key, says) in [
        ("ctrl-t", "“New tab” already has this key"),
        ("ctrl-k", "“Copy game as PGN” already has this key"),
        ("j", "needs Ctrl or a function key"),
        ("ctrl-c", "fixed meaning"),
        ("ctrl-3", "fixed meaning"),
        ("enter", "fixed meaning"),
    ] {
        keys.press(key);
        let shown = keys.shown("window.sidebar");
        assert!(shown.contains(says), "{key}: {shown}");
    }
    assert_eq!(keys.tabs(), before, "a key being recorded starts nothing");
    keys.press("escape");
    assert_eq!(keys.shown("window.sidebar"), "Ctrl+Shift+B");
    assert_eq!(keys.harness.choices.read(ASSIGNED_KEYS_KEY), None);
    keys.press("ctrl-t");
    assert_eq!(keys.tabs(), before + 1, "the keys work again");
}

#[gpui::test]
async fn cancel_reset_and_leaving_the_page_stop_waiting(cx: &mut TestAppContext) {
    let mut keys = Keys::open(cx, Harness::new()).await;
    keys.change("window.sidebar", "left bar");
    keys.click("settings-key-window.sidebar-change");
    assert_eq!(keys.shown("window.sidebar"), "Ctrl+Shift+B");
    keys.press("ctrl-shift-b");
    assert!(!keys.sidebar());
    keys.press("ctrl-shift-b");
    keys.change("window.sidebar", "left bar");
    keys.click("sidebar-files");
    keys.press("ctrl-shift-b");
    assert!(!keys.sidebar());
    keys.change("window.new-tab", "new tab");
    keys.press("f8");
    keys.change("game.flip", "flip");
    keys.press("g");
    keys.press("ctrl-, ctrl-a delete");
    keys.click("settings-section-keys");
    keys.click("settings-reset-keys");
    assert_eq!(keys.shown("window.new-tab"), "Ctrl+T");
    assert_eq!(keys.shown("game.flip"), "F");
}

#[gpui::test]
async fn a_changed_key_of_the_editor_works_in_the_game(cx: &mut TestAppContext) {
    let mut keys = Keys::open(cx, Harness::new()).await;
    keys.change("game.flip", "flip");
    keys.press("g");
    keys.press("ctrl-n");
    let flipped = |keys: &mut Keys| {
        workspace_click(&keys.handle, &mut keys.visual, |workspace, cx| {
            let (_, view) = workspace.active.view.as_ref().expect("game");
            view.read(cx).snapshot().expect("snapshot").orientation
        })
    };
    let before = flipped(&mut keys);
    keys.press("f");
    assert_eq!(flipped(&mut keys), before);
    keys.press("g");
    assert_ne!(flipped(&mut keys), before);
}

fn menu_items(cx: &mut VisualTestContext) -> Vec<(String, Vec<String>)> {
    let menus = cx.update(|_, cx| cx.get_menus()).expect("menus");
    let names = |menu: gpui::OwnedMenu| {
        let items = menu.items.iter().map(|item| match item {
            gpui::OwnedMenuItem::Action { name, .. } => name.clone(),
            _ => "-".to_owned(),
        });
        (menu.name.to_string(), items.collect())
    };
    menus.into_iter().map(names).collect()
}

#[gpui::test]
async fn the_menu_offers_the_commands_in_the_chosen_language(cx: &mut TestAppContext) {
    let mut keys = Keys::open(cx, Harness::new()).await;
    let menus = menu_items(&mut keys.visual);
    let names: Vec<_> = menus.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["Kingfisher", "File", "Edit", "View", "Window"]);
    let sizes: Vec<_> = menus.iter().map(|(_, items)| items.len()).collect();
    assert_eq!(sizes, [5, 11, 8, 10, 6]);
    assert_eq!(menus[0].1[0], "Settings");
    assert_eq!(menus[1].1[0], "New game");
    assert!(
        menus
            .iter()
            .all(|(_, items)| items.iter().all(|name| !name.is_empty()))
    );
    keys.press("ctrl-,");
    keys.click("settings-language-de");
    assert_eq!(menu_items(&mut keys.visual)[1].0, "Ablage");
}

#[gpui::test]
async fn menu_entries_do_what_their_keys_do(cx: &mut TestAppContext) {
    let mut keys = Keys::open(cx, Harness::new()).await;
    let before = keys.tabs();
    keys.visual
        .dispatch_action(RunCommand(WindowCommand::NewGame));
    keys.settle();
    assert_eq!(keys.tabs(), before + 1);
    // Copying and pasting reach the focused text field.
    keys.press("ctrl-,");
    keys.visual.simulate_input("dark");
    for key in ["secondary-a", "secondary-x", "secondary-v", "secondary-v"] {
        keys.visual.dispatch_action(PressKey(key));
        keys.settle();
    }
    let text = keys
        .visual
        .read_from_clipboard()
        .and_then(|item| item.text());
    assert_eq!(text.as_deref(), Some("dark"));
    assert!(keys.visual.debug_bounds("settings-nothing-found").is_some());
}

#[gpui::test]
async fn an_open_question_keeps_the_commands_away(cx: &mut TestAppContext) {
    let mut keys = Keys::open(cx, Harness::new()).await;
    let before = keys.tabs();
    keys.press("ctrl-shift-v");
    keys.press("ctrl-t");
    keys.visual
        .dispatch_action(RunCommand(WindowCommand::NewTab));
    keys.settle();
    assert_eq!(keys.tabs(), before);
    keys.press("escape");
    keys.press("ctrl-t");
    assert_eq!(keys.tabs(), before + 1);
}

#[gpui::test]
fn every_command_has_its_own_name_and_no_default_key_is_used_twice(cx: &mut TestAppContext) {
    cx.update(|cx| {
        let window = window_commands(Language::English, true);
        let all = all_commands(window, Language::English);
        let keys = KeyAssignments::current(cx);
        for (index, entry) in all.iter().enumerate() {
            let command = entry.command;
            let twice = all[index + 1..]
                .iter()
                .any(|other| other.command.id() == command.id());
            assert!(!twice, "{}", command.id());
            let chords = keys.chords(command);
            assert_eq!(
                chords.is_empty(),
                command.keys.is_empty(),
                "{}",
                command.id()
            );
            for chord in chords {
                let refusal = check_key(&keys, &all, command, &chord).err();
                let taken = matches!(refusal, Some(KeyRefusal::Taken(_)));
                assert!(!taken, "{}: {refusal:?}", command.id());
            }
        }
    });
}
