//! What a check reports, and how a check itself can fail.

use std::fmt;
use std::path::PathBuf;

/// Whether a finding fails the build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    /// Breaks a rule of ARCHITECTURE.md.
    Error,
    /// A heuristic hit that a reviewer has to judge.
    Warning,
}

/// One broken rule at one place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// Whether it fails the build.
    pub severity: Severity,
    /// Short stable name of the rule, such as `layer-dependency`.
    pub rule: &'static str,
    /// File relative to the workspace root.
    pub file: PathBuf,
    /// Line in the file, counted from 1, where one can be named.
    pub line: Option<usize>,
    /// What is wrong and what to do instead.
    pub message: String,
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let severity = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(f, "{severity}[{}] {}", self.rule, self.file.display())?;
        if let Some(line) = self.line {
            write!(f, ":{line}")?;
        }
        write!(f, ": {}", self.message)
    }
}

/// The check could not run. This is never treated as a pass.
#[derive(Debug, thiserror::Error)]
pub enum CheckError {
    /// A file or folder could not be read.
    #[error("cannot read {path}: {source}")]
    Read {
        /// The file or folder.
        path: PathBuf,
        /// The cause.
        source: std::io::Error,
    },
    /// A Rust or TOML file could not be parsed.
    #[error("cannot parse {path}: {message}")]
    Parse {
        /// The file.
        path: PathBuf,
        /// The parser's message.
        message: String,
    },
    /// `cargo metadata` failed.
    #[error("cargo metadata failed: {0}")]
    Metadata(#[from] cargo_metadata::Error),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(severity: Severity, line: Option<usize>) -> Finding {
        Finding {
            severity,
            rule: "some-rule",
            file: PathBuf::from("crates/app/src/lib.rs"),
            line,
            message: "do this instead".to_owned(),
        }
    }

    #[test]
    fn an_error_names_rule_place_and_remedy() {
        assert_eq!(
            finding(Severity::Error, Some(7)).to_string(),
            "error[some-rule] crates/app/src/lib.rs:7: do this instead"
        );
    }

    #[test]
    fn a_warning_without_a_line_names_only_the_file() {
        assert_eq!(
            finding(Severity::Warning, None).to_string(),
            "warning[some-rule] crates/app/src/lib.rs: do this instead"
        );
    }
}
