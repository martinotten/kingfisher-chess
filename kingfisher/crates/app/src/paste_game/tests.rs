use std::sync::Mutex;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use kingfisher_domain::write_pgn::{PgnOptions, write_pgn};

use std::sync::Arc;

use super::*;
use crate::allow_network::RequestError;
use crate::run_jobs::Cancel;

const LIVE: &str = include_str!("tests/live.json");
const DAILY: &str = include_str!("tests/daily.json");

fn games(text: &str) -> Vec<GameTree> {
    match read_pasted(text) {
        Ok(Pasted::Games(games)) => games,
        other => panic!("{text}: {other:?}"),
    }
}

fn link(text: &str) -> GameLink {
    match read_pasted(text) {
        Ok(Pasted::Link(link)) => link,
        other => panic!("{text}: {other:?}"),
    }
}

fn refusal(text: &str) -> PasteError {
    read_pasted(text).expect_err(text)
}

fn tag<'a>(tree: &'a GameTree, name: &str) -> Option<&'a str> {
    let tag = tree.tags().iter().find(|tag| tag.name == name)?;
    Some(&tag.value)
}

fn sans(tree: &GameTree) -> String {
    let text = write_pgn(tree, PgnOptions::default());
    let moves = text.rsplit("\n\n").find(|part| !part.trim().is_empty());
    let words = moves.expect("moves").split_whitespace();
    let words: Vec<_> = words.filter(|word| !word.ends_with('.')).collect();
    words.join(" ")
}

#[test]
fn every_game_of_a_text_is_read_in_its_order() {
    let one = games("\u{feff} [Event \"X\"]\n\n1. e4 e5 * ");
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].main_line().count(), 3);
    let two = games("1. e4 *\n\n1. d4 d5 *");
    assert_eq!(
        [two[0].main_line().count(), two[1].main_line().count()],
        [2, 3]
    );
    let only_tags = games("[White \"A\"]\n\n*");
    assert_eq!(tag(&only_tags[0], "White"), Some("A"));
}

#[test]
fn text_without_a_tag_or_a_move_is_no_game() {
    for text in [
        "",
        "  \n ",
        "\u{feff}",
        "hello world",
        "*",
        "ftp://example.org/x",
    ] {
        assert_eq!(refusal(text), PasteError::NoGame, "{text:?}");
    }
}

#[test]
fn a_position_becomes_a_game_without_moves() {
    let fen = "4k3/8/8/8/8/8/8/4K3 w - - 0 1";
    let game = games(&format!(" {fen}\n"));
    assert_eq!(game[0].start().fen(), fen);
    assert_eq!(game[0].main_line().count(), 1);
    for short in ["4k3/8/8/8/8/8/8/4K3", "4k3/8/8/8/8/8/8/4K3 w - -"] {
        assert_eq!(games(short)[0].start().fen(), fen);
    }
    assert_eq!(refusal("8/8/8/8/8/8/8/8 w - - 0 1"), PasteError::InvalidFen);
    assert_eq!(refusal("4k3/8/8/8/8/8/8/4K3 x"), PasteError::InvalidFen);
    let too_long = format!("{fen} more");
    assert_eq!(refusal(&too_long), PasteError::NoGame);
}

#[test]
fn a_fen_inside_a_game_is_not_the_text_itself() {
    let game = games("[FEN \"4k3/8/8/8/8/8/8/4K3 w - - 0 1\"]\n1. Kd2 *");
    assert_eq!(game[0].main_line().count(), 2);
}

#[test]
fn lichess_games_are_known_by_every_address_they_have() {
    let game = GameLink::Lichess("q7ZvsdUF".to_owned());
    for address in [
        "https://lichess.org/q7ZvsdUF",
        "http://lichess.org/q7ZvsdUF/black#34",
        "HTTPS://Lichess.org/q7ZvsdUF/white",
        "https://en.lichess.org/q7ZvsdUFabcd",
        "https://lichess.org/game/export/q7ZvsdUF?evals=0",
        "https://lichess.org/embed/game/q7ZvsdUF",
        " lichess.org/q7ZvsdUF/\n",
    ] {
        assert_eq!(link(address), game, "{address}");
    }
}

