//! Platform-specific shortcut labels.

use super::Language;

/// The label of the secondary command modifier on this platform.
pub fn shortcut_modifier(language: Language, is_mac: bool) -> &'static str {
    if is_mac {
        "Cmd"
    } else if language == Language::German {
        "Strg"
    } else {
        "Ctrl"
    }
}

/// The name of the shift key as it stands on keyboards of the language.
pub fn shift_name(language: Language) -> &'static str {
    match language {
        Language::English => "Shift",
        Language::German => "Umschalt",
        Language::French => "Maj",
        Language::Spanish => "Mayús",
    }
}

/// Formats a shortcut for the platform and language.
pub fn shortcut_text(language: Language, is_mac: bool, key: &str) -> String {
    format!("{}+{key}", shortcut_modifier(language, is_mac))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_text_uses_only_the_running_platform_modifier_in_both_languages() {
        assert_eq!(shortcut_text(Language::English, false, "Z"), "Ctrl+Z");
        assert_eq!(shortcut_text(Language::English, true, "Z"), "Cmd+Z");
        assert_eq!(
            shortcut_text(Language::German, false, "Enter"),
            "Strg+Enter"
        );
        assert_eq!(shortcut_text(Language::German, true, "Enter"), "Cmd+Enter");
    }
}
