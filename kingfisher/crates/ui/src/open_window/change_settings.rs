//! Applying, remembering and showing the settings of the window.

use std::sync::Arc;

use gpui::{App, AppContext as _, Context, Entity, WeakEntity, WindowAppearance};
use kingfisher_app::allow_network::NetworkPermission;
use kingfisher_app::explore_online::OnlineSettings;
use kingfisher_app::play_sound::{PlaySound, SoundChoice, SoundSettings};

use super::change_keys::KeySettings;
use super::list_commands::window_commands;
use super::press_shortcuts::fixed_keys;
use super::report_problems::store_reset_problem;
use super::show_menus::show_menus;
use super::start_workspace::defer_update;
use super::{Page, Services, Workspace};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::browse_files::FolderChange;
use crate::draw_board::{BoardChange, BoardDisplay};
use crate::enter_move::MoveEntry;
use crate::play_sound::SoundChange;
use crate::show_settings::{SettingChange, SettingValues, ShowSettingsView, collect_sections};
use crate::translate_text::{Language, LanguageSetting, tr};
use crate::write_moves::PieceNames;
use kingfisher_app::practice_openings::PracticeSettings;

const THEME_KEY: &str = "apply_theme";
const LANGUAGE_KEY: &str = "translate_text.language";
const BOARD_KEY: &str = "draw_board";
const ENTRY_KEY: &str = "enter_move";
const NAMES_KEY: &str = "write_moves";
const SOUND_KEY: &str = "play_sound";

type SettingName = fn(Language) -> &'static str;

/// What the person reads when stored settings were unusable, in the order they are loaded.
const SETTING_NAMES: [SettingName; 9] = [
    |language| tr!(language, "store.name.appearance"),
    |language| tr!(language, "store.name.language"),
    |language| tr!(language, "store.name.board"),
    |language| tr!(language, "store.name.sound"),
    |language| tr!(language, "store.name.practice_settings"),
    |language| tr!(language, "store.name.network"),
    |language| tr!(language, "store.name.online_settings"),
    |language| tr!(language, "store.name.files"),
    |language| tr!(language, "store.name.keys"),
];

/// The settings page and the values no other flow of the window holds.
pub(super) struct SettingsState {
    pub(super) view: Entity<ShowSettingsView>,
    theme: ThemeSettings,
    language: LanguageSetting,
    board: BoardDisplay,
    entry: MoveEntry,
    names: PieceNames,
    pub(super) keys: KeySettings,
    sound: PlaySound,
    /// Names of the settings that could not be read.
    replaced: Vec<SettingName>,
}

impl SettingsState {
    /// Reads and applies the settings before anything is drawn.
    pub(super) fn load(services: &Services, cx: &mut App) -> Self {
        let choices = services.workspace.choices.as_ref();
        let (theme, theme_replaced) = ThemeSettings::load(choices);
        let (language, language_replaced) = LanguageSetting::load(choices);
        let (board, board_replaced) = BoardDisplay::load(choices);
        let (entry, entry_replaced) = MoveEntry::load(choices);
        let (names, names_replaced) = PieceNames::load(choices);
        let (keys, keys_replaced) = KeySettings::load(choices, cx);
        let (sound, sound_replaced) = PlaySound::load(choices);
        let (_, practice_replaced) = PracticeSettings::load(choices);
        let (_, network_replaced) = NetworkPermission::load(choices);
        let (_, online_replaced) = OnlineSettings::load(choices);
        let (_, folder_replaced) = kingfisher_app::browse_files::load_root(choices);
        language.apply(cx);
        show_theme(theme, cx);
        board.apply(cx);
        entry.apply(cx);
        names.apply(cx);
        let replaced: [bool; SETTING_NAMES.len()] = [
            theme_replaced,
            language_replaced,
            board_replaced || entry_replaced || names_replaced,
            sound_replaced,
            practice_replaced,
            network_replaced,
            online_replaced,
            folder_replaced,
            keys_replaced,
        ];
        let replaced = replaced.into_iter().zip(SETTING_NAMES);
        let replaced = replaced.filter(|(replaced, _)| *replaced);
        Self {
            view: cx.new(ShowSettingsView::new),
            theme,
            language,
            board,
            entry,
            names,
            keys,
            sound,
            replaced: replaced.map(|(_, name)| name).collect(),
        }
    }

    /// Turns light or dark together with the system.
    pub(super) fn follow_system(&self, cx: &mut App) {
        show_theme(self.theme, cx);
        cx.refresh_windows();
    }
}

fn defer_change(weak: WeakEntity<Workspace>, change: SettingChange, cx: &mut App) {
    defer_update(cx, weak, move |workspace, cx| {
        workspace.change_setting(change, cx);
    });
}

