//! Finds the line of a dependency in a manifest.

/// Returns the 1-based line of `key` inside a dependency table, if found.
pub(super) fn find_line(manifest: &str, key: &str) -> Option<usize> {
    let mut in_dependencies = false;
    for (index, line) in manifest.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_dependencies = is_dependency_header(trimmed);
            continue;
        }
        if in_dependencies && matches_key(trimmed, key) {
            return Some(index + 1);
        }
    }
    None
}

fn is_dependency_header(line: &str) -> bool {
    let header = line.trim_matches(['[', ']']);
    if is_dependency_table(header) {
        return true;
    }
    header
        .strip_prefix("target.")
        .and_then(|rest| rest.rsplit_once('.'))
        .is_some_and(|(_, table)| is_dependency_table(table))
}

fn is_dependency_table(name: &str) -> bool {
    matches!(
        name,
        "dependencies" | "dev-dependencies" | "build-dependencies"
    )
}

fn matches_key(line: &str, key: &str) -> bool {
    let Some((left, _)) = line.split_once('=') else {
        return false;
    };
    let left = left.trim().trim_matches('"');
    left == key
        || left
            .strip_prefix(key)
            .is_some_and(|rest| rest.starts_with('.'))
}
