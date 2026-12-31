#![allow(
    clippy::cognitive_complexity,
    clippy::too_many_lines,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run async cases and assert many response details in one place"
)]

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use futures_util::future::BoxFuture;
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Move};

use crate::allow_network::RequestError;
use crate::run_jobs::Cancel;

use super::*;

const SEVEN_PIECES: &str = "8/8/8/8/4P3/5P2/4PPP1/K6k w - - 0 1";
const EIGHT_PIECES: &str = "8/8/8/8/3PP3/5P2/4PPP1/K6k w - - 0 1";
const TWO_KINGS: &str = "8/8/8/8/8/8/4K3/7k w - - 0 1";
const REAL_POSITION: &str = "4k3/6KP/8/8/8/8/7p/8 w - - 0 1";

fn position(fen: &str) -> Chess {
    Fen::from_ascii(fen.as_bytes())
        .unwrap()
        .into_position(CastlingMode::Standard)
        .unwrap()
}

fn legal_move(position: &Chess, uci: &str) -> Move {
    UciMove::from_ascii(uci.as_bytes())
        .unwrap()
        .to_move(position)
        .unwrap()
}

struct FakeTablebase {
    responses: Mutex<VecDeque<Result<Vec<u8>, TablebaseError>>>,
    requests: Mutex<Vec<TablebaseRequest>>,
}

impl FakeTablebase {
    fn new(responses: Vec<Result<Vec<u8>, TablebaseError>>) -> Arc<Self> {
        Arc::new(Self {
            responses: Mutex::new(responses.into()),
            requests: Mutex::new(Vec::new()),
        })
    }

    fn requests(&self) -> Vec<TablebaseRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl TablebaseHttp for FakeTablebase {
    fn fetch(
        &self,
        request: TablebaseRequest,
        _cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, TablebaseError>> {
        self.requests.lock().unwrap().push(request);
        let response = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Ok(b"{}".to_vec()));
        Box::pin(async move { response })
    }
}

#[test]
fn few_pieces_without_castling_are_covered() {
    assert!(is_covered(&position(TWO_KINGS)));
    assert!(is_covered(&position(SEVEN_PIECES)));
    assert!(!is_covered(&position(EIGHT_PIECES)));
    assert!(!is_covered(&position("k7/8/8/8/8/8/8/4K2R w K - 0 1")));
    assert!(is_covered(&position("k7/8/8/8/8/8/8/4K2R w - - 0 1")));
}

#[test]
fn tablebase_url_encodes_the_position_fen() {
    let url = tablebase_url(&position(SEVEN_PIECES));
    assert_eq!(
        url,
        "https://tablebase.lichess.org/standard?fen=8%2F8%2F8%2F8%2F4P3%2F5P2%2F4PPP1%2FK6k+w+-+-+0+1"
    );
}

#[tokio::test]
async fn probe_parses_a_real_answer_with_null_distances_and_move_objects() {
    let body = br#"{
        "checkmate": false, "stalemate": false, "variant_win": false,
        "variant_loss": false, "insufficient_material": false,
        "dtz": 1, "precise_dtz": 1, "dtm": 17, "dtw": null, "dtc": null,
        "category": "win",
        "moves": [
            {"uci":"h7h8q","san":"h8=Q+","zeroing":true,"conversion":true,
             "checkmate":false,"stalemate":false,"variant_win":false,
             "variant_loss":false,"insufficient_material":false,
             "dtz":-2,"precise_dtz":-2,"dtm":-16,"dtw":null,"dtc":null,"category":"loss"},
            {"uci":"h7h8r","san":"h8=R+","zeroing":true,"conversion":true,
             "dtz":-2,"precise_dtz":-2,"dtm":-26,"category":"loss"},
            {"uci":"g7g8","san":"Kg8","dtz":0,"precise_dtz":0,"dtm":0,"category":"draw"},
            {"uci":"g7f6","san":"Kf6","dtz":1,"precise_dtz":1,"dtm":19,"category":"win"},
            null,
            {"uci":null,"san":"skip","category":"win"},
            {"uci":"e2e5","san":"illegal","category":"win"}
        ]
    }"#;
    let chess = position(REAL_POSITION);
    let source = FakeTablebase::new(vec![Ok(body.to_vec())]);
    let tablebase = Tablebase::new(source.clone());
    let data = tablebase.probe(&chess, &Cancel::new()).await.unwrap();
    assert_eq!((data.outcome(), data.dtm), (Outcome::Win, Some(17)));
    assert_eq!(source.requests().len(), 1);
    assert_eq!(source.requests()[0].url, tablebase_url(&chess));
    let best = &data.moves[0];
    assert_eq!(best.chess_move, legal_move(&chess, "h7h8q"));
    assert_eq!((best.dtz, best.dtm), (Some(-2), Some(-16)));
    let order: Vec<_> = data
        .moves
        .iter()
        .map(|entry| (entry.san.as_str(), entry.outcome()))
        .collect();
    let expected = [
        ("h8=Q+", Outcome::Win),
        ("h8=R+", Outcome::Win),
        ("Kg8", Outcome::Draw),
        ("Kf6", Outcome::Loss),
    ];
    assert_eq!(order, expected);
}

