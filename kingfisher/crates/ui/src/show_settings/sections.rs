//! Composition of all sections supplied by setting-owning modules.

use gpui::App;

use super::keyboard::shortcuts_section;
use crate::describe_settings::Section;

/// Collects and merges the sections from every module that owns settings.
pub fn collect_sections(cx: &App) -> Vec<Section> {
    Section::merge_all([
        crate::apply_theme::settings_section(cx),
        crate::translate_text::settings_section(cx),
        crate::draw_board::settings_section(cx),
        crate::browse_files::settings_section(cx),
        crate::save_game::settings_section(cx),
        crate::allow_network::settings_section(cx),
        crate::play_sound::settings_section(cx),
        shortcuts_section(cx),
    ])
}
