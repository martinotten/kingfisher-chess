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

fn one(end: usize) -> Vec<Range<usize>> {
    std::iter::once(0..end).collect()
}

#[test]
fn scanner_ignores_empty_and_whitespace_only_input() {
    same(split_games(""), Vec::<Range<usize>>::new());
    same(split_games(" \t\r\n"), Vec::<Range<usize>>::new());
    same(split_games("\u{feff}"), Vec::<Range<usize>>::new());
}

#[test]
fn scanner_covers_braces_comments_escapes_and_stray_chars() {
    let cases = [
        ("{unclosed", one(9)),
        ("}", one(1)),
        ("; comment", one(9)),
        ("% escape", one(8)),
        ("% escape\n", one(9)),
        ("(1-0)", one(5)),
        ("(a) *", one(5)),
        ("1. e4 *", one(7)),
        ("1. e4 ½-½", one(11)),
        ("1. e4 0-1 1. d4 *", vec![0..9, 10..17]),
    ];
    for (text, expected) in cases {
        same(split_games(text), expected);
    }
}

#[test]
fn scan_tag_recognises_tags_with_escaped_quotes() {
    same(scan_tag("[Event \"A\"]", 0), Some(11));
    same(scan_tag(" [Event \"A\"]", 1), Some(12));
    same(scan_tag("x", 0), None);
    same(scan_tag("[", 0), None);
    same(scan_tag("[]", 0), None);
    same(scan_tag("[ \"x\"]", 0), None);
    same(scan_tag("[\"x\"]", 0), None);
    same(scan_tag("[A\n\"x\"]", 0), None);
    same(scan_tag("[A \"x\\\"y\"]", 0), Some(10));
    same(scan_tag("[A \"x\"", 0), Some(6));
    same(scan_tag("[A \"\"", 0), Some(5));
    same(scan_tag("[A \"x\"y]", 0), Some(8));
    same(scan_tag("[Event \"A\"] tail", 0), Some(11));
    same(scan_tag("[A \"x]y\"] tail", 0), Some(9));
    let escaped = "[A \"a\\\"b\"] tail";
    same(scan_tag(escaped, 0), Some(escaped.find(']').unwrap() + 1));
    same(scan_tag("[\"\"]", 0), None);
    same(scan_tag("[]]", 0), None);
    same(scan_tag("[] \"x\"]", 0), None);
    same(scan_tag("[\n\"]", 0), None);
    same(scan_tag("[\r\"]", 0), None);
    same(scan_tag("", 0), None);
    truth(scan_tag("[A \"x\\", 0).is_some());
    truth(scan_tag("[A \"x", 0).is_some());
    truth(scan_tag("[A \"x\\\"", 0).is_some());
}

#[test]
fn scan_word_and_finish_tag_boundaries() {
    same(scan_word_end("abc def", 0), 3);
    same(scan_word_end(")", 0), 0);
    same(scan_word_end("", 0), 0);
    same(scan_word_end("äx y", 0), 3);
    same(finish_tag("[A \"x\"]", 6), Some(7));
    same(finish_tag("[A \"x\"\n", 6), Some(6));
    same(finish_tag("[A \"x", 5), Some(5));
}

#[test]
fn scanner_handles_tags_without_moves_and_missing_blank_lines() {
    let text = "[Event \"A\"]\n[Result \"*\"]\n\n[Event \"B\"]\n\n1. e4 *\n[Event \"C\"]\n1. d4 *";
    let games: Vec<&str> = split_games(text)
        .into_iter()
        .map(|range| &text[range])
        .collect();
    same(games.len(), 3);
    truth(games[0].starts_with("[Event \"A\"]") && games[0].ends_with("[Result \"*\"]"));
    truth(games[1].starts_with("[Event \"B\"]") && games[1].ends_with("1. e4 *"));
    truth(games[2].starts_with("[Event \"C\"]") && games[2].ends_with("1. d4 *"));
}

#[test]
fn scanner_treats_invalid_bracket_text_as_movetext() {
    let text = "1. e4 [junk] *";
    same(split_games(text), one(text.len()));
    let text = "[junk\n1. e4 *";
    same(split_games(text).len(), 1);
    let text = "1. e4 [Event \"x\"] 1-0";
    same(split_games(text), one(text.len()));
    same(split_games("1. e4 1-0 %x"), vec![0..9, 10..12]);
}

#[test]
fn scanner_handles_line_comments_followed_by_tags_and_results() {
    let text = "[Event \"A\"]\n\n1. e4 ; comment\n1... e5 *\n[Event \"B\"]\n1. d4 *";
    let ranges = split_games(text);
    same(ranges.len(), 2);
    truth(text[ranges[0].start..ranges[0].end].contains("; comment"));
    truth(text[ranges[1].start..ranges[1].end].starts_with("[Event \"B\"]"));
}

#[test]
fn scanner_bump_at_end_is_safe() {
    let mut scanner = GameScanner::new("a");
    scanner.pos = 1;
    scanner.bump();
    same(scanner.pos, 1);
    same(scanner.peek(), None);
    let mut scanner = GameScanner::new("");
    scanner.bump();
    same(scanner.pos, 0);
}

#[test]
fn result_token_predicate_matches_all_results() {
    for token in ["1-0", "0-1", "1/2-1/2", "½-½", "*"] {
        truth(is_result_token(token));
    }
    truth(!is_result_token("* "));
    truth(!is_result_token("e4"));
}