#[test]
fn chess_com_games_are_known_by_every_address_they_have() {
    let game = |daily| GameLink::ChessCom {
        id: "123".to_owned(),
        daily,
    };
    for (address, daily) in [
        ("https://www.chess.com/game/live/123", false),
        ("https://www.chess.com/live/game/123?move=4", false),
        ("chess.com/game/123", false),
        ("https://www.chess.com/analysis/game/live/123", false),
        ("https://www.chess.com/game/daily/123", true),
        ("https://www.chess.com/daily/game/123", true),
    ] {
        assert_eq!(link(address), game(daily), "{address}");
    }
    let newer = "https://www.chess.com/game/live/fbaa35aa-ffdc-11f1-85d9-c8405601000f";
    let GameLink::ChessCom { id, daily } = link(newer) else {
        panic!("a game of Chess.com");
    };
    assert_eq!(id, "fbaa35aa-ffdc-11f1-85d9-c8405601000f");
    assert!(!daily);
}

#[test]
fn other_addresses_are_refused() {
    for address in [
        "https://example.org/q7ZvsdUF",
        "https://notlichess.org/q7ZvsdUF",
        "https://lichess.org",
        "https://lichess.org/@/someone",
        "https://lichess.org/training/12345678",
        "https://lichess.org/q7Zvsd_F",
        "https://lichess.org/q7ZvsdUF9",
        "lichess.org/broadcast",
        "https://www.chess.com/events/123",
        "https://www.chess.com/game/live/12a",
        "https://www.chess.com/game/live/fbaa35aa",
        "https://www.chess.com/game/live/fbaa35aa-ffdc-11f1-85d9-c8405601000f-1",
        "https://www.chess.com/game/live/fbaa35aaffdc-11f1-85d9-c840-5601000f",
        "https://www.chess.com/game/live/gbaa35aa-ffdc-11f1-85d9-c8405601000f",
        "https://",
    ] {
        assert_eq!(refusal(address), PasteError::UnknownLink, "{address}");
    }
}

#[test]
fn an_address_inside_a_game_is_not_the_text_itself() {
    let game = games("[Site \"https://lichess.org/q7ZvsdUF\"]\n\n1. e4 *");
    assert_eq!(tag(&game[0], "Site"), Some("https://lichess.org/q7ZvsdUF"));
}

struct FakeServer {
    answer: Result<Vec<u8>, PasteError>,
    asked: Mutex<Vec<LinkRequest>>,
}

