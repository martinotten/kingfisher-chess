//! Runs every architecture check: `cargo run -p kingfisher-checks [<workspace root>]`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use kingfisher_checks::check_clippy_files::check_clippy_files;
use kingfisher_checks::check_layers::check_layers;
use kingfisher_checks::check_modules::check_modules;
use kingfisher_checks::check_sources::check_sources;
use kingfisher_checks::report_finding::{CheckError, Finding, Severity};

fn run_checks(root: &Path) -> Result<Vec<Finding>, CheckError> {
    let mut findings = check_layers(root)?;
    findings.extend(check_modules(root)?);
    findings.extend(check_sources(root)?);
    findings.extend(check_clippy_files(root)?);
    Ok(findings)
}

fn main() -> ExitCode {
    let root = std::env::args_os()
        .nth(1)
        .map_or_else(|| PathBuf::from("."), PathBuf::from);
    match run_checks(&root) {
        Ok(findings) => {
            for finding in &findings {
                println!("{finding}");
            }
            let failed = findings.iter().any(|f| f.severity == Severity::Error);
            ExitCode::from(u8::from(failed))
        }
        Err(error) => {
            eprintln!("the checks could not run: {error}");
            ExitCode::from(2)
        }
    }
}
