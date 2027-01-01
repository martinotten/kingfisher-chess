use super::*;

#[test]
fn parses_a_simple_game() {
    let game = parse_game("1. e4 e5 *");
    assert_eq!(game.notes, vec![]);
    assert_eq!(game.tree.main_line().count(), 3);
}

/// The fast parser with the place of each move in the legal moves as its byte.
fn plain(text: &str) -> Option<PlainGame> {
    let parsed = parse_plain_game(text, |legal, played| {
        let place = legal.iter().position(|legal| *legal == played);
        Ok::<_, ()>(u8::try_from(place.expect("legal")).expect("small"))
    });
    parsed.expect("encoded")
}

/// The moves of the same text in the same encoding, read by the full parser.
fn full(text: &str) -> Vec<u8> {
    use shakmaty::Position as _;
    let game = parse_game(text);
    assert_eq!(game.notes, vec![], "{text}");
    let mut position = game.tree.start().position().clone();
    let mut moves = Vec::new();
    for node in game.tree.main_line().skip(1) {
        let step = game.tree.node(node).and_then(crate::game_tree::Node::step);
        let Some(crate::game_tree::Step::Move(played)) = step else {
            panic!("no move in {text}");
        };
        let legal = position.legal_moves();
        let place = legal.iter().position(|legal| *legal == played);
        moves.push(u8::try_from(place.expect("legal")).expect("small"));
        position.play_unchecked(played);
    }
    moves
}

#[test]
fn the_fast_parser_reads_plain_games_like_the_full_one() {
    let tagged = "[White \"Anna\"]\n[Black \"Ben\"]\n\n1. e4 e5\n2.Nf3  2... Nc6 3. Bb5 1-0\n";
    for text in [
        tagged,
        "\u{feff}1. d4 d5 1/2-1/2",
        "1. e4 d5 2. e5 f5 3. exf6 e.p. *",
        "[FEN \"8/4P1k1/8/8/8/8/8/K7 w - - 0 1\"]\n\n1. e8=Q *",
        "*",
        "",
    ] {
        let game = plain(text).expect(text);
        let tree = parse_game(text).tree;
        assert_eq!(game.moves, full(text), "{text}");
        assert_eq!(game.tags, tree.tags(), "{text}");
        assert_eq!(game.outcome, tree.outcome(), "{text}");
        assert_eq!(&game.start, tree.start(), "{text}");
    }
    assert_eq!(plain(tagged).expect("plain").moves.len(), 5);
}

#[test]
fn the_fast_parser_leaves_everything_else_to_the_full_one() {
    for text in [
        "1. e4 {good} e5 *",
        "1. e4{good} e5 *",
        "1. e4 d5 2. ed5{good} *",
        "1. e4 } e5 *",
        "1. e4 ; rest\n e5 *",
        "1. e4 (1. d4) e5 *",
        "1. e4 ) e5 *",
        "1. e4 $1 e5 *",
        "% escaped\n1. e4 *",
        "1. e4! e5 *",
        "1. e4 !! e5 *",
        "1. e4 e5 2. Ke3 *",
        "1. e4 \u{2192} e5 *",
        "[FEN \"nonsense\"]\n\n1. e4 *",
    ] {
        assert_eq!(plain(text), None, "{text}");
    }
}

#[test]
fn the_fast_parser_reports_a_move_that_cannot_be_encoded() {
    let parsed = parse_plain_game("1. e4 *", |_, _| Err("no place"));
    assert_eq!(parsed, Err("no place"));
}
