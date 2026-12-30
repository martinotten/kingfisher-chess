//! Parsing PGN comments into readable text and structured commands.

use std::time::Duration;

use shakmaty::Square;

use super::{Arrow, Centipawns, Circle, CommentParts, Eval, ShapeColor, Slot, UnknownCommand};

struct Span {
    start: usize,
    end: usize,
}

/// Parses a PGN comment into readable text and structured commands.
pub fn read(comment: &str) -> CommentParts {
    let mut parts = CommentParts::default();
    let mut lines = Vec::new();
    for line in comment.split('\n') {
        let spans = find_spans(line);
        lines.push(readable_line(line, &spans));
        for span in spans {
            let inner = line.get(span.start + 2..span.end - 1).unwrap_or("");
            add_command(&mut parts, inner);
        }
    }
    parts.text = lines.join("\n").trim().to_string();
    parts
}

fn find_spans(line: &str) -> Vec<Span> {
    let mut spans = Vec::new();
    let mut offset = 0;
    while let Some(rest) = line.get(offset..) {
        let Some(relative) = rest.find("[%") else {
            break;
        };
        let start = offset.saturating_add(relative);
        let after = line.get(start.saturating_add(2)..).unwrap_or("");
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

fn readable_line(line: &str, spans: &[Span]) -> String {
    if spans.is_empty() {
        return line.to_string();
    }
    let mut segments = Vec::new();
    let mut cursor = 0;
    for span in spans {
        segments.push(line.get(cursor..span.start).unwrap_or(""));
        cursor = span.end;
    }
    segments.push(line.get(cursor..).unwrap_or(""));
    let mut iter = segments.into_iter();
    let mut output = iter.next().unwrap_or("").to_string();
    for part in iter {
        append_segment(&mut output, part);
    }
    output
}

fn append_segment(output: &mut String, part: &str) {
    if output
        .chars()
        .any(|character| !matches!(character, ' ' | '\t' | '\r'))
    {
        while output.ends_with([' ', '\t']) {
            output.pop();
        }
        append_next(output, part.trim_start_matches([' ', '\t']));
    } else {
        output.push_str(part.trim_start_matches([' ', '\t']));
    }
}

fn append_next(output: &mut String, next: &str) {
    if next.is_empty() {
        return;
    }
    output.push(' ');
    output.push_str(next);
}

/// Name part of a command's inner text.
pub(super) fn command_name(inner: &str) -> &str {
    split_name_value(inner).0
}

fn split_name_value(inner: &str) -> (&str, &str) {
    let trimmed = inner.trim();
    match trimmed.find(|character: char| character.is_whitespace()) {
        Some(index) => {
            let (name, rest) = trimmed.split_at(index);
            (name, rest.trim())
        }
        None => (trimmed, ""),
    }
}

fn add_command(parts: &mut CommentParts, inner: &str) {
    let (name, value) = split_name_value(inner);
    match name {
        "eval" => apply_eval(parts, name, value),
        "clk" => apply_clock(parts, name, value),
        "emt" => apply_elapsed(parts, name, value),
        "csl" => apply_circles(parts, name, value),
        "cal" => apply_arrows(parts, name, value),
        _ => push_unknown(parts, name, value),
    }
}

fn apply_eval(parts: &mut CommentParts, name: &str, value: &str) {
    match parse_eval_token(value) {
        Some(eval) => {
            parts.eval = Some(eval);
            ensure_slot(parts, Slot::Eval);
        }
        None => push_unknown(parts, name, value),
    }
}

fn apply_clock(parts: &mut CommentParts, name: &str, value: &str) {
    match parse_duration(value) {
        Some(clock) => {
            parts.clock = Some(clock);
            ensure_slot(parts, Slot::Clock);
        }
        None => push_unknown(parts, name, value),
    }
}

fn apply_elapsed(parts: &mut CommentParts, name: &str, value: &str) {
    match parse_duration(value) {
        Some(elapsed) => {
            parts.elapsed_move_time = Some(elapsed);
            ensure_slot(parts, Slot::Elapsed);
        }
        None => push_unknown(parts, name, value),
    }
}

fn apply_circles(parts: &mut CommentParts, name: &str, value: &str) {
    match parse_circles(value) {
        Some(circles) => {
            parts.circles.extend(circles);
            ensure_slot(parts, Slot::Circles);
        }
        None => push_unknown(parts, name, value),
    }
}

fn apply_arrows(parts: &mut CommentParts, name: &str, value: &str) {
    match parse_arrows(value) {
        Some(arrows) => {
            parts.arrows.extend(arrows);
            ensure_slot(parts, Slot::Arrows);
        }
        None => push_unknown(parts, name, value),
    }
}

fn ensure_slot(parts: &mut CommentParts, slot: Slot) {
    if !parts.layout.contains(&slot) {
        parts.layout.push(slot);
    }
}

fn push_unknown(parts: &mut CommentParts, name: &str, value: &str) {
    let index = parts.unknown.len();
    parts.unknown.push(UnknownCommand {
        name: name.to_string(),
        value: value.to_string(),
    });
    parts.layout.push(Slot::Unknown(index));
}

fn parse_eval_token(value: &str) -> Option<Eval> {
    let head = value.split(',').next()?.trim();
    if let Some(mate) = head.strip_prefix('#') {
        return mate.trim().parse::<i32>().ok().map(Eval::Mate);
    }
    let pawns = head.parse::<f64>().ok()?;
    if !pawns.is_finite() {
        return None;
    }
    let raw = pawns * 100.0;
    let rounded = (raw * 1_000_000.0).round() / 1_000_000.0;
    Some(Eval::Centipawns(Centipawns(rounded)))
}

fn parse_duration(value: &str) -> Option<Duration> {
    let value = value.trim();
    let (clock, fraction) = match value.split_once('.') {
        Some((clock, fraction)) => (clock, Some(fraction)),
        None => (value, None),
    };
    let fields: Vec<&str> = clock.split(':').collect();
    let (hours, minutes, seconds) = match fields.as_slice() {
        [hours, minutes, seconds] => (
            parse_uint(hours)?,
            parse_uint(minutes)?,
            parse_uint(seconds)?,
        ),
        [minutes, seconds] => (0, parse_uint(minutes)?, parse_uint(seconds)?),
        _ => return None,
    };
    if minutes >= 60 || seconds >= 60 {
        return None;
    }
    let millis = match fraction {
        Some(fraction) => parse_fraction(fraction)?,
        None => 0,
    };
    let total = hours
        .checked_mul(3_600)?
        .checked_add(minutes.checked_mul(60)?)?
        .checked_add(seconds)?;
    Duration::from_secs(total).checked_add(Duration::from_millis(millis))
}

fn parse_uint(text: &str) -> Option<u64> {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    text.parse::<u64>().ok()
}

fn parse_fraction(text: &str) -> Option<u64> {
    let scale = match text.len() {
        1 => 100,
        2 => 10,
        3 => 1,
        _ => return None,
    };
    parse_uint(text)?.checked_mul(scale)
}

fn parse_circles(value: &str) -> Option<Vec<Circle>> {
    if value.trim().is_empty() {
        return None;
    }
    let mut circles = Vec::new();
    for token in value.split(',') {
        let token = token.trim();
        let mut characters = token.chars();
        let color = ShapeColor::parse(characters.next()?)?;
        let rest = characters.as_str();
        let square = Square::from_ascii(rest.as_bytes()).ok()?;
        circles.push(Circle { color, square });
    }
    Some(circles)
}

fn parse_arrows(value: &str) -> Option<Vec<Arrow>> {
    if value.trim().is_empty() {
        return None;
    }
    let mut arrows = Vec::new();
    for token in value.split(',') {
        let token = token.trim();
        let mut characters = token.chars();
        let color = ShapeColor::parse(characters.next()?)?;
        let rest = characters.as_str();
        if rest.len() != 4 {
            return None;
        }
        let bytes = rest.as_bytes();
        let from = Square::from_ascii(bytes.get(0..2)?).ok()?;
        let to = Square::from_ascii(bytes.get(2..4)?).ok()?;
        arrows.push(Arrow { color, from, to });
    }
    Some(arrows)
}
