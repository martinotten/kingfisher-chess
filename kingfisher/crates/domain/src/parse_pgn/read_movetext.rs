/// A lexical token of movetext with its byte range in the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Token<'a> {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) kind: TokenKind<'a>,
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
        let kind = match ch {
            '{' => self.brace(),
            ';' => self.line_comment(),
            '%' if self.line_start => self.escape(start),
            '(' => self.single(TokenKind::Open),
            ')' => self.single(TokenKind::Close),
            _ => self.word(start),
        };
        self.line_start = false;
        Some(Token {
            start,
            end: self.pos,
            kind,
        })
    }

    fn brace(&mut self) -> TokenKind<'a> {
        self.pos += 1;
        let content_start = self.pos;
        while let Some(ch) = self.peek() {
            if ch == '}' {
                let content_end = self.pos;
                self.pos += 1;
                return TokenKind::Brace(self.slice(content_start, content_end));
            }
            self.advance();
        }
        TokenKind::Brace(self.slice(content_start, self.pos))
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
            self.advance_while(|ch| ch.is_ascii_digit());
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

/// Decodes one semicolon-comment line: strips a conventional leading space.
fn is_word_end(ch: char) -> bool {
    ch.is_whitespace() || matches!(ch, '{' | '}' | ';' | '(' | ')' | '$')
}

pub(super) fn decode_line_comment(line: &str) -> String {
    line.strip_prefix(' ').unwrap_or(line).to_string()
}

/// Whether the gap between two line-comment tokens continues one comment.
pub(super) fn continues_comment_block(gap: &str) -> bool {
    !gap.is_empty() && gap.chars().filter(|ch| *ch == '\n').count() == 1
}

#[cfg(test)]
mod tests;