impl LinkHttp for FakeServer {
    fn fetch(
        &self,
        request: LinkRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, PasteError>> {
        self.asked.lock().unwrap().push(request);
        Box::pin(ready(self.answer.clone()))
    }
}

fn fetch(
    address: &str,
    answer: Result<&str, RequestError>,
) -> (Result<GameTree, PasteError>, LinkRequest) {
    let server = Arc::new(FakeServer {
        answer: answer
            .map(|text| text.as_bytes().to_vec())
            .map_err(PasteError::from),
        asked: Mutex::default(),
    });
    let fetcher = GameFetcher::new(Arc::clone(&server) as Arc<dyn LinkHttp>);
    let result = fetcher.fetch(&link(address), &Cancel::new()).now_or_never();
    let mut asked = std::mem::take(&mut *server.asked.lock().unwrap());
    assert_eq!(asked.len(), 1);
    (result.expect("the answer is there"), asked.remove(0))
}

const LICHESS: &str = "lichess.org/q7ZvsdUF";
const CHESS_COM: &str = "chess.com/game/live/1";

#[test]
fn lichess_is_asked_for_pgn() {
    let (game, request) = fetch(LICHESS, Ok("[White \"A\"]\n\n1. e4 e5 1-0"));
    assert_eq!(request.url, "https://lichess.org/game/export/q7ZvsdUF");
    assert_eq!(request.accept, "application/x-chess-pgn");
    assert_eq!(game.unwrap().main_line().count(), 3);
}

#[test]
fn a_live_game_of_chess_com_has_its_tags_and_every_move() {
    let (game, request) = fetch(CHESS_COM, Ok(LIVE));
    assert_eq!(request.url, "https://www.chess.com/callback/live/game/1");
    assert_eq!(request.accept, "application/json");
    let game = game.unwrap();
    assert_eq!(sans(&game), include_str!("tests/live.txt").trim());
    let names: Vec<_> = game.tags().iter().map(|tag| tag.name.as_str()).collect();
    let first = ["Event", "Site", "Date", "White", "Black", "Result"];
    assert_eq!(names[..6], first);
    assert!(!names.contains(&"FEN") && !names.contains(&"SetUp"));
    assert_eq!(tag(&game, "WhiteElo"), Some("3256"));
}

#[test]
fn a_daily_game_of_chess_com_has_its_own_address() {
    let (game, request) = fetch("chess.com/game/daily/29099782", Ok(DAILY));
    let url = "https://www.chess.com/callback/daily/game/29099782";
    assert_eq!(request.url, url);
    let game = game.unwrap();
    assert_eq!(tag(&game, "Event"), Some("Let's Play!"));
    assert_eq!(game.main_line().count(), 24);
}

#[test]
fn chess960_games_keep_their_start_their_castling_and_their_promotions() {
    for (answer, moves) in [
        (
            include_str!("tests/chess960_castling.json"),
            include_str!("tests/chess960_castling.txt"),
        ),
        (
            include_str!("tests/chess960_promotion.json"),
            include_str!("tests/chess960_promotion.txt"),
        ),
    ] {
        let game = fetch(CHESS_COM, Ok(answer)).0.unwrap();
        assert_eq!(sans(&game), moves.trim());
        assert_eq!(tag(&game, "Variant"), Some("Chess960"));
        assert_eq!(tag(&game, "initialSetup"), None);
    }
}

/// A game from `fen` with one move.
fn one_move(fen: &str, code: &str) -> Result<String, PasteError> {
    let code = code.replace('"', "\\\"");
    let answer = format!(
        r#"{{"game": {{"moveList": "{code}", "pgnHeaders": {{"SetUp": "1", "FEN": "{fen}"}}}}}}"#
    );
    fetch(CHESS_COM, Ok(&answer)).0.map(|game| {
        let sans = sans(&game);
        sans.trim_end_matches(" *").to_owned()
    })
}

#[test]
fn a_pawn_promotes_to_every_piece_and_to_every_side() {
    let white = "3r1r2/4P3/8/8/8/8/k7/7K w - - 0 1";
    for (letter, san) in [
        ('{', "exd8=Q"),
        ('~', "e8=Q"),
        ('}', "exf8=Q"),
        ('(', "exd8=N"),
        ('^', "e8=N"),
        (')', "exf8=N"),
        ('[', "exd8=R"),
        ('_', "e8=R"),
        (']', "exf8=R"),
        ('@', "exd8=B"),
        ('#', "e8=B"),
        ('$', "exf8=B"),
    ] {
        assert_eq!(one_move(white, &format!("0{letter}")).as_deref(), Ok(san));
    }
    let black = "7k/K7/8/8/8/8/4p3/3R1R2 b - - 0 1";
    for (letter, san) in [('{', "exd1=Q+"), ('_', "e1=R"), ('$', "exf1=B")] {
        let played = one_move(black, &format!("m{letter}"));
        assert_eq!(
            played.unwrap().trim_end_matches('+'),
            san.trim_end_matches('+')
        );
    }
}

#[test]
fn moves_that_cannot_be_played_make_the_answer_unreadable() {
    let start = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";
    for code in ["m", "mCm", "mD", "m ", " C", "&C", "m~", "4~"] {
        let played = one_move(start, code);
        assert_eq!(played, Err(PasteError::UnreadableAnswer), "{code}");
    }
}

#[test]
fn tags_survive_quotes_and_odd_values() {
    let answer = r#"{"game": {"moveList": "mC", "pgnHeaders":
        {"Event": "a \"b\" \\ c", "Odd": null, "Result": "none"}}}"#;
    let game = fetch(CHESS_COM, Ok(answer)).0.unwrap();
    assert_eq!(tag(&game, "Event"), Some(r#"a "b" \ c"#));
    assert_eq!(tag(&game, "Odd"), None);
    assert_eq!(sans(&game), "e4 *");
    let unplayed = r#"{"game": {"pgnHeaders": {"White": "A"}}}"#;
    let game = fetch(CHESS_COM, Ok(unplayed)).0.unwrap();
    assert_eq!(game.main_line().count(), 1);
}

#[test]
fn a_server_that_has_no_game_says_why() {
    let page = Ok("<html>Sign in</html>");
    for address in [LICHESS, CHESS_COM] {
        assert_eq!(
            fetch(address, page.clone()).0.unwrap_err(),
            PasteError::UnreadableAnswer
        );
        let missing = fetch(address, Err(RequestError::Status(404))).0;
        assert_eq!(missing.unwrap_err(), PasteError::GameNotFound);
        let refused = fetch(address, Err(RequestError::Status(403))).0;
        assert_eq!(refused.unwrap_err(), PasteError::UnreadableAnswer);
        let offline = fetch(address, Err(RequestError::Offline)).0;
        assert_eq!(offline.unwrap_err(), RequestError::Offline.into());
    }
}
