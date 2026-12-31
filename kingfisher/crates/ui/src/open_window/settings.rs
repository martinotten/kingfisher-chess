//! Loading, applying and persisting the settings owned by the flows.

mod actions;

use std::sync::Arc;

use gpui::{App, Context, WindowAppearance};

use super::Workspace;
use crate::allow_network::apply_network_allowed;
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::browse_files::apply_files_root;
use crate::draw_board::{BoardDisplay, apply_display};
use crate::play_sound::apply_sound_view;
use crate::save_game::apply_auto_save_view;
use crate::translate_text::{LanguageSetting, Language, tr};
use kingfisher_app::allow_network::NetworkPermission;
use kingfisher_app::play_sound::PlaySound;
use kingfisher_app::save_game::AutoSaveSetting;

/// Which stored settings were invalid and replaced by their defaults at startup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct SettingsReplaced {
    pub(super) appearance: bool,
    pub(super) language: bool,
    pub(super) board: bool,
    pub(super) sound: bool,
    pub(super) files: bool,
    pub(super) network: bool,
}

/// Current settings owned by the flows and loaded for the workspace.
pub(super) struct SettingsState {
    pub(super) theme: ThemeSettings,
    pub(super) language: LanguageSetting,
    pub(super) board: BoardDisplay,
    pub(super) sound: PlaySound,
    pub(super) replaced: SettingsReplaced,
    pub(super) theme_missing: bool,
    pub(super) language_missing: bool,
}

pub(super) fn system_dark(cx: &App) -> bool {
    matches!(
        cx.window_appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// Loads stored appearance and language before the window is first drawn.
pub(super) fn apply_stored_startup(cx: &mut App, services: &super::Services) {
    let choices = services.workspace.choices.as_ref();
    let (theme, _) = ThemeSettings::load(choices);
    let (language, _) = LanguageSetting::load(choices);
    apply_theme(cx, theme, system_dark(cx));
    language.apply(cx);
}

/// Loads every settings-page value and installs the globals the page reads.
pub(super) fn load_startup(cx: &mut App, services: &super::Services) -> SettingsState {
    let choices = services.workspace.choices.as_ref();
    let (theme, appearance) = ThemeSettings::load(choices);
    let (language, language_replaced) = LanguageSetting::load(choices);
    let (board, board_replaced) = BoardDisplay::load(choices);
    let (sound, sound_replaced) = PlaySound::load(choices);
    let (_, files) = kingfisher_app::browse_files::load_root(choices);
    let (_, network) = NetworkPermission::load(choices);
    apply_theme(cx, theme, system_dark(cx));
    language.apply(cx);
    apply_display(cx, board);
    apply_sound_view(cx, sound.settings().clone());
    apply_files_root(cx, services.files.root.clone());
    apply_network_allowed(cx, services.engines.permission.enabled());
    apply_auto_save_view(cx, AutoSaveSetting::default());
    SettingsState {
        theme,
        language,
        board,
        sound,
        replaced: SettingsReplaced {
            appearance,
            language: language_replaced,
            board: board_replaced,
            sound: sound_replaced,
            files,
            network,
        },
        theme_missing: !ThemeSettings::is_stored(choices),
        language_missing: !LanguageSetting::is_stored(choices),
    }
}

impl Workspace {
    pub(super) fn report_settings_startup(&mut self, cx: &mut Context<Self>) {
        let replaced = self.settings.replaced;
        let language = Language::current(cx);
        for (was_replaced, name) in [
            (replaced.appearance, tr!(language, "store.name.appearance")),
            (replaced.language, tr!(language, "store.name.language")),
            (replaced.board, tr!(language, "store.name.board")),
            (replaced.sound, tr!(language, "store.name.sound")),
            (replaced.files, tr!(language, "store.name.files")),
            (replaced.network, tr!(language, "store.name.network")),
        ] {
            if was_replaced {
                let problem = super::report_problems::store_reset_problem(language, name);
                self.emit_problem(problem, cx);
            }
        }
        if self.settings.theme_missing {
            let theme = self.settings.theme;
            self.save_theme_in_order(theme, cx);
        }
        if self.settings.language_missing {
            let language = self.settings.language;
            self.save_language_in_order(language, cx);
        }
    }

    pub(super) fn refresh_settings(&mut self, cx: &mut Context<Self>) {
        self.settings_view
            .update(cx, |view, cx| view.refresh(cx));
    }

    pub(super) fn refresh_board_views(&mut self, cx: &mut Context<Self>) {
        if let Some((_, view)) = self.active.view.clone() {
            view.update(cx, |view, cx| view.board_display_changed(cx));
        }
    }

    pub(super) fn play_move_sound(&mut self, san: &str) {
        let player = Arc::clone(&self.services.sound.player);
        self.settings.sound.play_move(player.as_ref(), san);
    }

    pub(super) fn play_game_start_sound(&mut self) {
        let player = Arc::clone(&self.services.sound.player);
        self.settings.sound.play_game_start(player.as_ref());
    }

    pub(super) fn play_game_end_sound(&mut self) {
        let player = Arc::clone(&self.services.sound.player);
        self.settings.sound.play_game_end(player.as_ref());
    }
}
