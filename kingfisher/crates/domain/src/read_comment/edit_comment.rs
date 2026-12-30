//! Changing one command in an existing comment without touching the rest.

use std::time::Duration;

use super::read_parts::command_name;
use super::write_parts::{arrows_token, circles_token, clock_token, elapsed_token, eval_token};
use crate::position_score::Score;

use super::{Arrow, Circle};

struct Span {
    start: usize,
    end: usize,
}

/// Replaces the evaluation command in `comment`, or inserts one when absent.
///
/// `None` removes the command. Text and all other commands stay untouched.
pub fn set_eval(comment: &str, eval: Option<Score>) -> String {
    let replacement = eval_token(eval);
    replace_by_name(comment, "eval", replacement.as_deref())
}

/// Replaces the clock command in `comment`, or inserts one when absent.
///
/// `None` removes the command. Text and all other commands stay untouched.
pub fn set_clock(comment: &str, clock: Option<Duration>) -> String {
    let replacement = clock.map(clock_token);
    replace_by_name(comment, "clk", replacement.as_deref())
}

/// Replaces the elapsed-move-time command in `comment`, or inserts one when
/// absent. `None` removes the command.
pub fn set_elapsed_move_time(comment: &str, elapsed: Option<Duration>) -> String {
    let replacement = elapsed.map(elapsed_token);
    replace_by_name(comment, "emt", replacement.as_deref())
}

/// Replaces all circle and arrow commands in `comment`, leaving text and other
/// commands untouched. Empty lists remove the corresponding command.
pub fn set_shapes(comment: &str, circles: &[Circle], arrows: &[Arrow]) -> String {
    let arrow_replacement = arrows_token(arrows);
    let with_arrows = replace_by_name(comment, "cal", arrow_replacement.as_deref());
    let circle_replacement = circles_token(circles);
    replace_by_name(&with_arrows, "csl", circle_replacement.as_deref())
}

fn replace_by_name(comment: &str, name: &str, replacement: Option<&str>) -> String {
    let matching: Vec<Span> = find_tokens(comment)
        .into_iter()
        .filter(|span| token_name(comment, span) == name)
        .collect();
    let Some((first, rest)) = matching.split_first() else {
        return match replacement {
            Some(token) => insert_at_start(comment, token),
            None => comment.to_string(),
        };
    };
    let mut text = comment.to_string();
    for span in rest.iter().rev() {
        remove_span(&mut text, span.start, span.end);
    }
    if let Some(token) = replacement {
        text.replace_range(first.start..first.end, token);
    } else {
        remove_span(&mut text, first.start, first.end);
    }
    text
}

fn insert_at_start(comment: &str, token: &str) -> String {
    if comment.is_empty() {
        token.to_string()
    } else {
        format!("{token} {comment}")
    }
}

fn remove_span(text: &mut String, start: usize, end: usize) {
    let after_space = text.get(end..).is_some_and(|rest| rest.starts_with(' '));
    if after_space {
        text.replace_range(start..end + 1, "");
    } else if start > 0 && text.as_bytes().get(start - 1) == Some(&b' ') {
        text.replace_range(start - 1..end, "");
    } else {
        text.replace_range(start..end, "");
    }
}

fn find_tokens(comment: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut offset = 0;
    while let Some(rest) = comment.get(offset..) {
        let Some(relative) = rest.find("[%") else {
            break;
        };
        let start = offset.saturating_add(relative);
        let after = comment.get(start.saturating_add(2)..).unwrap_or("");
        let Some(relative_end) = after.find(']') else {
            break;
        };
        let end = start
            .saturating_add(2)
            .saturating_add(relative_end)
            .saturating_add(1);
        spans.push(Span { start, end });
        offset = end.max(offset.saturating_add(1));
    }
    spans
}

fn token_name<'a>(comment: &'a str, span: &Span) -> &'a str {
    let inner = comment
        .get(span.start + 2..span.end.saturating_sub(1))
        .unwrap_or("");
    command_name(inner)
}
