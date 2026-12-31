//! CI trusts only the exit code, so these tests run the real binary.

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

type TestResult = Result<(), Box<dyn Error>>;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn run_checks(root: &Path) -> Result<(Option<i32>, String), Box<dyn Error>> {
    let output = Command::new(env!("CARGO_BIN_EXE_kingfisher-checks"))
        .arg(root)
        .output()?;
    let text = String::from_utf8(output.stdout)? + &String::from_utf8(output.stderr)?;
    Ok((output.status.code(), text))
}

fn copy_workspace(from: &Path, to: &Path) -> TestResult {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_name() == "target" {
            continue;
        }
        if entry.file_type()?.is_dir() {
            copy_workspace(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[test]
fn a_clean_workspace_exits_with_0() -> TestResult {
    let (code, text) = run_checks(&workspace_root())?;
    assert_eq!(code, Some(0), "{text}");
    Ok(())
}

#[test]
fn a_broken_rule_is_printed_and_exits_with_1() -> TestResult {
    let copy = tempfile::tempdir()?;
    copy_workspace(&workspace_root(), copy.path())?;
    fs::remove_file(copy.path().join("crates/ui/clippy.toml"))?;
    let (code, text) = run_checks(copy.path())?;
    assert_eq!(code, Some(1), "{text}");
    assert!(text.contains("error[clippy-missing]"), "{text}");
    Ok(())
}

#[test]
fn a_check_that_cannot_run_exits_with_2() -> TestResult {
    let empty = tempfile::tempdir()?;
    let (code, text) = run_checks(empty.path())?;
    assert_eq!(code, Some(2), "{text}");
    assert!(text.contains("could not run"), "{text}");
    Ok(())
}
