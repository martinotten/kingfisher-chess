//! Settings page events: apply changes immediately and persist in order.

use std::sync::Arc;

use gpui::{App, Context, WeakEntity};
use kingfisher_app::play_sound::{PlaySound, SoundCollection};
use kingfisher_app::save_game::AutoSaveSetting;

use super::system_dark;
use crate::allow_network::apply_network_allowed;
use crate::apply_theme::{
    Accent, BoardColours, MAX_FONT_SIZE, MIN_FONT_SIZE, ThemeMode, ThemeSettings, apply_theme,
};
use crate::draw_board::{BoardDisplay, Coordinates, apply_display};
use crate::play_sound::apply_sound_view;
use crate::save_game::apply_auto_save_view;
use crate::show_settings::SettingsEvent;
use crate::translate_text::LanguageSetting;
use crate::open_window::Workspace;

pub(super) fn defer_settings_event(
    weak: WeakEntity<Workspace>,
    event: SettingsEvent,
    cx: &mut App,
) {
    crate::open_window::start_workspace::defer_update(cx, weak, move |workspace, cx| {
        workspace.on_settings_event(event, cx);
    });
}

impl Workspace {
    pub(in crate::open_window) fn wire_settings_view(&mut self, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        self.settings_view.update(cx, |view, cx| {
            view.set_event_handler(move |event, cx| defer_settings_event(weak.clone(), event, cx));
            cx.notify();
        });
    }

    pub(super) fn on_settings_event(
        &mut self,
        event: SettingsEvent,
        cx: &mut Context<Self>,
    ) {
        let value = event.value.as_deref().unwrap_or_default();
        match event.action {
            "theme.mode" => self.set_theme_mode(value, cx),
            "theme.accent" => self.set_theme_accent(value, cx),
            "theme.font_size.decrease" => self.step_font_size(-1.0, cx),
            "theme.font_size.increase" => self.step_font_size(1.0, cx),
            "theme.board_colours" => self.set_board_colours(value, cx),
            "language.set" => self.set_language(value, cx),
            "board.coordinates" => self.set_coordinates(value, cx),
            "board.legal_moves" => self.toggle_board_boolean(|display| &mut display.legal_moves, cx),
            "board.last_move" => self.toggle_board_boolean(|display| &mut display.last_move, cx),
            "board.arrows" => self.toggle_board_boolean(|display| &mut display.arrows, cx),
            "files.choose_folder" => self.choose_files_folder(cx),
            "files.auto_save" => self.toggle_auto_save(cx),
            "network.toggle" => self.toggle_network(cx),
            "sound.enabled" => self.toggle_sound_enabled(cx),
            "sound.volume.decrease" => self.step_sound_volume(-0.05, cx),
            "sound.volume.increase" => self.step_sound_volume(0.05, cx),
            "sound.collection" => self.set_sound_collection(value, cx),
            "sound.test" => self.test_sound(),
            "reset" => self.reset_section(value, cx),
            _ => {}
        }
    }

    fn set_theme_mode(&mut self, value: &str, cx: &mut Context<Self>) {
        let mode = match value {
            "light" => ThemeMode::Light,
            "dark" => ThemeMode::Dark,
            "system" => ThemeMode::System,
            _ => return,
        };
        self.settings.theme.mode = mode;
        self.after_theme_change(cx);
    }

    fn set_theme_accent(&mut self, value: &str, cx: &mut Context<Self>) {
        let accent = match value {
            "blue" => Accent::Blue,
            "teal" => Accent::Teal,
            "violet" => Accent::Violet,
            _ => return,
        };
        self.settings.theme.accent = accent;
        self.after_theme_change(cx);
    }

    fn set_board_colours(&mut self, value: &str, cx: &mut Context<Self>) {
        let Some(scheme) = BoardColours::ALL
            .into_iter()
            .find(|scheme| scheme.id() == value)
        else {
            return;
        };
        self.settings.theme.board_colours = scheme;
        self.after_theme_change(cx);
    }

    fn step_font_size(&mut self, delta: f32, cx: &mut Context<Self>) {
        let next = (self.settings.theme.base_font_size + delta)
            .clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
        self.settings.theme.base_font_size = next;
        self.after_theme_change(cx);
    }

    fn after_theme_change(&mut self, cx: &mut Context<Self>) {
        let dark = system_dark(cx);
        apply_theme(cx, self.settings.theme, dark);
        let theme = self.settings.theme;
        self.save_theme_in_order(theme, cx);
        self.refresh_settings(cx);
        cx.notify();
    }

