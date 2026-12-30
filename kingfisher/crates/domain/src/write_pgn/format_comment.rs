use super::PgnOptions;

/// The readable part of a comment, with `[%...]` command markup removed.
///
/// Line layout and indentation are preserved; spaces adjacent to removed
/// markup collapse to one separator.
pub fn comment_text(comment: &str) -> String {
    comment
        .split('\n')
        .map(clean_line)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn clean_line(line: &str) -> String {
    let mut parts = Vec::new();
    let mut rest = line;
    let mut had_markup = false;
    while let Some(start) = rest.find("[%") {
        let Some(end) = rest.get(start + 2..).and_then(|tail| tail.find(']')) else {
            break;
        };
        parts.push(rest.get(..start).unwrap_or("").to_string());
        rest = rest.get(start + 2 + end + 1..).unwrap_or("");
        had_markup = true;
    }
    if !had_markup {
        return line.to_string();
    }
    parts.push(rest.to_string());
    join_parts(&parts)
}

fn join_parts(parts: &[String]) -> String {
    let mut output = parts.first().cloned().unwrap_or_default();
    for part in parts.iter().skip(1) {
        let trimmed = part.trim_start_matches([' ', '\t']);
        if trimmed.is_empty() {
            continue;
        }
        if output.chars().any(|ch| !matches!(ch, ' ' | '\t' | '\r')) {
            while output.ends_with([' ', '\t']) {
                output.pop();
            }
            if !output.is_empty() {
                output.push(' ');
            }
        }
        output.push_str(trimmed);
    }
    output
}

pub(super) fn extract_markups(comment: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = comment;
    while let Some(start) = rest.find("[%") {
        let tail = rest.get(start + 2..).unwrap_or("");
        let Some(end) = tail.find(']') else {
            break;
        };
        let token_end = start + 2 + end + 1;
        found.extend(rest.get(start..token_end).map(str::to_string));
        rest = rest.get(token_end..).unwrap_or("");
    }
    found
}

/// Formats one comment according to the export options.
pub(super) fn format_comment(comment: &str, options: PgnOptions) -> Option<String> {
    if options.comments && options.extra_markups {
        return Some(comment.to_string());
    }
    if !options.comments && !options.extra_markups {
        return None;
    }
    if options.extra_markups {
        let markups = extract_markups(comment).join(" ");
        (!markups.is_empty()).then_some(markups)
    } else {
        let text = comment_text(comment);
        (!text.is_empty()).then_some(text)
    }
}

#[cfg(test)]
mod tests;
