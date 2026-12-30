//! Shared snapshot helpers for the PGN fixture tests.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::expect_used,
    reason = "test fixtures use fixed indices, assertions and unwrap handwritten PGN data"
)]

use kingfisher_domain::game_tree::{GameTree, Node, NodeId, Outcome, Step};
use kingfisher_domain::write_pgn::comment_text;
use serde_json::{Map, Value, json};
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Color, EnPassantMode, Position};

/// Snapshot of a whole tree in the fixture schema.
pub(crate) fn tree_snapshot(tree: &GameTree, id: NodeId) -> Value {
    let node = tree.node(id).unwrap();
    let (san, uci) = move_fields(tree, id);
    let mut annotations = Vec::new();
    let mut unknown = Vec::new();
    for glyph in node.glyphs() {
        match glyph_symbol(glyph.0) {
            Some(symbol) => annotations.push(symbol.to_string()),
            None => unknown.push(glyph.0),
        }
    }
    let meta = comments_meta(node);
    let children: Vec<Value> = node
        .children()
        .iter()
        .map(|child| tree_snapshot(tree, *child))
        .collect();
    json!({
        "san": san,
        "uci": uci,
        "fen": Fen::from_position(node.position(), EnPassantMode::Legal).to_string(),
        "halfMoves": half_moves(node.position()),
        "annotations": annotations,
        "unknownNags": unknown,
        "comment": readable_comment(node),
        "startingComments": node.starting_comments(),
        "score": meta.score,
        "depth": meta.depth,
        "clock": meta.clock,
        "elapsedTime": meta.elapsed,
        "shapes": meta.shapes,
        "children": children
    })
}

fn move_fields(tree: &GameTree, id: NodeId) -> (Value, Value) {
    let Some(step) = tree.node(id).and_then(Node::step) else {
        return (Value::Null, Value::Null);
    };
    match step {
        Step::Null => (json!("--"), Value::Null),
        Step::Move(mv) => {
            let parent_id = tree.node(id).and_then(Node::parent).unwrap();
            let parent = tree.node(parent_id).unwrap().position().clone();
            let san = shakmaty::san::SanPlus::from_move(parent, mv).to_string();
            let uci = UciMove::from_move(mv, CastlingMode::Chess960).to_string();
            (json!(san), json!(uci))
        }
    }
}

fn half_moves(position: &shakmaty::Chess) -> i64 {
    let full = i64::from(position.fullmoves().get());
    let extra = i64::from(position.turn() == Color::Black);
    (full.saturating_sub(1))
        .saturating_mul(2)
        .saturating_add(extra)
}

fn readable_comment(node: &Node) -> String {
    node.comments()
        .iter()
        .map(|text| comment_text(text))
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

struct Meta {
    score: Option<Value>,
    depth: Option<Value>,
    clock: Option<Value>,
    elapsed: Option<Value>,
    shapes: Vec<Value>,
}

fn empty_meta() -> Meta {
    Meta {
        score: None,
        depth: None,
        clock: None,
        elapsed: None,
        shapes: Vec::new(),
    }
}

fn comments_meta(node: &Node) -> Meta {
    let mut meta = empty_meta();
    for comment in node.comments() {
        apply_comment(&mut meta, comment);
    }
    meta
}

fn apply_comment(meta: &mut Meta, comment: &str) {
    let mut rest = comment;
    while let Some(start) = rest.find("[%") {
        let after = &rest[start + 2..];
        let Some(end) = after.find(']') else {
            break;
        };
        apply_markup(meta, &after[..end]);
        rest = &after[end + 1..];
    }
}

fn apply_markup(meta: &mut Meta, markup: &str) {
    let mut parts = markup.splitn(2, ' ');
    let kind = parts.next().unwrap_or("");
    let body = parts.next().unwrap_or("").trim();
    match kind {
        "eval" => apply_eval(meta, body),
        "clk" => meta.clock = parse_seconds(body).map(|v| json!(v)),
        "emt" => meta.elapsed = parse_seconds(body).map(|v| json!(v)),
        "csl" => apply_circles(meta, body),
        "cal" => apply_arrows(meta, body),
        _ => {}
    }
}

fn apply_eval(meta: &mut Meta, body: &str) {
    let mut parts = body.split(',');
    let value = parts.next().unwrap_or("");
    meta.depth = parts
        .next()
        .and_then(|text| text.parse::<u32>().ok())
        .map(|v| json!(v));
    let score = if let Some(mate) = value.strip_prefix('#') {
        mate.parse::<i32>()
            .ok()
            .map(|v| json!({"type": "mate", "value": v}))
    } else {
        value
            .parse::<f64>()
            .ok()
            .map(|cp| json!({"type": "cp", "value": (cp * 100.0).round() as i64}))
    };
    if let Some(value) = score {
        meta.score = Some(json!({"value": value, "wdl": null}));
    }
}

fn parse_seconds(text: &str) -> Option<u64> {
    let mut total = 0u64;
    for part in text.split(':') {
        total = total
            .checked_mul(60)?
            .checked_add(part.parse::<u64>().ok()?)?;
    }
    Some(total)
}

fn brush(letter: char) -> Option<&'static str> {
    match letter {
        'R' => Some("red"),
        'G' => Some("green"),
        'Y' => Some("yellow"),
        'B' => Some("blue"),
        _ => None,
    }
}

