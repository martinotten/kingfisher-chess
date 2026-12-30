//! Finds the profile folder for settings and sessions.

use std::ffi::OsString;
use std::path::PathBuf;

/// Folder name used under the platform data directory.
pub const DATA_FOLDER: &str = "io.github.martinotten.kingfisher-chess";

/// Environment variable that overrides the profile folder.
pub const DATA_DIR_ENV: &str = "KINGFISHER_DATA_DIR";

/// Finds the profile folder from the current environment.
pub fn find_data_dir() -> PathBuf {
    find_data_dir_with(|key| std::env::var_os(key), std::env::current_dir().ok())
}

/// Finds the profile folder from explicit environment values and current directory.
pub fn find_data_dir_with(env: impl Fn(&str) -> Option<OsString>, cwd: Option<PathBuf>) -> PathBuf {
    if let Some(custom) = env(DATA_DIR_ENV).filter(|value| !value.is_empty()) {
        return PathBuf::from(custom);
    }
    let base = platform_base(&env);
    let folder = base.unwrap_or_else(|| cwd.unwrap_or_else(|| PathBuf::from(".")));
    folder.join(DATA_FOLDER)
}

fn platform_base(env: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        return env("HOME").map(|home| PathBuf::from(home).join("Library/Application Support"));
    }
    if cfg!(windows) {
        return env("APPDATA").map(PathBuf::from);
    }
    if let Some(data) = env("XDG_DATA_HOME").filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(data));
    }
    env("HOME").map(|home| PathBuf::from(home).join(".local/share"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env_pairs<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        move |key| {
            pairs
                .iter()
                .find(|(name, _)| *name == key)
                .map(|(_, value)| OsString::from(value))
        }
    }

    #[test]
    fn custom_environment_variable_overrides_the_platform_folder() {
        let dir = find_data_dir_with(
            env_pairs(&[(DATA_DIR_ENV, "/custom/profile"), ("HOME", "/home/user")]),
            Some(PathBuf::from("/cwd")),
        );
        assert_eq!(dir, PathBuf::from("/custom/profile"));
    }

    #[test]
    fn platform_base_uses_xdg_data_home_then_home_then_current_directory() {
        let xdg = find_data_dir_with(
            env_pairs(&[("XDG_DATA_HOME", "/data"), ("HOME", "/home/user")]),
            Some(PathBuf::from("/cwd")),
        );
        let expected_xdg = if cfg!(target_os = "macos") {
            PathBuf::from("/home/user/Library/Application Support").join(DATA_FOLDER)
        } else if cfg!(windows) {
            PathBuf::from("/cwd").join(DATA_FOLDER)
        } else {
            PathBuf::from("/data").join(DATA_FOLDER)
        };
        assert_eq!(xdg, expected_xdg);
        let home = find_data_dir_with(
            env_pairs(&[("HOME", "/home/user")]),
            Some(PathBuf::from("/cwd")),
        );
        assert!(home.to_string_lossy().ends_with(DATA_FOLDER));
        let cwd = find_data_dir_with(env_pairs(&[]), Some(PathBuf::from("/cwd")));
        assert_eq!(cwd, PathBuf::from("/cwd").join(DATA_FOLDER));
        let bare = find_data_dir_with(env_pairs(&[]), None);
        assert_eq!(bare, PathBuf::from(".").join(DATA_FOLDER));
        let empty_override = find_data_dir_with(
            env_pairs(&[(DATA_DIR_ENV, ""), ("HOME", "/home/user")]),
            None,
        );
        assert!(empty_override.to_string_lossy().ends_with(DATA_FOLDER));
    }

    #[test]
    fn default_environment_returns_a_folder() {
        let dir = find_data_dir();
        assert!(!dir.as_os_str().is_empty());
    }
}
