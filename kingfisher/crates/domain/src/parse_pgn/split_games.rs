use std::ops::Range;

use super::read_movetext::find_brace_end;

/// Finds the byte range of every game in `text`.
///
/// The ranges cover only game content; the gaps between them are whitespace,
/// a byte-order mark or other text outside games. Concatenating ranges and
/// gaps restores the original string.
pub fn split_games(text: &str) -> Vec<Range<usize>> {
    let mut scanner = GameScanner::new(text);
    scanner.run();
    scanner.ranges
}

struct GameScanner<'a> {
    text: &'a str,
    pos: usize,
    ranges: Vec<Range<usize>>,
    start: Option<usize>,
    end: usize,
    has_movetext: bool,
    has_tags: bool,
    gap_blank: bool,
    paren_depth: usize,
    line_start: bool,
    after_result: bool,
}

impl<'a> GameScanner<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            pos: 0,
            ranges: Vec::new(),
            start: None,
            end: 0,
            has_movetext: false,
            has_tags: false,
            gap_blank: false,
            paren_depth: 0,
            line_start: true,
            after_result: false,
        }
    }

    fn run(&mut self) {
        if self.peek() == Some('\u{feff}') {
            self.bump();
        }
        while let Some(ch) = self.peek() {
            self.visit_char(ch);
        }
        self.finish_game();
    }

    fn visit_char(&mut self, ch: char) {
        match ch {
            '%' if self.line_start => self.visit_escape(),
            '[' if self.line_start => self.visit_tag_or_text(),
            '{' => self.visit_brace(),
            ';' => self.visit_line_comment(),
            '(' | ')' => self.visit_paren(ch),
            ch if ch.is_whitespace() => self.visit_space(ch),
            _ => self.visit_word(),
        }
    }

    fn visit_escape(&mut self) {
        let start = self.pos;
        self.ensure_start(start);
        self.skip_line();
        self.mark_content(self.pos, false);
    }

    fn visit_tag_or_text(&mut self) {
        if let Some(end) = scan_tag(self.text, self.pos) {
            if self.start.is_some() && (self.has_movetext || self.gap_blank || self.after_result) {
                self.finish_game();
            }
            self.ensure_start(self.pos);
            self.pos = end;
            self.has_tags = true;
            self.mark_content(end, false);
            self.line_start = false;
            self.gap_blank = false;
        } else {
            self.visit_word();
        }
    }

    fn visit_brace(&mut self) {
        self.ensure_start(self.pos);
        self.bump();
        let (content_end, closed) = find_brace_end(self.text, self.pos);
        self.pos = if closed { content_end + 1 } else { content_end };
        self.mark_content(self.pos, false);
        self.line_start = false;
        self.gap_blank = false;
    }

    fn visit_line_comment(&mut self) {
        self.ensure_start(self.pos);
        self.skip_line();
        self.mark_content(self.pos, false);
    }

    fn visit_paren(&mut self, ch: char) {
        if self.after_result {
            self.finish_game();
        }
        self.ensure_start(self.pos);
        self.bump();
        if ch == '(' {
            self.paren_depth += 1;
        } else {
            self.paren_depth = self.paren_depth.saturating_sub(1);
        }
        self.mark_content(self.pos, true);
        self.line_start = false;
    }

    fn visit_space(&mut self, ch: char) {
        self.bump();
        if ch == '\n' {
            if self.line_start && self.start.is_some() && self.has_tags {
                self.gap_blank = true;
            }
            self.line_start = true;
        }
    }

    fn visit_word(&mut self) {
        if self.after_result {
            self.finish_game();
        }
        let start = self.pos;
        let mut end = scan_word_end(self.text, start);
        if end == start {
            self.bump();
            end = self.pos;
        }
        let word = self.text.get(start..end).unwrap_or("");
        let is_result = self.paren_depth == 0 && is_result_token(word);
        self.ensure_start(start);
        self.pos = end;
        self.gap_blank = false;
        self.mark_content(end, true);
        if is_result {
            self.after_result = true;
        }
        self.line_start = false;
    }

    fn ensure_start(&mut self, offset: usize) {
        if self.start.is_none() {
            self.start = Some(offset);
        }
    }

    fn mark_content(&mut self, end: usize, movetext: bool) {
        self.end = end;
        if movetext {
            self.has_movetext = true;
        }
    }

    fn finish_game(&mut self) {
        if let Some(start) = self.start.take() {
            self.ranges.push(start..self.end);
        }
        self.has_movetext = false;
        self.has_tags = false;
        self.gap_blank = false;
        self.end = 0;
        self.paren_depth = 0;
        self.after_result = false;
    }

    fn skip_line(&mut self) {
        while let Some(ch) = self.peek() {
            self.bump();
            if ch == '\n' {
                self.line_start = true;
                break;
            }
        }
    }

    fn peek(&self) -> Option<char> {
        self.text.get(self.pos..)?.chars().next()
    }

    fn bump(&mut self) {
        if let Some(ch) = self.peek() {
            self.pos += ch.len_utf8();
        }
    }
}

fn is_result_token(word: &str) -> bool {
    crate::game_tree::Outcome::from_token(word).is_some()
}

fn scan_word_end(text: &str, start: usize) -> usize {
    let mut pos = start;
    while let Some(ch) = text.get(pos..).and_then(|rest| rest.chars().next()) {
        if ch.is_whitespace() || matches!(ch, '{' | '}' | ';' | '(' | ')') {
            break;
        }
        pos += ch.len_utf8();
    }
    pos
}

fn scan_tag(text: &str, start: usize) -> Option<usize> {
    let rest = text.get(start..)?;
    if !rest.starts_with('[') {
        return None;
    }
    let after = rest.get(1..)?.trim_start_matches([' ', '\t']);
    let first = after.chars().next()?;
    if matches!(first, '"' | ']' | '\n' | '\r') {
        return None;
    }
    let line_end = rest.find('\n').unwrap_or(rest.len());
    if !rest.get(..line_end).unwrap_or("").contains('"') {
        return None;
    }
    let quote = rest.find('"')?;
    let mut pos = start.saturating_add(quote).saturating_add(1);
    let mut escaped = false;
    while let Some(ch) = text.get(pos..).and_then(|tail| tail.chars().next()) {
        pos = pos.saturating_add(ch.len_utf8());
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
        } else if ch == '"' {
            return finish_tag(text, pos);
        }
    }
    Some(text.len())
}

fn finish_tag(text: &str, mut pos: usize) -> Option<usize> {
    while let Some(ch) = text.get(pos..).and_then(|tail| tail.chars().next()) {
        if ch == ']' {
            return Some(pos + ch.len_utf8());
        }
        if ch == '\n' {
            return Some(pos);
        }
        pos += ch.len_utf8();
    }
    Some(pos)
}

#[cfg(test)]
mod tests;