    fn set_language(&mut self, value: &str, cx: &mut Context<Self>) {
        let Some(language) = LanguageSetting::from_id(value) else {
            return;
        };
        self.settings.language = language;
        language.apply(cx);
        self.save_language_in_order(language, cx);
        self.refresh_settings(cx);
        cx.notify();
    }

    fn set_coordinates(&mut self, value: &str, cx: &mut Context<Self>) {
        let coordinates = match value {
            "off" => Coordinates::Off,
            "inside" => Coordinates::Inside,
            "outside" => Coordinates::Outside,
            _ => return,
        };
        self.settings.board.coordinates = coordinates;
        self.after_board_change(cx);
    }

    fn toggle_board_boolean(
        &mut self,
        field: impl FnOnce(&mut BoardDisplay) -> &mut bool,
        cx: &mut Context<Self>,
    ) {
        let slot = field(&mut self.settings.board);
        *slot = !*slot;
        self.after_board_change(cx);
    }

    fn after_board_change(&mut self, cx: &mut Context<Self>) {
        apply_display(cx, self.settings.board);
        let board = self.settings.board;
        self.save_board_display_in_order(board, cx);
        self.refresh_board_views(cx);
        self.refresh_settings(cx);
        cx.notify();
    }

    fn toggle_auto_save(&mut self, cx: &mut Context<Self>) {
        let next = !self.saving.auto_save_setting.enabled;
        self.set_auto_save(next, cx);
        apply_auto_save_view(cx, AutoSaveSetting { enabled: next });
        self.refresh_settings(cx);
    }

    fn toggle_network(&mut self, cx: &mut Context<Self>) {
        let next = !self.services.engines.permission.enabled();
        self.set_network_allowed(next, cx);
        apply_network_allowed(cx, next);
        self.refresh_settings(cx);
    }

    fn toggle_sound_enabled(&mut self, cx: &mut Context<Self>) {
        let next = !self.settings.sound.settings().enabled();
        self.settings.sound.set_enabled(next);
        self.after_sound_change(cx);
    }

    fn step_sound_volume(&mut self, delta: f32, cx: &mut Context<Self>) {
        let next = (self.settings.sound.settings().volume() + delta).clamp(0.0, 1.0);
        self.settings.sound.set_volume(next);
        self.after_sound_change(cx);
    }

    fn set_sound_collection(&mut self, value: &str, cx: &mut Context<Self>) {
        let Some(collection) = SoundCollection::from_id(value) else {
            return;
        };
        self.settings.sound.set_collection(collection);
        self.after_sound_change(cx);
    }

    fn after_sound_change(&mut self, cx: &mut Context<Self>) {
        let settings = self.settings.sound.settings().clone();
        apply_sound_view(cx, settings.clone());
        self.save_sound_in_order(settings, cx);
        self.refresh_settings(cx);
        cx.notify();
    }

    fn test_sound(&mut self) {
        let player = Arc::clone(&self.services.sound.player);
        self.settings.sound.play_test(player.as_ref());
    }

    fn reset_section(&mut self, section: &str, cx: &mut Context<Self>) {
        match section {
            "appearance" => self.reset_appearance(cx),
            "files" => self.reset_files(cx),
            "network" => {
                self.set_network_allowed(true, cx);
                apply_network_allowed(cx, true);
                self.refresh_settings(cx);
            }
            "sound" => {
                self.settings.sound = PlaySound::new(Default::default());
                self.after_sound_change(cx);
            }
            _ => {}
        }
    }

    fn reset_appearance(&mut self, cx: &mut Context<Self>) {
        self.settings.theme = ThemeSettings::default();
        self.settings.language = LanguageSetting::default();
        self.settings.board = BoardDisplay::default();
        let dark = system_dark(cx);
        apply_theme(cx, self.settings.theme, dark);
        self.settings.language.apply(cx);
        apply_display(cx, self.settings.board);
        let theme = self.settings.theme;
        let language = self.settings.language;
        let board = self.settings.board;
        self.save_theme_in_order(theme, cx);
        self.save_language_in_order(language, cx);
        self.save_board_display_in_order(board, cx);
        self.refresh_board_views(cx);
        self.refresh_settings(cx);
        cx.notify();
    }

    fn reset_files(&mut self, cx: &mut Context<Self>) {
        self.set_auto_save(true, cx);
        apply_auto_save_view(cx, AutoSaveSetting { enabled: true });
        self.reset_files_folder(cx);
        self.refresh_settings(cx);
    }
}
