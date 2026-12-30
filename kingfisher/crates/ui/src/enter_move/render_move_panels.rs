//! Typed move entry and screen-reader status for the board input view.

use gpui::{Div, Role, SharedString, Stateful, div, prelude::*, px};
use shakmaty::Role as ChessRole;

use super::resolve_intent::{EntryValidation, MoveMachine};
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr, tr_plural};

fn entry_colours(validation: EntryValidation, theme: Theme) -> (gpui::Rgba, gpui::Rgba) {
    match validation {
        EntryValidation::Valid(_) => (theme.palette.success, theme.palette.text),
        EntryValidation::Invalid => (theme.palette.danger, theme.palette.text),
        EntryValidation::Empty | EntryValidation::Incomplete => {
            (theme.palette.border, theme.palette.text)
        }
    }
}

fn validation_message(validation: EntryValidation, language: Language) -> Option<&'static str> {
    match validation {
        EntryValidation::Invalid => Some(tr!(language, "move.entry.invalid")),
        EntryValidation::Incomplete => Some(tr!(language, "move.entry.incomplete")),
        EntryValidation::Empty | EntryValidation::Valid(_) => None,
    }
}

fn validation_row(
    message: &'static str,
    validation: EntryValidation,
    theme: Theme,
) -> Stateful<Div> {
    let colour = if validation == EntryValidation::Invalid {
        theme.palette.danger
    } else {
        theme.palette.muted_text
    };
    div()
        .id("enter-move-validation")
        .role(Role::Alert)
        .aria_label(message)
        .text_size(px(theme.text.sm))
        .text_color(colour)
        .child(message)
}

/// Renders the typed move field with live validation.
pub(crate) fn render_entry(
    machine: &MoveMachine,
    language: Language,
    theme: Theme,
) -> Stateful<Div> {
    let validation = machine.entry_validation();
    let (border, text) = entry_colours(validation, theme);
    let typed = machine.typed();
    let placeholder = typed.is_empty();
    let display: SharedString = if placeholder {
        SharedString::from(tr!(language, "move.entry.placeholder"))
    } else {
        SharedString::from(typed)
    };
    let label = tr!(language, "move.entry.label");
    let message = validation_message(validation, language);
    div()
        .id("enter-move-entry")
        .debug_selector(|| "enter-move-entry".to_owned())
        .role(Role::TextInput)
        .aria_label(label)
        .aria_value(typed.to_owned())
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .min_h(px(32.0))
        .px(px(theme.spacing.sm))
        .py(px(theme.spacing.xs))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(border)
        .bg(theme.palette.panel)
        .text_size(px(theme.text.md))
        .text_color(if placeholder {
            theme.palette.muted_text
        } else {
            text
        })
        .child(display)
        .children(message.map(|message| validation_row(message, validation, theme)))
}

/// The screen-reader description of selection and premove status.
pub(crate) fn status_description(machine: &MoveMachine, language: Language) -> String {
    let destinations = machine.destinations();
    let mut lines: Vec<String> = Vec::new();
    if machine.selected().is_some() && !destinations.is_empty() {
        lines.push(tr_plural!(
            language,
            "move.destinations.one",
            "move.destinations.other",
            destinations.len() as u64
        ));
    }
    if !machine.premoves().is_empty() {
        lines.push(tr!(language, "move.premove_queued").to_owned());
    }
    lines.join(", ")
}

/// The translated label for a promotion role.
pub(crate) fn role_label(language: Language, role: ChessRole) -> &'static str {
    match role {
        ChessRole::Queen => tr!(language, "move.promotion.queen"),
        ChessRole::Rook => tr!(language, "move.promotion.rook"),
        ChessRole::Bishop => tr!(language, "move.promotion.bishop"),
        _ => tr!(language, "move.promotion.knight"),
    }
}