fn apply_circles(meta: &mut Meta, body: &str) {
    for code in body.split(',').filter(|code| !code.is_empty()) {
        let mut chars = code.chars();
        let color = chars.next();
        let square = chars.as_str();
        meta.shapes
            .push(json!({"orig": square, "dest": Value::Null, "brush": color.and_then(brush)}));
    }
}

fn apply_arrows(meta: &mut Meta, body: &str) {
    for code in body.split(',').filter(|code| !code.is_empty()) {
        let mut chars = code.chars();
        let color = chars.next();
        let rest = chars.as_str();
        if rest.len() < 4 {
            continue;
        }
        meta.shapes.push(json!({
            "orig": &rest[..2],
            "dest": &rest[2..4],
            "brush": color.and_then(brush)
        }));
    }
}

/// Snapshot of the fixture header fields from tree tags.
pub(crate) fn header_snapshot(tree: &GameTree) -> Value {
    let find = |name: &str| -> Option<String> {
        tree.tags()
            .iter()
            .find(|tag| tag.name == name)
            .map(|tag| tag.value.clone())
    };
    let initial = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    let orientation = if find("Orientation").as_deref() == Some("black") {
        "black"
    } else {
        "white"
    };
    json!({
        "fen": find("FEN").unwrap_or_else(|| initial.to_string()),
        "result": outcome_text(tree.outcome()),
        "white": find("White").unwrap_or_else(|| "?".into()),
        "black": find("Black").unwrap_or_else(|| "?".into()),
        "round": find("Round").unwrap_or_else(|| "?".into()),
        "date": find("Date").unwrap_or_default(),
        "time": find("Time"),
        "site": find("Site").unwrap_or_default(),
        "event": find("Event").unwrap_or_else(|| "?".into()),
        "white_elo": elo_value(tree, "WhiteElo"),
        "black_elo": elo_value(tree, "BlackElo"),
        "start": [],
        "orientation": orientation,
        "time_control": find("TimeControl"),
        "variant": find("Variant"),
        "other": other_tags(tree)
    })
}

fn outcome_text(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::WhiteWins => "1-0",
        Outcome::BlackWins => "0-1",
        Outcome::Draw => "1/2-1/2",
        Outcome::Unknown => "*",
    }
}

fn elo_value(tree: &GameTree, name: &str) -> Value {
    let Some(tag) = tree.tags().iter().find(|tag| tag.name == name) else {
        return Value::Null;
    };
    match tag.value.trim_start_matches('+').parse::<i32>() {
        Ok(number) if (0..=3000).contains(&number) => json!(number),
        _ => json!(0),
    }
}

fn other_tags(tree: &GameTree) -> Value {
    const KNOWN: [&str; 16] = [
        "Event",
        "Site",
        "Date",
        "Round",
        "White",
        "Black",
        "Result",
        "WhiteElo",
        "BlackElo",
        "TimeControl",
        "Variant",
        "Orientation",
        "Start",
        "Time",
        "FEN",
        "SetUp",
    ];
    let mut map = Map::new();
    for tag in tree.tags() {
        if !KNOWN.contains(&tag.name.as_str()) {
            map.insert(tag.name.clone(), json!(tag.value));
        }
    }
    Value::Object(map)
}

/// Display symbol of a known numeric annotation glyph.
pub(crate) fn glyph_symbol(nag: u8) -> Option<&'static str> {
    Some(match nag {
        1 => "!",
        2 => "?",
        3 => "!!",
        4 => "??",
        5 => "!?",
        6 => "?!",
        7 => "□",
        9 => "⊗",
        10 => "=",
        13 => "∞",
        14 => "⩲",
        15 => "⩱",
        16 => "±",
        17 => "∓",
        18 => "+-",
        19 => "-+",
        22 | 23 => "⨀",
        32 | 33 => "↑↑",
        36 | 37 => "↑",
        40 | 41 => "→",
        44 | 45 => "=∞",
        132 | 133 => "⇆",
        138 | 139 => "⊕",
        140 => "∆",
        146 => "N",
        _ => return None,
    })
}

/// Numeric glyph for a fixture annotation string.
pub(crate) fn glyph_number(annotation: &str) -> Option<u8> {
    (0..=255).find(|number| glyph_symbol(*number) == Some(annotation))
}
