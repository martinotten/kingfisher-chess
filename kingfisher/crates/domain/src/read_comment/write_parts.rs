//! Writing comment parts back to PGN command markup.

use std::time::Duration;

use crate::position_score::Score;

use super::{Arrow, Circle, CommentParts, Slot, UnknownCommand};

#[derive(Default)]
struct Emitted {
    eval: bool,
    clock: bool,
    elapsed: bool,
    circles: bool,
    arrows: bool,
    unknown: Vec<usize>,
}

/// Writes readable text and commands back into one PGN comment body.
///
/// Known commands keep the order they had when read and unknown commands are
/// emitted in their stored order. Newly added commands are placed after the
/// existing ones; the readable text follows the commands.
pub fn write(parts: &CommentParts) -> String {
    let mut tokens = Vec::new();
    let mut emitted = Emitted::default();
    for slot in &parts.layout {
        emit_slot(parts, slot, &mut emitted, &mut tokens);
    }
    emit_missing(parts, &mut emitted, &mut tokens);
    let commands = tokens.join(" ");
    let text = parts.text.trim();
    match (commands.is_empty(), text.is_empty()) {
        (true, true) => String::new(),
        (true, false) => text.to_string(),
        (false, true) => commands,
        (false, false) => format!("{commands} {text}"),
    }
}

fn emit_slot(parts: &CommentParts, slot: &Slot, emitted: &mut Emitted, tokens: &mut Vec<String>) {
    match slot {
        Slot::Eval => push_once(&mut emitted.eval, eval_token(parts.eval), tokens),
        Slot::Clock => push_once(&mut emitted.clock, parts.clock.map(clock_token), tokens),
        Slot::Elapsed => push_once(
            &mut emitted.elapsed,
            parts.elapsed_move_time.map(elapsed_token),
            tokens,
        ),
        Slot::Circles => push_once(&mut emitted.circles, circles_token(&parts.circles), tokens),
        Slot::Arrows => push_once(&mut emitted.arrows, arrows_token(&parts.arrows), tokens),
        Slot::Unknown(index) => emit_unknown(parts, *index, emitted, tokens),
    }
}

fn emit_missing(parts: &CommentParts, emitted: &mut Emitted, tokens: &mut Vec<String>) {
    push_once(&mut emitted.eval, eval_token(parts.eval), tokens);
    push_once(&mut emitted.clock, parts.clock.map(clock_token), tokens);
    push_once(
        &mut emitted.elapsed,
        parts.elapsed_move_time.map(elapsed_token),
        tokens,
    );
    push_once(&mut emitted.circles, circles_token(&parts.circles), tokens);
    push_once(&mut emitted.arrows, arrows_token(&parts.arrows), tokens);
    for (index, command) in parts.unknown.iter().enumerate() {
        if !emitted.unknown.contains(&index) {
            tokens.push(unknown_token(command));
        }
    }
}

fn push_once(done: &mut bool, token: Option<String>, tokens: &mut Vec<String>) {
    if !*done {
        if let Some(token) = token {
            tokens.push(token);
        }
        *done = true;
    }
}

fn emit_unknown(
    parts: &CommentParts,
    index: usize,
    emitted: &mut Emitted,
    tokens: &mut Vec<String>,
) {
    if let Some(command) = parts.unknown.get(index) {
        tokens.push(unknown_token(command));
    }
    emitted.unknown.push(index);
}

pub(super) fn eval_token(eval: Option<Score>) -> Option<String> {
    eval.map(|eval| match eval {
        Score::Centipawns(cp) => format!("[%eval {}]", format_pawns(cp)),
        Score::Mate(mate) => format!("[%eval #{mate}]"),
    })
}

fn format_pawns(centipawns: i32) -> String {
    let sign = if centipawns < 0 { "-" } else { "" };
    let magnitude = centipawns.unsigned_abs();
    let whole = magnitude / 100;
    let fraction = magnitude % 100;
    if fraction == 0 {
        format!("{sign}{whole}")
    } else if fraction.is_multiple_of(10) {
        format!("{sign}{whole}.{}", fraction / 10)
    } else {
        format!("{sign}{whole}.{fraction:02}")
    }
}

/// Formats a clock or elapsed-move-time command token.
pub(super) fn clock_token(duration: Duration) -> String {
    format!("[%clk {}]", format_duration(duration))
}

/// Formats an elapsed-move-time command token.
pub(super) fn elapsed_token(duration: Duration) -> String {
    format!("[%emt {}]", format_duration(duration))
}

fn format_duration(duration: Duration) -> String {
    let total = duration.as_secs();
    let hours = total / 3_600;
    let minutes = (total % 3_600) / 60;
    let seconds = total % 60;
    let millis = duration.subsec_millis();
    if millis == 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{hours}:{minutes:02}:{seconds:02}.{millis:03}")
    }
}

/// Formats a `[%csl ...]` token when shapes are present.
pub(super) fn circles_token(circles: &[Circle]) -> Option<String> {
    if circles.is_empty() {
        return None;
    }
    let codes: Vec<String> = circles
        .iter()
        .map(|circle| format!("{}{}", circle.brush.code(), circle.square))
        .collect();
    Some(format!("[%csl {}]", codes.join(",")))
}

/// Formats a `[%cal ...]` token when arrows are present.
pub(super) fn arrows_token(arrows: &[Arrow]) -> Option<String> {
    if arrows.is_empty() {
        return None;
    }
    let codes: Vec<String> = arrows
        .iter()
        .map(|arrow| format!("{}{}{}", arrow.brush.code(), arrow.from, arrow.to))
        .collect();
    Some(format!("[%cal {}]", codes.join(",")))
}

fn unknown_token(command: &UnknownCommand) -> String {
    if command.name.is_empty() {
        return "[%]".to_string();
    }
    if command.value.is_empty() {
        return format!("[%{}]", command.name);
    }
    format!("[%{} {}]", command.name, command.value)
}
