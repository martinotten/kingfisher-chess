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

#[test]
fn tokens_wrap_at_eighty_columns() {
    let mut writer = TokenWriter::new();
    writer.token(&"a".repeat(79));
    same(writer.column, 79);
    writer.token("b");
    same(writer.into_string(), format!("{}\nb", "a".repeat(79)));
    let mut writer = TokenWriter::new();
    writer.token("short");
    writer.token("word");
    same(writer.text(), "short word");
    same(writer.line_empty(), false);
    writer.newline();
    same(writer.line_empty(), true);
    writer.newline();
    same(writer.into_string(), "short word\n");
}

#[test]
fn token_spacing_respects_parens_and_newlines() {
    let mut writer = TokenWriter::new();
    writer.open_paren();
    writer.token("x");
    writer.close_paren();
    writer.token("y");
    same(writer.into_string(), "(x) y");
    let mut writer = TokenWriter::new();
    writer.push_raw("a\n");
    same(writer.line_empty(), true);
    writer.push_raw("b\nc");
    same(writer.text(), "a\nb\nc");
    same(writer.line_empty(), false);
    let mut writer = TokenWriter::new();
    writer.push_raw("x");
    writer.push_raw("y");
    same(writer.column, 2);
}

#[test]
fn comments_use_braces_or_line_blocks() {
    let mut writer = TokenWriter::new();
    writer.comment("plain");
    same(writer.into_string(), "{plain}");

    let mut writer = TokenWriter::new();
    writer.comment("line } one\n two\r\nthree\r");
    same(writer.text(), ";line } one\n;  two\r\r\n;three\r\r\n");
    truth(writer.line_empty());
}

#[test]
fn line_blocks_separate_consecutive_comments_and_follow_previous_text() {
    let mut writer = TokenWriter::new();
    writer.token("move");
    writer.comment("a}");
    writer.comment("b}");
    let text = writer.into_string();
    same(text, "move\n;a}\n\n;b}\n");
    let mut writer = TokenWriter::new();
    writer.comment("a}");
    writer.token("next");
    same(writer.into_string(), ";a}\nnext");
}

#[test]
fn display_width_counts_characters() {
    same(display_width("abc"), 3);
    same(display_width("äö"), 2);
    same(display_width(""), 0);
}

#[test]
fn token_wrap_boundary_and_close_paren_column_are_exact() {
    let mut writer = TokenWriter::new();
    writer.token(&"a".repeat(78));
    writer.token("b");
    same(writer.into_string(), format!("{} b", "a".repeat(78)));
    let mut writer = TokenWriter::new();
    writer.open_paren();
    writer.token("a");
    writer.close_paren();
    writer.token(&"x".repeat(77));
    same(writer.into_string(), format!("(a)\n{}", "x".repeat(77)));
}
