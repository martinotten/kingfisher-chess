use super::*;

fn same<A: PartialEq<B> + std::fmt::Debug, B: std::fmt::Debug>(actual: A, expected: B) {
    let equal = actual == expected;
    assert!(equal, "{actual:?} != {expected:?}");
    drop(actual);
    drop(expected);
}

fn truth(value: bool) {
    assert!(value);
}

fn kinds(text: &str) -> Vec<TokenKind<'_>> {
    tokenize(text, 0, true)
        .into_iter()
        .map(|token| token.kind)
        .collect()
}

#[test]
fn tokenizer_reads_braces_parens_and_words() {
    same(
        kinds("(;\n) } {a{b}"),
        vec![
            TokenKind::Open,
            TokenKind::Line(""),
            TokenKind::Close,
            TokenKind::Word("}"),
            TokenKind::Brace("a{b"),
        ],
    );
    same(kinds(""), vec![]);
    same(
        kinds("$14 $ $abc"),
        vec![
            TokenKind::Word("$14"),
            TokenKind::Word("$"),
            TokenKind::Word("$abc"),
        ],
    );
    same(kinds("{unclosed"), vec![TokenKind::Brace("unclosed")]);
}

#[test]
fn tokenizer_handles_comments_and_line_endings() {
    same(
        kinds("; hi\r\nx"),
        vec![TokenKind::Line(" hi"), TokenKind::Word("x")],
    );
    same(
        kinds(";a\rb\nx"),
        vec![TokenKind::Line("a\rb"), TokenKind::Word("x")],
    );
    same(decode_line_comment(" hi"), "hi");
    same(decode_line_comment("hi"), "hi");
    same(decode_line_comment("  hi"), " hi");
    same(kinds("; only"), vec![TokenKind::Line(" only")]);
}

#[test]
fn escapes_only_apply_at_line_start() {
    same(
        kinds("%a\nb"),
        vec![TokenKind::Escape("%a\n"), TokenKind::Word("b")],
    );
    same(kinds("%a"), vec![TokenKind::Escape("%a")]);
    same(
        kinds("x %a"),
        vec![TokenKind::Word("x"), TokenKind::Word("%a")],
    );
    same(kinds(" \n%a\n"), vec![TokenKind::Escape("%a\n")]);
}

#[test]
fn token_offsets_cover_source_slices() {
    let text = "1. e4 {x} e5";
    let tokens = tokenize(text, 0, true);
    let slices: Vec<&str> = tokens.iter().map(|t| &text[t.start..t.end]).collect();
    same(slices, vec!["1.", "e4", "{x}", "e5"]);
    let mid = tokenize(text, 3, false);
    same(mid.len(), 3);
    same(&text[mid[0].start..mid[0].end], "e4");
}

#[test]
fn comment_block_continuation() {
    truth(!continues_comment_block(""));
    truth(continues_comment_block("\n"));
    truth(continues_comment_block(" \n "));
    truth(!continues_comment_block("\n\n"));
    truth(!continues_comment_block(" \t"));
}

#[test]
fn word_end_classification() {
    for ch in [' ', '\t', '\n', '\r', '{', '}', ';', '(', ')', '$'] {
        truth(is_word_end(ch));
    }
    for ch in ['a', '1', '+', '#', '[', ']', '!'] {
        truth(!is_word_end(ch));
    }
}

#[test]
fn next_is_checks_crlf() {
    let text = ";a\r\nb";
    let tokens = tokenize(text, 0, true);
    same(tokens[0].kind, TokenKind::Line("a"));
    let tokenizer = Tokenizer {
        text: "a\r\n",
        pos: 1,
        line_start: false,
    };
    truth(tokenizer.next_is('\n'));
    let tokenizer = Tokenizer {
        text: "ab",
        pos: 1,
        line_start: false,
    };
    truth(!tokenizer.next_is('\n'));
    let tokenizer = Tokenizer {
        text: "a",
        pos: 1,
        line_start: false,
    };
    truth(!tokenizer.next_is('\n'));
}

#[test]
fn find_brace_end_handles_boundaries_and_crlf() {
    let crlf = "abc\r\n\r\n[Event \"B\"]";
    same(find_brace_end(crlf, 0), (3, false));
    let no_blank = "abc\n[Event \"B\"]";
    same(find_brace_end(no_blank, 0), (no_blank.len(), false));
    let spaces = "abc\n   \n[Event \"B\"]";
    same(find_brace_end(spaces, 0), (3, false));
    let non_tag = "abc\n\nnot a tag\nmore";
    same(find_brace_end(non_tag, 0), (non_tag.len(), false));
    let blank_eof = "abc\n   ";
    same(find_brace_end(blank_eof, 0), (blank_eof.len(), false));
    let leading = "\n\n[Event \"B\"]";
    same(find_brace_end(leading, 0), (0, false));
    let indented = "abc\n\n  [Event \"B\"]";
    same(find_brace_end(indented, 0), (3, false));
    let invalid_tag = "abc\n\n[\"x\"]";
    same(find_brace_end(invalid_tag, 0), (invalid_tag.len(), false));
    same(find_brace_end("abc}", 0), (3, true));
    let tokens = tokenize("{\r\n\r\n[Event \"B\"]", 0, true);
    same(tokens[0].kind, TokenKind::Brace(""));
    same(tokens[0].end, 1);
    truth(tokens[0].unterminated);
}