fn show_theme(theme: ThemeSettings, cx: &mut App) {
    let dark = matches!(
        cx.window_appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    );
    apply_theme(cx, theme, dark);
}

impl Workspace {
    pub(super) fn wire_settings_view(&mut self, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        self.settings.view.update(cx, |view, _| {
            view.set_change_handler(move |change, cx| defer_change(weak.clone(), change, cx));
        });
    }

    pub(super) fn report_replaced_settings(&mut self, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        for name in std::mem::take(&mut self.settings.replaced) {
            self.emit_problem(store_reset_problem(language, name(language)), cx);
        }
    }

    /// Shows the current values when the Settings page is visible.
    pub(super) fn sync_settings_page(&mut self, cx: &mut Context<Self>) {
        if self.pages.page() != Page::Settings {
            return;
        }
        let language = Language::current(cx);
        let values = SettingValues {
            theme: self.settings.theme,
            language: self.settings.language,
            board: self.settings.board,
            entry: self.settings.entry,
            names: self.settings.names,
            folder: self.files.root(),
            auto_save: self.saving.auto_save_setting,
            network: self.services.engines.permission.enabled(),
            sound: self.settings.sound.settings(),
            data_dir: &self.services.game.data_dir,
            version: self.services.updates.current,
            update: &self.update,
            window_commands: window_commands(language, cx.platform_info().is_mac()),
            fixed_keys: fixed_keys(language, cx.platform_info().is_mac()),
            recording: self.settings.keys.recording,
        };
        let sections = collect_sections(&values, cx);
        self.settings
            .view
            .update(cx, |view, cx| view.show(sections, cx));
    }

    /// Shows or hides the evaluation bar and the arrows of the engines.
    pub(super) fn toggle_evaluation(&mut self, cx: &mut Context<Self>) {
        let shown = self.settings.board.evaluation;
        self.change_setting(SettingChange::Board(BoardChange::Evaluation(!shown)), cx);
    }

    fn change_setting(&mut self, change: SettingChange, cx: &mut Context<Self>) {
        match change {
            SettingChange::Theme(change) => {
                let theme = self.settings.theme.changed(change);
                self.settings.theme = theme;
                show_theme(theme, cx);
                self.save_setting_in_order(THEME_KEY, move |store| theme.save(store), cx);
            }
            SettingChange::Language(language) => {
                self.settings.language = language;
                language.apply(cx);
                show_menus(cx);
                self.save_setting_in_order(LANGUAGE_KEY, move |store| language.save(store), cx);
            }
            SettingChange::Board(change) => {
                let board = self.settings.board.changed(change);
                self.settings.board = board;
                board.apply(cx);
                self.save_setting_in_order(BOARD_KEY, move |store| board.save(store), cx);
            }
            SettingChange::Entry(change) => {
                let entry = self.settings.entry.changed(change);
                self.settings.entry = entry;
                entry.apply(cx);
                self.save_setting_in_order(ENTRY_KEY, move |store| entry.save(store), cx);
            }
            SettingChange::PieceNames(names) => {
                self.settings.names = names;
                names.apply(cx);
                self.save_setting_in_order(NAMES_KEY, move |store| names.save(store), cx);
            }
            SettingChange::Folder(FolderChange::Choose) => self.choose_files_folder(cx),
            SettingChange::Folder(FolderChange::Reset) => self.reset_files_folder(cx),
            SettingChange::AutoSave(setting) => self.set_auto_save(setting.enabled, cx),
            SettingChange::Network(allowed) => self.set_network_allowed(allowed, cx),
            SettingChange::Sound(change) => self.change_sound(change, cx),
            SettingChange::Keys(change) => self.change_keys(change, cx),
            SettingChange::Update(action) => self.on_update_action(action, cx),
            SettingChange::Help(action) => self.on_help_action(action, cx),
        }
        self.sync_settings_page(cx);
        cx.refresh_windows();
    }

    fn change_sound(&mut self, change: SoundChange, cx: &mut Context<Self>) {
        let sound = &mut self.settings.sound;
        match change {
            SoundChange::Enabled(enabled) => sound.set_enabled(enabled),
            SoundChange::Volume(volume) => sound.set_volume(volume),
            SoundChange::Collection(collection) => sound.set_collection(collection),
            SoundChange::Test => {
                sound.play_test(self.services.sound.as_ref());
                return;
            }
            SoundChange::Reset => *sound = PlaySound::new(SoundSettings::default()),
        }
        let settings = sound.settings().clone();
        self.save_setting_in_order(SOUND_KEY, move |store| settings.save(store), cx);
    }

    /// Plays a sound a view reported, as the settings say.
    pub(super) fn play_sound(&self, choice: SoundChoice) {
        let player = Arc::clone(&self.services.sound);
        self.settings.sound.play(player.as_ref(), choice);
    }
}
