//! Creates the profile folder used for stored choices and sessions.

use std::fs;
use std::io;
use std::path::Path;

/// Creates `profile_dir` and its missing parents.
///
/// # Errors
///
/// Returns the file system error when the folder cannot be created.
pub fn create_profile_dir(profile_dir: &Path) -> io::Result<()> {
    fs::create_dir_all(profile_dir)
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn creates_missing_profile_folders_and_accepts_existing_ones() {
        let dir = tempdir().expect("temp");
        let profile = dir.path().join("nested").join("profile");
        create_profile_dir(&profile).expect("created");
        assert!(profile.is_dir());
        create_profile_dir(&profile).expect("existing folder is fine");
    }
}
