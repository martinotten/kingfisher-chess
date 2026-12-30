use crate::game_tree::{GameTree, NodeId, Outcome, Step};

use super::parse_move_token::{
    is_ep_marker, looks_like_move, parse_dollar_glyph, parse_glyph, parse_step, strip_glyphs,
    strip_move_number,
};
use super::read_movetext::{Token, TokenKind, continues_comment_block, decode_line_comment};
use super::{ParseNote, ParseNoteKind, ParsedGame};

struct LineContext {
    current: NodeId,
    has_move: bool,
    is_main: bool,
    preceding: NodeId,
    pending: Vec<String>,
}

impl LineContext {
    fn main() -> Self {
        Self {
            current: NodeId::root(),
            has_move: false,
            is_main: true,
            preceding: NodeId::root(),
            pending: Vec::new(),
        }
    }
}

pub(super) struct MovetextParser<'a> {
    text: &'a str,
    base_offset: usize,
    tokens: Vec<Token<'a>>,
    index: usize,
    tree: GameTree,
    stack: Vec<LineContext>,
    notes: Vec<ParseNote>,
}

impl<'a> MovetextParser<'a> {
    pub(super) fn new(
        text: &'a str,
        base_offset: usize,
        tokens: Vec<Token<'a>>,
        tree: GameTree,
    ) -> Self {
        Self {
            text,
            base_offset,
            tokens,
            index: 0,
            tree,
            stack: vec![LineContext::main()],
            notes: Vec::new(),
        }
    }

    pub(super) fn run(mut self) -> ParsedGame {
        while self.index < self.tokens.len() {
            let Some(token) = self.tokens.get(self.index).copied() else {
                break;
            };
            self.index += 1;
            self.visit(token);
        }
        self.finish_empty_variations();
        ParsedGame {
            tree: self.tree,
            notes: self.notes,
        }
    }

    fn visit(&mut self, token: Token<'a>) {
        match token.kind {
            TokenKind::Brace(content) => self.visit_brace(token, content),
            TokenKind::Line(raw) => self.visit_line_comments(token, raw),
            TokenKind::Escape(raw) => self.add_unread(raw),
            TokenKind::Open => self.open_variation(),
            TokenKind::Close => self.close_variation(),
            TokenKind::Word(word) => self.visit_word(token, word),
        }
    }

    fn visit_brace(&mut self, token: Token<'a>, content: &str) {
        self.add_comment(content.to_string());
        if token.unterminated {
            self.notes.push(ParseNote {
                offset: self.base_offset + token.start,
                kind: ParseNoteKind::UnterminatedComment,
            });
        }
    }

    fn visit_line_comments(&mut self, token: Token<'a>, raw: &str) {
        let mut lines = vec![decode_line_comment(raw)];
        let mut last_end = token.end;
        while let Some(next) = self.tokens.get(self.index).copied() {
            let TokenKind::Line(next_raw) = next.kind else {
                break;
            };
            let gap = self.text.get(last_end..next.start).unwrap_or("");
            if !continues_comment_block(gap) {
                break;
            }
            lines.push(decode_line_comment(next_raw));
            last_end = next.end;
            self.index += 1;
        }
        self.add_comment(lines.join("\n"));
    }

    fn visit_word(&mut self, token: Token<'a>, word: &str) {
        let word = word.trim();
        if let Some(outcome) = Outcome::from_token(word) {
            self.tree.set_outcome(outcome);
            return;
        }
        if is_ep_marker(word) {
            return;
        }
        if let Some(glyph) = parse_dollar_glyph(word) {
            self.add_glyph(glyph);
            return;
        }
        if word.starts_with('$') {
            self.add_annotation_word(token, word);
            return;
        }
        if let Some(glyph) = parse_glyph(word) {
            self.add_glyph(glyph);
            return;
        }
        self.visit_move_word(token, word);
    }

    fn visit_move_word(&mut self, token: Token<'a>, word: &str) {
        let without_number = strip_move_number(word);
        if without_number.is_empty() {
            return;
        }
        let (move_text, glyphs) = strip_glyphs(without_number);
        if move_text.is_empty() {
            return;
        }
        let Some(parent) = self.stack.last().map(|ctx| ctx.current) else {
            return;
        };
        let Some(position) = self.tree.node(parent).map(|node| node.position().clone()) else {
            return;
        };
        let Some(step) = parse_step(&position, move_text) else {
            if looks_like_move(move_text) {
                self.fail_line(token, ParseNoteKind::IllegalMove);
            } else {
                self.add_annotation_word(token, word);
            }
            return;
        };
        if !self.play_step(step) {
            self.fail_line(token, ParseNoteKind::IllegalMove);
            return;
        }
        if !glyphs.is_empty() {
            self.add_glyphs(glyphs);
        }
    }

    fn play_step(&mut self, step: Step) -> bool {
        let Some(ctx) = self.stack.last() else {
            return false;
        };
        let parent = ctx.current;
        let Ok(child) = self.tree.add_step_distinct(parent, step) else {
            return false;
        };
        if let Some(node) = self.tree.node_mut(child)
            && let Some(ctx) = self.stack.last_mut()
        {
            node.starting_comments.append(&mut ctx.pending);
            ctx.current = child;
            ctx.has_move = true;
        }
        true
    }

