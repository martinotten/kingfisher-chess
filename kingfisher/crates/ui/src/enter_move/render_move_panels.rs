//! Typed move entry and status lines for the board input view.

use gpui::{Div, Role, SharedString, Stateful, div, prelude::*, px};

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

/// Renders selection, destination and premove status text.
pub(crate) fn render_status(
    machine: &MoveMachine,
    language: Language,
    theme: Theme,
) -> Option<Stateful<Div>> {
    let destinations = machine.destinations();
    let mut lines: Vec<SharedString> = Vec::new();
    if machine.selected().is_some() && !destinations.is_empty() {
        lines.push(SharedString::from(tr_plural!(
            language,
            "move.destinations.one",
            "move.destinations.other",
            destinations.len() as u64
        )));
    }
    if !machine.premoves().is_empty() {
        lines.push(SharedString::from(tr!(language, "move.premove_queued")));
    }
    if lines.is_empty() {
        return None;
    }
    let description = SharedString::from(
        lines
            .iter()
            .map(SharedString::as_ref)
            .collect::<Vec<&str>>()
            .join(", "),
    );
    Some(
        div()
            .id("enter-move-status")
            .role(Role::Group)
            .aria_label(description)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .text_size(px(theme.text.sm))
            .text_color(theme.palette.muted_text)
            .children(lines),
    )
}
