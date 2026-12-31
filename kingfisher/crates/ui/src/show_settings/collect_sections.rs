//! Collecting the sections of the page from the owners of the settings.

use std::path::Path;

use gpui::App;
use kingfisher_app::check_update::UpdateState;
use kingfisher_app::play_sound::SoundSettings;
use kingfisher_app::save_game::AutoSaveSetting;

use super::list_shortcuts::shortcut_rows;
use crate::apply_theme::{ThemeChange, ThemeSettings};
use crate::assign_keys::{KeyChange, KeyRecording, NamedCommand};
use crate::browse_files::FolderChange;
use crate::check_update::UpdateAction;
use crate::describe_settings::Section;
use crate::draw_board::{BoardChange, BoardDisplay};
use crate::enter_move::{EntryChange, MoveEntry};
use crate::find_help::HelpAction;
use crate::play_sound::SoundChange;
use crate::translate_text::{Language, LanguageSetting, tr};
use crate::write_moves::PieceNames;

/// The values the page shows, each still belonging to its owner.
pub struct SettingValues<'a> {
    /// Colours and font size.
    pub theme: ThemeSettings,
    /// Language of the window.
    pub language: LanguageSetting,
    /// What boards show.
    pub board: BoardDisplay,
    /// How moves are entered.
    pub entry: MoveEntry,
    /// How the pieces are written in moves.
    pub names: PieceNames,
    /// Folder of the Files page.
    pub folder: &'a Path,
    /// Automatic saving.
    pub auto_save: AutoSaveSetting,
    /// Whether network access is allowed.
    pub network: bool,
    /// Sound settings.
    pub sound: &'a SoundSettings,
    /// The folder with everything the program keeps.
    pub data_dir: &'a Path,
    /// The running version.
    pub version: &'a str,
    /// What is known about newer versions.
    pub update: &'a UpdateState,
    /// Commands of the window itself.
    pub window_commands: Vec<NamedCommand>,
    /// Keys of the window that never change, with the names of what they do.
    pub fixed_keys: [(&'static str, String); 3],
    /// The command waiting for its new key.
    pub recording: Option<KeyRecording>,
}

/// A change a person asked for, tagged with the owner that carries it out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SettingChange {
    /// Colours and font size.
    Theme(ThemeChange),
    /// Language of the window.
    Language(LanguageSetting),
    /// What boards show.
    Board(BoardChange),
    /// How moves are entered.
    Entry(EntryChange),
    /// How the pieces are written in moves.
    PieceNames(PieceNames),
    /// Folder of the Files page.
    Folder(FolderChange),
    /// Automatic saving.
    AutoSave(AutoSaveSetting),
    /// Network access.
    Network(bool),
    /// Sound settings.
    Sound(SoundChange),
    /// Keys of the commands.
    Keys(KeyChange),
    /// Newer versions.
    Update(UpdateAction),
    /// Data and help.
    Help(HelpAction),
}

/// Builds all sections from top to bottom.
pub fn collect_sections(values: &SettingValues<'_>, cx: &App) -> Vec<Section<SettingChange>> {
    let language = Language::current(cx);
    vec![
        appearance(values, language),
        board(values, language),
        files(values, language),
        network(values, language),
        sound(values, language),
        keys(values, cx),
        about(values, language),
    ]
}

fn appearance(values: &SettingValues<'_>, language: Language) -> Section<SettingChange> {
    Section::new(
        "appearance",
        tr!(language, "settings.section.appearance"),
        tr!(language, "settings.section.appearance.description"),
    )
    .settings(
        values.theme.rows(language),
        ThemeChange::Reset,
        SettingChange::Theme,
    )
    .settings(
        values.language.rows(language),
        LanguageSetting::default(),
        SettingChange::Language,
    )
}

fn board(values: &SettingValues<'_>, language: Language) -> Section<SettingChange> {
    Section::new(
        "board",
        tr!(language, "settings.section.board"),
        tr!(language, "settings.section.board.description"),
    )
    .settings(
        values.board.rows(language),
        BoardChange::Reset,
        SettingChange::Board,
    )
    .settings(
        values.entry.rows(language),
        EntryChange::Reset,
        SettingChange::Entry,
    )
    .settings(
        values.names.rows(language),
        PieceNames::default(),
        SettingChange::PieceNames,
    )
}

fn files(values: &SettingValues<'_>, language: Language) -> Section<SettingChange> {
    Section::new(
        "files",
        tr!(language, "settings.section.files"),
        tr!(language, "settings.section.files.description"),
    )
    .settings(
        crate::browse_files::folder_rows(values.folder, language),
        FolderChange::Reset,
        SettingChange::Folder,
    )
    .settings(
        crate::save_game::auto_save_rows(values.auto_save, language),
        AutoSaveSetting::default(),
        SettingChange::AutoSave,
    )
}

fn network(values: &SettingValues<'_>, language: Language) -> Section<SettingChange> {
    Section::new(
        "network",
        tr!(language, "settings.section.network"),
        tr!(language, "settings.section.network.description"),
    )
    .settings(
        crate::allow_network::rows(values.network, language),
        true,
        SettingChange::Network,
    )
}

fn sound(values: &SettingValues<'_>, language: Language) -> Section<SettingChange> {
    Section::new(
        "sound",
        tr!(language, "settings.section.sound"),
        tr!(language, "settings.section.sound.description"),
    )
    .settings(
        crate::play_sound::rows(values.sound, language),
        SoundChange::Reset,
        SettingChange::Sound,
    )
}

fn keys(values: &SettingValues<'_>, cx: &App) -> Section<SettingChange> {
    let language = Language::current(cx);
    Section::new(
        "keys",
        tr!(language, "settings.section.shortcuts"),
        tr!(language, "settings.section.shortcuts.description"),
    )
    .settings(
        shortcut_rows(values, cx),
        KeyChange::Reset,
        SettingChange::Keys,
    )
}

fn about(values: &SettingValues<'_>, language: Language) -> Section<SettingChange> {
    let rows = crate::check_update::rows(values.version, values.update, language);
    let help = crate::find_help::rows(values.data_dir, language);
    Section::new(
        "about",
        tr!(language, "settings.section.about"),
        tr!(language, "settings.section.about.description"),
    )
    .actions(rows, SettingChange::Update)
    .actions(help, SettingChange::Help)
}