    fn add_comment(&mut self, text: String) {
        let Some(ctx) = self.stack.last_mut() else {
            return;
        };
        if ctx.is_main || ctx.has_move {
            let target = ctx.current;
            if let Some(node) = self.tree.node_mut(target) {
                node.comments.push(text);
            }
        } else {
            ctx.pending.push(text);
        }
    }

    fn add_annotation_word(&mut self, token: Token<'a>, word: &str) {
        self.add_comment(word.to_string());
        self.notes.push(ParseNote {
            offset: self.base_offset + token.start,
            kind: ParseNoteKind::IllegalMove,
        });
    }

    fn add_glyph(&mut self, glyph: crate::game_tree::Glyph) {
        self.add_glyphs(vec![glyph]);
    }

    fn add_glyphs(&mut self, glyphs: Vec<crate::game_tree::Glyph>) {
        let Some(ctx) = self.stack.last() else {
            return;
        };
        let target = ctx.current;
        if let Some(node) = self.tree.node_mut(target) {
            node.glyphs.extend(glyphs);
        }
    }

    fn add_unread(&mut self, raw: &str) {
        let Some(ctx) = self.stack.last() else {
            return;
        };
        let target = ctx.current;
        append_unread(&mut self.tree, target, raw);
    }

    fn open_variation(&mut self) {
        let Some(ctx) = self.stack.last() else {
            return;
        };
        let current = ctx.current;
        let base = self
            .tree
            .node(current)
            .and_then(|node| node.parent())
            .unwrap_or_else(NodeId::root);
        self.stack.push(LineContext {
            current: base,
            has_move: false,
            is_main: false,
            preceding: current,
            pending: Vec::new(),
        });
    }

    fn close_variation(&mut self) {
        if self.stack.len() == 1 {
            return;
        }
        if let Some(closed) = self.stack.pop() {
            self.attach_pending(&closed);
        }
    }

    fn finish_empty_variations(&mut self) {
        while self.stack.len() != 1 {
            if let Some(closed) = self.stack.pop() {
                self.attach_pending(&closed);
            }
        }
    }

    fn attach_pending(&mut self, closed: &LineContext) {
        if let Some(node) = self.tree.node_mut(closed.preceding) {
            node.comments.extend(closed.pending.iter().cloned());
        }
    }

    fn fail_line(&mut self, token: Token<'a>, kind: ParseNoteKind) {
        let variation = self.stack.len() > 1;
        let close_index = if variation {
            self.find_variation_close(self.index - 1)
        } else {
            None
        };
        let raw_end = close_index
            .and_then(|index| self.tokens.get(index))
            .map_or(self.text.len(), |close| close.start);
        let (unread_end, result) = self.find_result_before(raw_end);
        let raw = self
            .text
            .get(token.start..unread_end)
            .unwrap_or("")
            .trim_end();
        self.add_unread(raw);
        if let Some((outcome, _)) = result {
            self.tree.set_outcome(outcome);
        }
        self.notes.push(ParseNote {
            offset: self.base_offset + token.start,
            kind,
        });
        if variation && close_index.is_some() {
            self.stack.pop();
            self.index = close_index.unwrap_or(self.tokens.len()).saturating_add(1);
        } else if let Some((_, result_index)) = result {
            self.index = result_index + 1;
        } else {
            self.index = self.tokens.len();
        }
    }

    fn find_variation_close(&self, start: usize) -> Option<usize> {
        let mut depth = 0usize;
        for index in start..self.tokens.len() {
            match self.tokens.get(index).map(|token| token.kind) {
                Some(TokenKind::Open) => depth += 1,
                Some(TokenKind::Close) if depth == 0 => return Some(index),
                Some(TokenKind::Close) => depth -= 1,
                _ => {}
            }
        }
        None
    }

    fn find_result_before(&self, raw_end: usize) -> (usize, Option<(Outcome, usize)>) {
        let mut depth = 0usize;
        let mut found: Option<(usize, Outcome, usize)> = None;
        for (index, token) in self.tokens.iter().enumerate().skip(self.index - 1) {
            if token.start >= raw_end {
                break;
            }
            match token.kind {
                TokenKind::Open => depth += 1,
                TokenKind::Close => depth = depth.saturating_sub(1),
                TokenKind::Word(word) if depth == 0 => {
                    update_result(&mut found, word, token.start, index);
                }
                _ => {}
            }
        }
        match found {
            Some((start, outcome, index)) => (start, Some((outcome, index))),
            None => (raw_end, None),
        }
    }
}

fn update_result(
    found: &mut Option<(usize, Outcome, usize)>,
    word: &str,
    start: usize,
    index: usize,
) {
    if let Some(outcome) = Outcome::from_token(word.trim()) {
        *found = Some((start, outcome, index));
    }
}

pub(super) fn append_unread(tree: &mut GameTree, id: NodeId, raw: &str) {
    tree.append_unread(id, raw);
}

#[cfg(test)]
mod tests;
