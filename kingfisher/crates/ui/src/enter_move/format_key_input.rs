//! Mapping GPUI keyboard and pointer data to the plain input types.

use gpui::{KeyDownEvent, Modifiers as GpuiModifiers};
use shakmaty::Role;

use super::resolve_intent::{KeyInput, Modifiers};

pub(super) fn map_modifiers(modifiers: GpuiModifiers) -> Modifiers {
    Modifiers {
        shift: modifiers.shift,
        alt: modifiers.alt,
        ctrl: modifiers.control,
        meta: modifiers.platform,
    }
}

pub(super) fn key_from_event(event: &KeyDownEvent) -> Option<KeyInput> {
    match event.keystroke.key.as_str() {
        "left" => Some(KeyInput::Left),
        "right" => Some(KeyInput::Right),
        "up" => Some(KeyInput::Up),
        "down" => Some(KeyInput::Down),
        "home" => Some(KeyInput::Home),
        "end" => Some(KeyInput::End),
        "enter" => Some(KeyInput::Enter),
        "escape" => Some(KeyInput::Escape),
        "backspace" => Some(KeyInput::Backspace),
        "space" => Some(KeyInput::Space),
        _ => character_from_event(event),
    }
}

fn character_from_event(event: &KeyDownEvent) -> Option<KeyInput> {
    let stroke = &event.keystroke;
    let text = stroke
        .key_char
        .as_deref()
        .filter(|text| text.chars().count() == 1)
        .or_else(|| (stroke.key.chars().count() == 1).then_some(stroke.key.as_str()))?;
    let character = text.chars().next()?;
    character
        .is_ascii_graphic()
        .then_some(KeyInput::Character(character))
}

pub(super) fn role_tag(role: Role) -> &'static str {
    match role {
        Role::Queen => "queen",
        Role::Rook => "rook",
        Role::Bishop => "bishop",
        _ => "knight",
    }
}
