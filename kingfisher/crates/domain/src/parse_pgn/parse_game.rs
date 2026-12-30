use crate::game_tree::GameTree;

use super::parse_movetext::{MovetextParser, append_unread};
use super::read_movetext::tokenize;
use super::read_tags::{HeaderFailure, read_header};
use super::{ParseNote, ParseNoteKind, ParsedGame};

/// Parses one game of PGN text. Never fails: unread content becomes notes.
pub fn parse_game(text: &str) -> ParsedGame {
    let (base, body) = strip_bom(text);
    parse_game_inner(body, base)
}

/// Splits `text` into games and parses every one.
pub fn parse_pgn(text: &str) -> Vec<ParsedGame> {
    super::split_games(text)
        .into_iter()
        .map(|range| {
            let slice = text.get(range.clone()).unwrap_or("");
            parse_game_inner(slice, range.start)
        })
        .collect()
}

fn strip_bom(text: &str) -> (usize, &str) {
    if let Some(rest) = text.strip_prefix('\u{feff}') {
        (text.len() - rest.len(), rest)
    } else {
        (0, text)
    }
}

fn parse_game_inner(text: &str, base_offset: usize) -> ParsedGame {
    let mut header = read_header(text);
    if let Some(failure) = header.failure.take() {
        return finish_start_failure(text, base_offset, header, failure);
    }
    let mut tree = GameTree::from_parts(header.start, header.tags, header.outcome);
    if !header.leading_escapes.is_empty() {
        let root = tree.root();
        append_unread(&mut tree, root, &header.leading_escapes);
    }
    let tokens = tokenize(text, header.movetext_start, header.line_start);
    let parser = MovetextParser::new(text, base_offset, tokens, tree);
    parser.run()
}

fn finish_start_failure(
    text: &str,
    base_offset: usize,
    header: super::read_tags::Header,
    failure: HeaderFailure,
) -> ParsedGame {
    let mut tree = GameTree::from_parts(header.start, header.tags, header.outcome);
    let mut unread = header.leading_escapes;
    unread.push_str(text.get(header.movetext_start..).unwrap_or("").trim());
    let root = tree.root();
    if let Some(node) = tree.node_mut(root) {
        node.unread = unread;
    }
    tree.set_movetext_unread(true);
    let (offset, kind) = match failure {
        HeaderFailure::InvalidFen { offset } => (offset, ParseNoteKind::InvalidFen),
        HeaderFailure::UnsupportedVariant { offset } => (offset, ParseNoteKind::UnsupportedVariant),
    };
    ParsedGame {
        tree,
        notes: vec![ParseNote {
            offset: base_offset + offset,
            kind,
        }],
    }
}
