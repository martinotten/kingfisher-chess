//! Matching catalogue entries to installed engines.

use kingfisher_app::install_engine::EngineEntry;

use super::view_state::EngineRow;

pub(super) fn entry_title(entry: &EngineEntry) -> String {
    if entry.version.is_empty() {
        entry.name.clone()
    } else {
        format!("{} {}", entry.name, entry.version)
    }
}

/// Folder name the installer chooses for a catalogue entry, before any numeric suffix.
fn install_folder_name(entry: &EngineEntry) -> String {
    let name: String = entry
        .name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character
            } else {
                '_'
            }
        })
        .collect();
    let version: String = entry
        .version
        .chars()
        .filter(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_')
        })
        .collect();
    if version.is_empty() {
        name
    } else {
        format!("{name}-{version}")
    }
}

/// Matches the exact install folder or a numbered collision suffix like `-2`.
fn folder_matches_entry(folder: &str, base: &str) -> bool {
    folder == base
        || folder
            .strip_prefix(base)
            .and_then(|rest| rest.strip_prefix('-'))
            .is_some_and(|suffix| {
                !suffix.is_empty() && suffix.chars().all(|character| character.is_ascii_digit())
            })
}

pub(super) fn catalogue_installed(engines: &[EngineRow], entry: &EngineEntry) -> bool {
    let title = entry_title(entry);
    let base = install_folder_name(entry);
    engines.iter().any(|row| {
        if row.engine.name().trim().eq_ignore_ascii_case(title.trim()) {
            return true;
        }
        row.engine
            .managed_folder()
            .and_then(|folder| folder.file_name())
            .and_then(|name| name.to_str())
            .is_some_and(|folder| folder_matches_entry(folder, &base))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, version: &str) -> EngineEntry {
        EngineEntry {
            name: name.to_owned(),
            version: version.to_owned(),
            os: "linux".to_owned(),
            bmi2: false,
            image: None,
            download_url: "https://example.test/engine".to_owned(),
            path: "engine".to_owned(),
            elo: None,
            download_size: None,
            checksum: None,
        }
    }

    #[test]
    fn managed_folder_names_match_the_installer_naming_and_numeric_suffixes() {
        let entry = entry("Stock fish 17", "17.0-beta/1");
        assert_eq!(install_folder_name(&entry), "Stock_fish_17-17.0-beta1");
        assert!(folder_matches_entry(
            "Stock_fish_17-17.0-beta1",
            "Stock_fish_17-17.0-beta1"
        ));
        assert!(folder_matches_entry(
            "Stock_fish_17-17.0-beta1-2",
            "Stock_fish_17-17.0-beta1"
        ));
        assert!(!folder_matches_entry(
            "Stock_fish_17-17.0-beta1-extra",
            "Stock_fish_17-17.0-beta1"
        ));
        assert!(!folder_matches_entry("Other", "Stock_fish_17-17.0-beta1"));
    }
}
