use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use gpui::{Modifiers, TestAppContext, VisualTestContext};
use kingfisher_app::check_update::UpdateState;
use kingfisher_app::play_sound::{SoundSettings, Volume};
use kingfisher_app::save_game::AutoSaveSetting;

use super::*;
use crate::apply_theme::{ThemeChange, ThemeMode, ThemeSettings, apply_theme};
use crate::browse_files::FolderChange;
use crate::describe_settings::Control;
use crate::draw_board::{BoardChange, BoardDisplay, Coordinates};
use crate::enter_move::MoveEntry;
use crate::play_sound::SoundChange;
use crate::translate_text::LanguageSetting;

struct Page {
    visual: VisualTestContext,
    view: Entity<ShowSettingsView>,
    changes: Rc<RefCell<Vec<SettingChange>>>,
}

fn sections(sound: &SoundSettings, cx: &App) -> Vec<Section<SettingChange>> {
    let values = SettingValues {
        theme: ThemeSettings::default(),
        language: LanguageSetting::German,
        board: BoardDisplay::default(),
        entry: MoveEntry::default(),
        names: crate::write_moves::PieceNames::default(),
        folder: Path::new("/home/me/games"),
        auto_save: AutoSaveSetting { enabled: true },
        network: true,
        sound,
        version: "0.1.0",
        update: &UpdateState::NotChecked,
        window_keys: vec![Shortcut {
            name: "New game",
            key: "Ctrl+N".to_owned(),
        }],
    };
    collect_sections(&values, cx)
}

fn section<'a>(sections: &'a [Section<SettingChange>], id: &str) -> &'a Section<SettingChange> {
    let found = sections.iter().find(|section| section.id == id);
    found.expect("section")
}

fn open_page(cx: &mut TestAppContext, sound: &SoundSettings) -> Page {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let changes = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&changes);
    let sections = cx.update(|cx| sections(sound, cx));
    let (view, visual) = cx.add_window_view(|_, cx| {
        let mut view = ShowSettingsView::new(cx);
        view.set_change_handler(move |change, _| log.borrow_mut().push(change));
        view.show(sections, cx);
        view
    });
    let mut page = Page {
        visual: visual.clone(),
        view,
        changes,
    };
    page.draw();
    page
}

impl Page {
    fn draw(&mut self) {
        self.visual.run_until_parked();
        self.visual.update(|window, cx| window.draw(cx).clear(cx));
    }

    fn shows(&mut self, id: &'static str) -> bool {
        self.visual.debug_bounds(id).is_some()
    }

    fn click(&mut self, id: &'static str) {
        let bounds = self
            .visual
            .debug_bounds(id)
            .unwrap_or_else(|| panic!("missing {id}"));
        self.visual
            .simulate_click(bounds.center(), Modifiers::none());
        self.draw();
    }

    fn search(&mut self, text: &str) {
        let view = self.view.clone();
        self.visual.update(|window, cx| {
            let search = view.read(cx).search.clone();
            search.update(cx, |input, cx| input.focus(window, cx));
        });
        self.visual.simulate_keystrokes("ctrl-a");
        self.visual.simulate_input(text);
        self.draw();
    }

    fn take(&self) -> Vec<SettingChange> {
        self.changes.take()
    }
}

#[gpui::test]
async fn each_kind_of_control_asks_its_owner_for_a_change(cx: &mut TestAppContext) {
    let mut page = open_page(cx, &SoundSettings::default());
    page.click("settings-theme-dark");
    page.click("settings-font-size-increase");
    page.click("settings-language-en");
    page.click("settings-section-board");
    page.click("settings-legal-moves");
    page.click("settings-coordinates-outside");
    page.click("settings-section-files");
    page.click("settings-files-folder-change");
    page.click("settings-auto-save");
    page.click("settings-section-network");
    page.click("settings-network");
    page.click("settings-section-sound");
    page.click("settings-volume-decrease");
    page.click("settings-sound-test-change");
    assert_eq!(
        page.take(),
        [
            SettingChange::Theme(ThemeChange::Mode(ThemeMode::Dark)),
            SettingChange::Theme(ThemeChange::FontSize(15.0)),
            SettingChange::Language(LanguageSetting::English),
            SettingChange::Board(BoardChange::LegalMoves(false)),
            SettingChange::Board(BoardChange::Coordinates(Coordinates::Outside)),
            SettingChange::Folder(FolderChange::Choose),
            SettingChange::AutoSave(AutoSaveSetting { enabled: false }),
            SettingChange::Network(false),
            SettingChange::Sound(SoundChange::Volume(Volume::new(0.75))),
            SettingChange::Sound(SoundChange::Test),
        ]
    );
}

