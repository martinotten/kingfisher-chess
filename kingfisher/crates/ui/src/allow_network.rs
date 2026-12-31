//! Network permission rows supplied for the settings page.

use gpui::{App, Global};

use crate::describe_settings::{Control, Row, Section};
use crate::translate_text::{Language, tr};

/// Current network permission, kept for the settings page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NetworkAllowedView(pub bool);

impl Global for NetworkAllowedView {}

/// Installs the current network permission for the settings page.
pub fn apply_network_allowed(cx: &mut App, allowed: bool) {
    cx.set_global(NetworkAllowedView(allowed));
}

/// Reads the installed network permission.
pub fn current_network_allowed(cx: &App) -> bool {
    cx.try_global::<NetworkAllowedView>()
        .map(|view| view.0)
        .unwrap_or(true)
}

/// Builds the network section owned by the network permission.
pub fn settings_section(cx: &App) -> Section {
    let language = Language::current(cx);
    Section::new(
        "network",
        tr!(language, "settings.section.network"),
        tr!(language, "settings.section.network.description"),
    )
    .words(&[
        "network", "online", "internet", "engines", "netzwerk", "online", "engine",
    ])
    .row(
        Row::new(
            "network-access",
            tr!(language, "settings.network_access"),
            tr!(language, "settings.network_access.description"),
            Control::Toggle {
                checked: current_network_allowed(cx),
                action: "network.toggle",
            },
        )
        .words(&["network", "access", "online", "internet", "netzwerk", "zugriff"]),
    )
}