#[test]
fn every_category_spelling_and_unknown_future_values_parse() {
    let pairs = [
        ("win", TablebaseCategory::Win),
        ("unknown", TablebaseCategory::Unknown),
        ("syzygy-win", TablebaseCategory::SyzygyWin),
        ("maybe-win", TablebaseCategory::MaybeWin),
        ("cursed-win", TablebaseCategory::CursedWin),
        ("draw", TablebaseCategory::Draw),
        ("blessed-loss", TablebaseCategory::BlessedLoss),
        ("maybe-loss", TablebaseCategory::MaybeLoss),
        ("syzygy-loss", TablebaseCategory::SyzygyLoss),
        ("loss", TablebaseCategory::Loss),
        ("future-value", TablebaseCategory::Unknown),
        ("", TablebaseCategory::Unknown),
    ];
    for (text, expected) in pairs {
        assert_eq!(TablebaseCategory::from_wire(text), expected);
    }
}

#[test]
fn a_win_that_takes_too_long_for_the_fifty_move_rule_is_a_draw() {
    let outcome = |category| {
        let data = TablebaseData {
            category,
            ..TablebaseData::default()
        };
        data.outcome()
    };
    for win in [
        TablebaseCategory::Win,
        TablebaseCategory::SyzygyWin,
        TablebaseCategory::MaybeWin,
    ] {
        assert_eq!(outcome(win), Outcome::Win);
    }
    for loss in [
        TablebaseCategory::Loss,
        TablebaseCategory::SyzygyLoss,
        TablebaseCategory::MaybeLoss,
    ] {
        assert_eq!(outcome(loss), Outcome::Loss);
    }
    for draw in [
        TablebaseCategory::Draw,
        TablebaseCategory::CursedWin,
        TablebaseCategory::BlessedLoss,
    ] {
        assert_eq!(outcome(draw), Outcome::Draw);
    }
    assert_eq!(outcome(TablebaseCategory::Unknown), Outcome::Unknown);
}

#[test]
fn missing_and_null_fields_never_fail_the_whole_answer() {
    let chess = position(TWO_KINGS);
    let body = br#"{"dtm": null, "category": null,
        "moves": [{"uci":"e2f2","category":"syzygy-loss","dtz":null,"dtm":null}]}"#;
    let data = parse_position::parse_tablebase(body, &chess).unwrap();
    assert_eq!(data.category, TablebaseCategory::Unknown);
    assert_eq!(data.moves[0].category, TablebaseCategory::SyzygyLoss);
    assert_eq!(data.moves[0].san, "Kf2");
    assert_eq!(
        parse_position::parse_tablebase(b"{}", &chess).unwrap(),
        TablebaseData::default()
    );
}

#[test]
fn the_fastest_win_and_the_longest_resistance_come_first() {
    let entry = |uci: &str, category: &str, dtz: &str, dtm: &str| {
        format!(r#"{{"uci":"{uci}","category":"{category}","dtz":{dtz},"dtm":{dtm}}}"#)
    };
    let moves = [
        entry("e2e4", "win", "5", "null"),
        entry("d2d4", "loss", "-3", "null"),
        entry("g1f3", "draw", "0", "null"),
        entry("b1c3", "loss", "-1", "null"),
        entry("a2a3", "win", "10", "null"),
        entry("h2h3", "win", "null", "null"),
        entry("a2a4", "unknown", "null", "null"),
        entry("g2g3", "maybe-loss", "null", "-2"),
        entry("b2b3", "loss", "null", "null"),
        entry("c2c3", "blessed-loss", "null", "null"),
    ]
    .join(",");
    let body = format!(r#"{{"moves":[{moves}]}}"#);
    let data = parse_position::parse_tablebase(body.as_bytes(), &Chess::default()).unwrap();
    let order: Vec<_> = data.moves.iter().map(|item| item.san.as_str()).collect();
    assert_eq!(
        order,
        ["Nc3", "g3", "d4", "b3", "Nf3", "c3", "a3", "e4", "h3", "a4"]
    );
}

#[tokio::test]
async fn invalid_responses_and_errors_propagate_and_cancel_stays_local() {
    let chess = position(TWO_KINGS);
    let source = FakeTablebase::new(vec![
        Ok(b"not json".to_vec()),
        Err(TablebaseError::Request(RequestError::Offline)),
    ]);
    let tablebase = Tablebase::new(source.clone());
    assert!(matches!(
        tablebase.probe(&chess, &Cancel::new()).await,
        Err(TablebaseError::InvalidResponse { .. })
    ));
    assert_eq!(
        tablebase.probe(&chess, &Cancel::new()).await,
        Err(TablebaseError::Request(RequestError::Offline))
    );
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        tablebase.probe(&chess, &cancel).await,
        Err(TablebaseError::Request(RequestError::Cancelled))
    );
    assert_eq!(source.requests().len(), 2);
    assert_eq!(
        Tablebase::new(source)
            .probe(&position(EIGHT_PIECES), &Cancel::new())
            .await,
        Err(TablebaseError::NotCovered)
    );
}

#[test]
fn error_messages_describe_each_failure() {
    let cases = [
        (TablebaseError::NotCovered, "cover"),
        (
            TablebaseError::Request(RequestError::NotAllowed),
            "disabled",
        ),
        (TablebaseError::Request(RequestError::Offline), "reached"),
        (TablebaseError::Request(RequestError::TimedOut), "timed out"),
        (TablebaseError::Request(RequestError::TooLarge), "too large"),
        (
            TablebaseError::Request(RequestError::RateLimited { retry_after: None }),
            "rate limited",
        ),
        (TablebaseError::Request(RequestError::Status(503)), "503"),
        (
            TablebaseError::Request(RequestError::Cancelled),
            "cancelled",
        ),
        (
            TablebaseError::Request(RequestError::Malformed),
            "malformed",
        ),
        (
            TablebaseError::InvalidResponse {
                message: "bad".to_owned(),
            },
            "bad",
        ),
    ];
    for (error, needle) in cases {
        assert!(error.to_string().contains(needle), "{error}");
    }
}
