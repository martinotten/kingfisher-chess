//! Changing settings in the window: at once, remembered and audible.

use gpui::TestAppContext;
use kingfisher_app::play_sound::{Sound, SoundCollection};
use kingfisher_app::save_game::AUTO_SAVE_KEY;

use super::play_games::click_square;
use super::store_online::RELEASE_PAGE;
use super::*;
use crate::apply_theme::{MODE_KEY, ResolvedTheme, Theme};
use crate::draw_board::{BoardDisplay, Coordinates};
use crate::translate_text::Language;

pub(super) async fn settings_page(
    cx: &mut TestAppContext,
    harness: &Harness,
) -> (WindowHandle<Workspace>, VisualTestContext) {
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, harness);
    visual.simulate_keystrokes("ctrl-,");
    show(&mut visual, harness);
    assert!(visual.debug_bounds("settings-page").is_some());
    (handle, visual)
}

fn show(visual: &mut VisualTestContext, harness: &Harness) {
    settle(visual, harness);
    draw(visual);
}

pub(super) fn click(visual: &mut VisualTestContext, harness: &Harness, id: &str) {
    click_debug(visual, id);
    show(visual, harness);
}

fn sounds(harness: &Harness) -> Vec<Sound> {
    let requests = std::mem::take(&mut *lock(&harness.sound.requests));
    requests.into_iter().map(|request| request.sound).collect()
}

#[gpui::test]
async fn a_change_is_visible_at_once_and_survives_a_restart(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (_handle, mut visual) = settings_page(cx, &harness).await;
    click(&mut visual, &harness, "settings-theme-dark");
    click(&mut visual, &harness, "settings-language-de");
    click(&mut visual, &harness, "settings-section-board");
    click(&mut visual, &harness, "settings-coordinates-outside");
    assert!(a11y(&mut visual).contains("Einstellungen durchsuchen"));
    assert_eq!(harness.choices.read(MODE_KEY).as_deref(), Some("\"dark\""));

    visual.update(|_, cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
        BoardDisplay::default().apply(cx);
    });
    let (_again, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    visual.update(|_, cx| {
        assert_eq!(Theme::current(cx).resolved, ResolvedTheme::Dark);
        assert_eq!(Language::current(cx), Language::German);
        assert_eq!(BoardDisplay::current(cx).coordinates, Coordinates::Outside);
    });
}

#[gpui::test]
async fn resetting_puts_all_values_of_the_group_back(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (_handle, mut visual) = settings_page(cx, &harness).await;
    click(&mut visual, &harness, "settings-theme-dark");
    click(&mut visual, &harness, "settings-language-de");
    click(&mut visual, &harness, "settings-reset-appearance");
    assert_eq!(
        harness.choices.read(MODE_KEY).as_deref(),
        Some("\"system\"")
    );
    visual.update(|_, cx| {
        assert_eq!(
            Theme::current(cx).mode,
            crate::apply_theme::ThemeMode::System
        )
    });
}

#[gpui::test]
async fn settings_shared_with_other_pages_stay_in_step(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = settings_page(cx, &harness).await;
    click(&mut visual, &harness, "settings-section-files");
    click(&mut visual, &harness, "settings-auto-save");
    assert_eq!(
        harness.choices.read(AUTO_SAVE_KEY).as_deref(),
        Some("false")
    );
    assert!(workspace_click(&handle, &mut visual, |ws, _| !ws
        .saving
        .auto_save_setting
        .enabled));
    click(&mut visual, &harness, "settings-section-network");
    click(&mut visual, &harness, "settings-network");
    assert!(!harness.permission.enabled());
    click(&mut visual, &harness, "settings-reset-network");
    assert!(harness.permission.enabled());
}

#[gpui::test]
async fn moves_are_heard_unless_sound_is_off(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (handle, mut visual) = settings_page(cx, &harness).await;
    click(&mut visual, &harness, "settings-section-sound");
    click(&mut visual, &harness, "settings-sound-collection-piano");
    click(&mut visual, &harness, "settings-sound-test-change");
    {
        let requests = lock(&harness.sound.requests);
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].collection, SoundCollection::Piano);
    }
    drop(sounds(&harness));

    visual.simulate_keystrokes("ctrl-n");
    show(&mut visual, &harness);
    assert!(sounds(&harness).is_empty(), "opening a game is silent");
    for square in ["e2", "e4", "d7", "d5", "e4", "d5"] {
        click_square(&mut visual, square);
    }
    show(&mut visual, &harness);
    assert_eq!(sounds(&harness), [Sound::Move, Sound::Move, Sound::Capture]);
    visual.simulate_keystrokes("left");
    show(&mut visual, &harness);
    assert!(sounds(&harness).is_empty(), "going back is silent");
    visual.simulate_keystrokes("right");
    show(&mut visual, &harness);
    assert_eq!(sounds(&harness), [Sound::Capture]);

    workspace_click(&handle, &mut visual, |ws, cx| {
        ws.show_page(super::super::Page::Settings, cx)
    });
    show(&mut visual, &harness);
    click(&mut visual, &harness, "settings-sound");
    visual.simulate_keystrokes("ctrl-shift-g left right");
    show(&mut visual, &harness);
    assert!(sounds(&harness).is_empty());
}

