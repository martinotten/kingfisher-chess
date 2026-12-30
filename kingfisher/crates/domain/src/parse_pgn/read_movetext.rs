/// A lexical token of movetext with its byte range in the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Token<'a> {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) kind: TokenKind<'a>,
    pub(super) unterminated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TokenKind<'a> {
    Brace(&'a str),
    Line(&'a str),
    Escape(&'a str),
    Open,
    Close,
    Word(&'a str),
}

pub(super) fn tokenize<'a>(text: &'a str, start: usize, line_start: bool) -> Vec<Token<'a>> {
    let mut tokenizer = Tokenizer {
        text,
        pos: start,
        line_start,
    };
    let mut tokens = Vec::new();
    while let Some(token) = tokenizer.next_token() {
        tokens.push(token);
    }
    tokens
}

struct Tokenizer<'a> {
    text: &'a str,
    pos: usize,
    line_start: bool,
}

impl<'a> Tokenizer<'a> {
    fn next_token(&mut self) -> Option<Token<'a>> {
        self.skip_whitespace();
        let start = self.pos;
        let ch = self.peek()?;
        let (kind, unterminated) = match ch {
            '{' => {
                let (kind, closed) = self.brace();
                (kind, !closed)
            }
            ';' => (self.line_comment(), false),
            '%' if self.line_start => (self.escape(start), false),
            '(' => (self.single(TokenKind::Open), false),
            ')' => (self.single(TokenKind::Close), false),
            _ => (self.word(start), false),
        };
        self.line_start = false;
        Some(Token {
            start,
            end: self.pos,
            kind,
            unterminated,
        })
    }

    fn brace(&mut self) -> (TokenKind<'a>, bool) {
        self.pos += 1;
        let content_start = self.pos;
        let (content_end, closed) = find_brace_end(self.text, content_start);
        self.pos = if closed { content_end + 1 } else { content_end };
        (
            TokenKind::Brace(self.slice(content_start, content_end)),
            closed,
        )
    }

    fn line_comment(&mut self) -> TokenKind<'a> {
        self.pos += 1;
        let content_start = self.pos;
        while let Some(ch) = self.peek() {
            if ch == '\n' || (ch == '\r' && self.next_is('\n')) {
                break;
            }
            self.advance();
        }
        let content = self.slice(content_start, self.pos);
        TokenKind::Line(content)
    }

    fn escape(&mut self, start: usize) -> TokenKind<'a> {
        while let Some(ch) = self.peek() {
            self.advance();
            if ch == '\n' {
                return TokenKind::Escape(self.slice(start, self.pos));
            }
        }
        TokenKind::Escape(self.slice(start, self.pos))
    }

    fn single(&mut self, kind: TokenKind<'a>) -> TokenKind<'a> {
        self.pos += 1;
        kind
    }

    fn word(&mut self, start: usize) -> TokenKind<'a> {
        if self.peek() == Some('$') {
            self.pos += 1;
            self.advance_while(|ch| ch.is_ascii_alphanumeric());
        } else {
            self.advance_while(|ch| !is_word_end(ch));
        }
        if self.pos == start {
            self.advance();
        }
        TokenKind::Word(self.slice(start, self.pos))
    }

    fn advance_while(&mut self, keep: impl Fn(char) -> bool) {
        while self.peek().is_some_and(&keep) {
            self.advance();
        }
    }

    fn skip_whitespace(&mut self) {
        while let Some(ch) = self.peek() {
            if !ch.is_whitespace() {
                break;
            }
            if ch == '\n' {
                self.line_start = true;
            }
            self.advance();
        }
    }

    fn next_is(&self, wanted: char) -> bool {
        let next = self.pos + '\r'.len_utf8();
        self.text.get(next..).and_then(|rest| rest.chars().next()) == Some(wanted)
    }

    fn peek(&self) -> Option<char> {
        self.text.get(self.pos..)?.chars().next()
    }

    fn advance(&mut self) {
        if let Some(ch) = self.peek() {
            self.pos += ch.len_utf8();
        }
    }

    fn slice(&self, start: usize, end: usize) -> &'a str {
        self.text.get(start..end).unwrap_or("")
    }
}

fn is_word_end(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '{' | '}' | ';' | '(' | ')' | '$')
}

/// Decodes one semicolon-comment line: strips a conventional leading space.
pub(super) fn decode_line_comment(line: &str) -> String {
    line.strip_prefix(' ').unwrap_or(line).to_string()
}

/// Whether the gap between two line-comment tokens continues one comment.
pub(super) fn continues_comment_block(gap: &str) -> bool {
    gap.chars().filter(|ch| *ch == '\n').count() == 1
}

/// Finds the end of a brace comment starting at `content_start`.
///
/// Returns the content end and whether a closing brace was found. An
/// unterminated comment stops before a blank line followed by a tag line so
/// one missing `}` cannot swallow the rest of the file.
pub(super) fn find_brace_end(text: &str, content_start: usize) -> (usize, bool) {
    let mut pos = content_start;
    while let Some(ch) = text.get(pos..).and_then(|rest| rest.chars().next()) {
        if ch == '}' {
            return (pos, true);
        }
        if ch == '\n' && boundary_after_newline(text, pos) {
            let end = if text.get(..pos).is_some_and(|before| before.ends_with('\r')) {
                pos.saturating_sub(1)
            } else {
                pos
            };
            return (end, false);
        }
        pos += ch.len_utf8();
    }
    (pos, false)
}

fn boundary_after_newline(text: &str, newline: usize) -> bool {
    let mut pos = newline.saturating_add(1);
    let mut saw_blank = false;
    while let Some(ch) = text.get(pos..).and_then(|rest| rest.chars().next()) {
        if ch == '\n' {
            saw_blank = true;
            pos += 1;
            continue;
        }
        let line_end = text
            .get(pos..)
            .and_then(|rest| rest.find('\n'))
            .map_or(text.len(), |offset| pos + offset);
        let line = text.get(pos..line_end).unwrap_or("").trim_end_matches('\r');
        if line.trim_matches([' ', '\t']).is_empty() {
            if line_end >= text.len() {
                return false;
            }
            saw_blank = true;
            pos = line_end.saturating_add(1);
            continue;
        }
        return saw_blank && starts_tag_line(text, pos);
    }
    false
}

fn starts_tag_line(text: &str, start: usize) -> bool {
    let rest = text
        .get(start..)
        .unwrap_or("")
        .trim_start_matches([' ', '\t']);
    let Some(after) = rest.strip_prefix('[') else {
        return false;
    };
    let name_end = after
        .find(|ch: char| ch.is_whitespace() || matches!(ch, '"' | ']'))
        .unwrap_or(after.len());
    if name_end == 0 {
        return false;
    }
    let tail = after
        .get(name_end..)
        .unwrap_or("")
        .trim_start_matches([' ', '\t']);
    tail.starts_with('"')
}

#[cfg(test)]
mod tests;
