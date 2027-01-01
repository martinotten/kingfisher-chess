//! Writes down where the program failed, for a later report of the problem.
//!
//! An installed program has no console, so without this file nothing would be
//! left of a crash. The file never leaves the computer by itself.

use std::backtrace::Backtrace;
use std::fmt::Display;
use std::fs::{self, OpenOptions};
use std::io::{self, Write as _};
use std::panic;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Name of the file in the data folder.
pub const ERRORS_FILE: &str = "errors.log";

/// A longer file starts anew, so a failure in a loop cannot fill the disk.
const MAX_BYTES: u64 = 1024 * 1024;

/// Adds every later panic of this process to the errors file in `folder`.
pub fn record_panics(folder: &Path, version: &'static str) {
    let file = folder.join(ERRORS_FILE);
    let usual = panic::take_hook();
    panic::set_hook(Box::new(move |panic| {
        // Failing to write must not hide the panic itself.
        drop(record(&file, version, panic, SystemTime::now()));
        usual(panic);
    }));
}

fn record(file: &PathBuf, version: &str, failure: &dyn Display, now: SystemTime) -> io::Result<()> {
    let is_long = fs::metadata(file).is_ok_and(|file| file.len() > MAX_BYTES);
    let mut log = OpenOptions::new()
        .create(true)
        .write(true)
        .append(!is_long)
        .truncate(is_long)
        .open(file)?;
    let seconds = now.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let system = (std::env::consts::OS, std::env::consts::ARCH);
    let steps = Backtrace::force_capture();
    let entry = format!(
        "Kingfisher {version} on {} {}, {seconds} s after 1970\n{failure}\n{steps}\n\n",
        system.0, system.1
    );
    log.write_all(entry.as_bytes())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tempfile::tempdir;

    use super::*;

    #[test]
    fn a_panic_is_written_down_and_still_reaches_the_usual_place() {
        let folder = tempdir().unwrap();
        record_panics(folder.path(), "1.2.3");
        let failed = std::thread::spawn(|| panic!("the knight fell over")).join();
        assert!(failed.is_err());
        let text = fs::read_to_string(folder.path().join(ERRORS_FILE)).unwrap();
        assert!(text.contains("Kingfisher 1.2.3 on "));
        assert!(text.contains("the knight fell over"));
        assert!(text.contains("record_panics.rs"));
    }

    #[test]
    fn failures_are_added_until_the_file_is_long() {
        let folder = tempdir().unwrap();
        let file = folder.path().join(ERRORS_FILE);
        let now = UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        record(&file, "1", &"first", now).unwrap();
        record(&file, "1", &"second", now).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("first") && text.contains("second"));
        assert!(text.contains("1700000000 s after 1970"));

        // Several long failures fit into one report.
        fs::write(&file, "x".repeat(900_000)).unwrap();
        record(&file, "1", &"kept", now).unwrap();
        assert!(fs::read_to_string(&file).unwrap().starts_with('x'));

        let full = usize::try_from(MAX_BYTES).unwrap();
        fs::write(&file, "x".repeat(full)).unwrap();
        record(&file, "1", &"third", now).unwrap();
        assert!(fs::metadata(&file).unwrap().len() > MAX_BYTES);
        record(&file, "1", &"fourth", now).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("Kingfisher") && text.contains("fourth"));
        assert!(!text.contains("third"));
    }

    #[test]
    fn a_missing_folder_is_an_error_of_the_file_only() {
        let missing = PathBuf::from("/no/such/folder/errors.log");
        assert!(record(&missing, "1", &"lost", UNIX_EPOCH).is_err());
    }
}