#[gpui::test]
async fn a_stepper_stops_at_its_limit(cx: &mut TestAppContext) {
    let mut sound = SoundSettings::default();
    sound.set_volume(Volume::new(1.0));
    let mut page = open_page(cx, &sound);
    page.click("settings-section-sound");
    page.click("settings-volume-increase");
    assert!(page.take().is_empty());
    page.click("settings-volume-decrease");
    assert_eq!(page.take().len(), 1);
}

#[gpui::test]
async fn resetting_a_section_asks_all_its_owners_and_no_other(cx: &mut TestAppContext) {
    let mut page = open_page(cx, &SoundSettings::default());
    page.click("settings-reset-appearance");
    assert_eq!(
        page.take(),
        [
            SettingChange::Theme(ThemeChange::Reset),
            SettingChange::Language(LanguageSetting::System),
        ]
    );
    page.click("settings-section-files");
    page.click("settings-reset-files");
    assert_eq!(
        page.take(),
        [
            SettingChange::Folder(FolderChange::Reset),
            SettingChange::AutoSave(AutoSaveSetting { enabled: true }),
        ]
    );
    page.click("settings-section-keys");
    assert!(!page.shows("settings-reset-keys"));
}

#[gpui::test]
async fn search_shows_matching_rows_of_all_sections(cx: &mut TestAppContext) {
    let mut page = open_page(cx, &SoundSettings::default());
    page.search("BOARD");
    assert!(page.shows("settings-row-board-colours"));
    assert!(page.shows("settings-row-coordinates"));
    assert!(!page.shows("settings-row-theme"));
    assert!(!page.shows("settings-section-board"));
    page.click("settings-coordinates-off");
    assert_eq!(
        page.take(),
        [SettingChange::Board(BoardChange::Coordinates(
            Coordinates::Off
        ))]
    );
    page.search("xyzzy");
    assert!(page.shows("settings-nothing-found"));
}

#[gpui::test]
async fn keyboard_reaches_and_uses_the_controls(cx: &mut TestAppContext) {
    let mut page = open_page(cx, &SoundSettings::default());
    page.search("dark");
    page.visual.update(|window, cx| window.focus_next(cx));
    page.draw();
    page.visual.simulate_keystrokes("enter");
    page.draw();
    assert_eq!(
        page.take(),
        [SettingChange::Theme(ThemeChange::Mode(ThemeMode::System))],
        "the first option of the only row found"
    );
}

#[gpui::test]
fn the_key_list_names_only_commands_with_a_key(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Language::English.apply(cx);
        let sections = sections(&SoundSettings::default(), cx);
        let keys = section(&sections, "keys");
        assert_eq!(keys.rows[0].title, "New game");
        for row in &keys.rows {
            assert!(
                matches!(&row.control, Control::Text(key) if !key.is_empty()),
                "{row:?}"
            );
        }
        let found = |query: &str| keys.find(query).len();
        assert!(found("flip board") >= 2, "games and puzzles both have it");
        assert!(found("puzzles") > 3);
    });
}

#[gpui::test]
fn the_key_list_covers_reports_and_opening_practice(cx: &mut TestAppContext) {
    cx.update(|cx| {
        Language::English.apply(cx);
        let sections = sections(&SoundSettings::default(), cx);
        let keys = section(&sections, "keys");
        let shown = |area: &str| {
            let rows = keys.rows.iter().filter(|row| row.id.contains(area));
            rows.map(|row| row.title).collect::<Vec<_>>()
        };
        assert_eq!(shown("key-review-"), ["Cancel review"]);
        assert_eq!(shown("key-practice-").len(), 5);
    });
}
