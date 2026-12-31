//! Compares the parser with the 250 games of the committed PGN corpus.
//!
//! Every game in `fixtures/corpus.jsonl` is compared move by move. There is
//! no deliberate difference left on this corpus; games with illegal or null
//! moves would now be kept as unread text, but none of the committed games
//! contains them.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::expect_used,
    reason = "test fixtures use fixed indices, assertions and unwrap handwritten PGN data"
)]

use kingfisher_domain::edit_tree::{Edit, Editor};
use kingfisher_domain::game_tree::{GameTree, NodeId, Step};
use kingfisher_domain::parse_pgn::parse_game;
use kingfisher_domain::write_pgn::{PgnOptions, comment_text, write_pgn};
use serde_json::Value;

const CORPUS: &str = include_str!("fixtures/corpus.jsonl");

fn hash(text: &str) -> String {
    let value = text.bytes().fold(0x811c_9dc5_u32, |value, byte| {
        (value ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    format!("{value:x}")
}

fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn san_of(tree: &GameTree, id: NodeId) -> Option<String> {
    let node = tree.node(id)?;
    let step = node.step()?;
    let parent = tree.node(node.parent()?)?;
    match step {
        Step::Move(mv) => {
            Some(shakmaty::san::SanPlus::from_move(parent.position().clone(), mv).to_string())
        }
        Step::Null => Some("--".to_string()),
    }
}

fn actual_node(tree: &GameTree, id: NodeId) -> Value {
    let node = tree.node(id).unwrap();
    let mut nags: Vec<u8> = node.glyphs().iter().map(|glyph| glyph.0).collect();
    nags.sort_unstable();
    let comments: Vec<_> = node
        .comments()
        .iter()
        .map(|comment| comment_text(comment))
        .collect();
    serde_json::json!([
        san_of(tree, id).unwrap_or_default(),
        hash(
            &shakmaty::fen::Fen::from_position(node.position(), shakmaty::EnPassantMode::Legal)
                .to_string()
        ),
        nags,
        words(&comments.join(" ")),
        node.starting_comments(),
        node.children().len()
    ])
}

fn reading_order(tree: &GameTree) -> Vec<NodeId> {
    let mut order = vec![tree.root()];
    order.extend(tree.descendants(tree.root()).unwrap());
    order
}

fn compare(tree: &GameTree, expected: &Value) -> Result<(), String> {
    let expected = expected.as_array().ok_or("malformed corpus entry")?;
    let order = reading_order(tree);
    for (index, (&id, react)) in order.iter().zip(expected).enumerate() {
        let native = actual_node(tree, id);
        if native != *react {
            return Err(format!("move {index}: corpus {react}, native {native}"));
        }
    }
    if order.len() != expected.len() {
        return Err(format!(
            "corpus has {} nodes, native has {}",
            expected.len(),
            order.len()
        ));
    }
    Ok(())
}

fn decode_tag_value(raw: &str) -> String {
    let mut out = String::new();
    let mut chars = raw.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(next) = chars.next() {
                out.push(next);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn input_tags(pgn: &str) -> Vec<(String, String)> {
    let mut tags = Vec::new();
    for line in pgn.lines() {
        let Some(inner) = line.strip_prefix('[').and_then(|s| s.strip_suffix(']')) else {
            if line.trim().is_empty() && !tags.is_empty() {
                continue;
            }
            if !line.starts_with('[') {
                break;
            }
            continue;
        };
        if let Some((name, rest)) = inner.split_once(" \"") {
            let value = rest.trim_end_matches('"');
            tags.push((name.to_string(), decode_tag_value(value)));
        }
    }
    tags
}

fn outline(tree: &GameTree) -> Vec<(String, usize)> {
    reading_order(tree)
        .into_iter()
        .map(|id| {
            let node = tree.node(id).unwrap();
            (san_of(tree, id).unwrap_or_default(), node.children().len())
        })
        .collect()
}

fn check_saving(pgn: &str, tree: &GameTree, expected: &Value) -> Result<(), String> {
    let written = write_pgn(tree, PgnOptions::default());
    let reopened = parse_game(&written);
    if !reopened.notes.is_empty() {
        return Err(format!("saved tree has notes {:?}", reopened.notes));
    }
    compare(&reopened.tree, expected).map_err(|error| format!("saved and reopened: {error}"))?;
    if reopened.tree != *tree {
        return Err("save and reopen changed the tree".to_string());
    }
    let last = tree.main_line().last().unwrap_or(tree.root());
    let mut editor = Editor::new(tree.clone());
    editor
        .apply(Edit::SetComment {
            node: last,
            text: "edited".to_string(),
        })
        .map_err(|error| error.to_string())?;
    let edited_pgn = write_pgn(editor.tree(), PgnOptions::default());
    let edited = parse_game(&edited_pgn);
    if outline(&edited.tree) != outline(tree) {
        return Err("editing a comment changed the moves".to_string());
    }
    let _ = pgn;
    Ok(())
}

fn check_game(line: &str) -> Result<(), String> {
    let entry: Value = serde_json::from_str(line).map_err(|error| error.to_string())?;
    let pgn = entry[0].as_str().ok_or("missing PGN")?;
    let parsed = parse_game(pgn);
    if !parsed.notes.is_empty() {
        return Err(format!("unexpected notes {:?}", parsed.notes));
    }
    let expected_tags = input_tags(pgn);
    let actual_tags: Vec<(String, String)> = parsed
        .tree
        .tags()
        .iter()
        .map(|tag| (tag.name.clone(), tag.value.clone()))
        .collect();
    if actual_tags != expected_tags {
        return Err(format!("tags differ: {actual_tags:?} vs {expected_tags:?}"));
    }
    compare(&parsed.tree, &entry[1])?;
    check_saving(pgn, &parsed.tree, &entry[1])
}

#[test]
fn native_parser_matches_the_committed_corpus() {
    let lines: Vec<&str> = CORPUS.lines().collect();
    assert_eq!(lines.len(), 250);
    let failures: Vec<String> = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| {
            check_game(line)
                .err()
                .map(|error| format!("game {}: {error}", index + 1))
        })
        .collect();
    assert!(
        failures.is_empty(),
        "{} of 250 games differ:\n{}",
        failures.len(),
        failures[..failures.len().min(10)].join("\n")
    );
}
