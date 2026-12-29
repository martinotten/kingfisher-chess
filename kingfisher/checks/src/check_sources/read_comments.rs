//! Finds comments that refer to the old application stack.

use std::path::Path;

use super::read_sources::SourceFile;
use crate::report_finding::{Finding, Severity};

const OLD_APP_WORDS: [&str; 2] = [concat!("re", "act"), concat!("ta", "uri")];

/// Returns findings for comments that mention the old application stack.
///
/// A comment marker inside a string literal is treated as a comment; that
/// false positive is acceptable for this simple per-line scan.
pub(super) fn check_old_app(file: &SourceFile) -> Vec<Finding> {
    let mut findings = Vec::new();
    for (index, line) in file.source.lines().enumerate() {
        let text = if line.trim_start().starts_with('*') {
            line
        } else if let Some(text) = comment_text(line) {
            text
        } else {
            continue;
        };
        collect_words(text, index + 1, &file.relative, &mut findings);
    }
    findings
}

fn comment_text(line: &str) -> Option<&str> {
    let line_comment = line.find("//");
    let block_comment = line.find("/*");
    let start = match (line_comment, block_comment) {
        (Some(first), Some(second)) => first.min(second),
        (Some(start), None) | (None, Some(start)) => start,
        (None, None) => return None,
    };
    line.get(start..)
}

fn collect_words(text: &str, line: usize, file: &Path, out: &mut Vec<Finding>) {
    for word in text.split(|ch: char| !(ch.is_alphanumeric() || ch == '_')) {
        let lowered = word.to_lowercase();
        if OLD_APP_WORDS.contains(&lowered.as_str()) {
            out.push(Finding {
                severity: Severity::Error,
                rule: "old-app",
                file: file.to_path_buf(),
                line: Some(line),
                message: format!(
                    "comment refers to the old stack as `{lowered}`; describe the current behaviour instead"
                ),
            });
        }
    }
}