#[gpui::test]
async fn unreadable_settings_are_named_and_replaced(cx: &mut TestAppContext) {
    let harness = Harness::new();
    harness
        .choices
        .write(MODE_KEY, "\"purple\"")
        .expect("write");
    let (handle, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    let messages = workspace_click(&handle, &mut visual, |ws, _| {
        ws.problems
            .iter()
            .map(|problem| format!("{problem:?}"))
            .collect::<Vec<_>>()
    });
    assert_eq!(messages.len(), 1, "{messages:?}");
    visual.update(|_, cx| {
        assert_eq!(
            Theme::current(cx).mode,
            crate::apply_theme::ThemeMode::System
        )
    });
}

#[gpui::test]
async fn a_newer_version_is_looked_for_only_on_request(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (_handle, mut visual) = settings_page(cx, &harness).await;
    click(&mut visual, &harness, "settings-section-about");
    assert_eq!(harness.online.take_asked(), [""; 0]);
    let check = "settings-version-change";
    *lock(&harness.online.failure) = Some(RequestError::Offline);
    click(&mut visual, &harness, check);
    assert_eq!(harness.online.take_asked().len(), 1);
    assert!(a11y(&mut visual).contains("server could not be reached"));
    *lock(&harness.online.failure) = None;
    click(&mut visual, &harness, check);
    assert!(a11y(&mut visual).contains("0.1.0, newer: 0.2.0"));
    assert_eq!(visual.opened_url(), None);
    click(&mut visual, &harness, check);
    assert_eq!(visual.opened_url().as_deref(), Some(RELEASE_PAGE));
}

#[gpui::test]
async fn pieces_entry_and_notation_change_at_once_and_after_a_restart(cx: &mut TestAppContext) {
    use crate::draw_board::{PieceSet, SlideSpeed};
    use crate::enter_move::{EntryMethod, MoveEntry};
    use crate::write_moves::PieceNames;

    let harness = Harness::new();
    let (_, mut visual) = open_workspace(cx, harness.services()).await;
    visual.simulate_resize(gpui::size(gpui::px(1280.0), gpui::px(1200.0)));
    settle(&mut visual, &harness);
    visual.simulate_keystrokes("ctrl-,");
    draw(&mut visual);
    click_debug(&mut visual, "settings-section-board");
    for choice in [
        "settings-pieces-merida",
        "settings-slide-off",
        "settings-entry-method-drag",
        "settings-piece-names-figures",
    ] {
        draw(&mut visual);
        click_debug(&mut visual, choice);
        settle(&mut visual, &harness);
    }
    let in_use = |visual: &mut VisualTestContext| {
        visual.update(|_, cx| {
            let board = crate::draw_board::BoardDisplay::current(cx);
            let entry = MoveEntry::current(cx).method;
            (board.pieces, board.slide, entry, PieceNames::current(cx))
        })
    };
    let chosen = (
        PieceSet::Merida,
        SlideSpeed::Off,
        EntryMethod::Drag,
        PieceNames::Figures,
    );
    assert_eq!(in_use(&mut visual), chosen);
    visual.update(|_, cx| {
        crate::draw_board::BoardDisplay::default().apply(cx);
        MoveEntry::default().apply(cx);
        PieceNames::default().apply(cx);
    });
    let harness = harness.restarted();
    let (_, mut visual) = open_workspace(cx, harness.services()).await;
    settle(&mut visual, &harness);
    assert_eq!(in_use(&mut visual), chosen);
}

#[gpui::test]
async fn an_unreadable_setting_is_reported_by_its_own_name(cx: &mut TestAppContext) {
    use crate::draw_board::PIECES_KEY;
    use crate::enter_move::METHOD_KEY;
    use crate::write_moves::PIECE_NAMES_KEY;

    let named = [
        ("apply_theme.mode", "store.name.appearance"),
        ("translate_text.language", "store.name.language"),
        (PIECES_KEY, "store.name.board"),
        (METHOD_KEY, "store.name.board"),
        (PIECE_NAMES_KEY, "store.name.board"),
        ("play_sound.volume", "store.name.sound"),
    ];
    let texts: serde_json::Value =
        serde_json::from_str(include_str!("../../translate_text/en.json")).expect("texts");
    for (key, name) in named {
        let harness = Harness::new();
        harness
            .choices
            .write(key, "{\"broken\":1}")
            .expect("written");
        let (handle, mut visual) = open_workspace(cx, harness.services()).await;
        settle(&mut visual, &harness);
        let problems = workspace_click(&handle, &mut visual, |workspace, _| {
            let problems = workspace.problems.iter();
            problems
                .map(|problem| problem.message.clone())
                .collect::<Vec<_>>()
        });
        let name = texts
            .get(name)
            .and_then(|name| name.as_str())
            .expect("name");
        assert_eq!(problems.len(), 1, "{key}: {problems:?}");
        assert!(problems[0].contains(name), "{key}: {problems:?}");
    }
}

#[gpui::test]
async fn all_text_grows_with_the_chosen_size(cx: &mut TestAppContext) {
    let harness = Harness::new();
    let (_handle, mut visual) = settings_page(cx, &harness).await;
    let mut row_height = |base_font_size: f32| {
        visual.update(|_, cx| {
            let settings = ThemeSettings {
                base_font_size,
                ..ThemeSettings::default()
            };
            apply_theme(cx, settings, false);
        });
        show(&mut visual, &harness);
        let row = visual.debug_bounds("settings-row-theme").expect("a row");
        f32::from(row.size.height)
    };
    let (small, large) = (row_height(12.0), row_height(24.0));
    assert!(large > small * 1.8, "{small} {large}");
}
