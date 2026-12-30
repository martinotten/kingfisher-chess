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
const TWO_KINGS: &str = "8/8/8/8/8/8/4K3/7k w - - 0 1";
const REAL_POSITION: &str = "4k3/6KP/8/8/8/8/7p/8 w - - 0 1";

fn position(fen: &str) -> Chess {
    Fen::from_ascii(fen.as_bytes())
        .unwrap()
        .into_position(CastlingMode::Standard)
        .unwrap()
}

fn start() -> Chess {
    Chess::default()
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
fn inspect_position_counts_pieces_and_decides_probeability() {
    assert_eq!(inspect_position(&position(TWO_KINGS)), Ok(2));
    assert_eq!(inspect_position(&position(SEVEN_PIECES)), Ok(7));
    assert_eq!(
        inspect_position(&position("8/8/8/8/3PP3/5P2/4PPP1/K6k w - - 0 1")),
        Err(TablebaseError::NotProbeable { pieces: 8 })
    );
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
    assert_eq!(data.category, TablebaseCategory::Win);
    assert_eq!(data.dtz, Some(1));
    assert_eq!(data.precise_dtz, Some(1));
    assert_eq!(data.dtm, Some(17));
    assert_eq!(data.dtc, None);
    assert_eq!(data.moves.len(), 4);
    assert_eq!(
        data.moves[0].chess_move,
        legal_move(&position(REAL_POSITION), "h7h8q")
    );
    assert_eq!(data.moves[0].san, "h8=Q+");
    assert!(data.moves[0].zeroing);
    assert!(data.moves[0].conversion);
    assert_eq!(data.moves[0].dtz, Some(-2));
    assert_eq!(data.moves[0].dtm, Some(-16));
    assert_eq!(data.moves[0].category, TablebaseCategory::Loss);
    assert_eq!(data.moves[3].dtc, None);
    assert!(!data.moves[3].checkmate);
    assert_eq!(source.requests().len(), 1);
    assert_eq!(source.requests()[0].url, tablebase_url(&chess));
    let sorted = data
        .sorted_moves()
        .into_iter()
        .map(|entry| entry.san)
        .collect::<Vec<_>>();
    assert_eq!(sorted, vec!["h8=Q+", "h8=R+", "Kg8", "Kf6"]);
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
        assert_eq!(
            expected.as_str(),
            if text.is_empty() || text == "future-value" {
                "unknown"
            } else {
                text
            }
        );
    }
}

#[test]
fn missing_and_null_fields_never_fail_the_whole_answer() {
    let chess = position(TWO_KINGS);
    let body = br#"{
        "dtz": null, "precise_dtz": null, "dtm": null, "dtc": null, "dtw": null,
        "checkmate": null, "stalemate": null, "variant_win": null,
        "variant_loss": null, "insufficient_material": null,
        "category": null,
        "moves": [{"uci":"e2f2","san":null,"category":"syzygy-loss",
                   "dtz":null,"dtm":null,"zeroing":null}]
    }"#;
    let data = parse::parse_tablebase(body, &chess).unwrap();
    assert_eq!(data.category, TablebaseCategory::Unknown);
    assert_eq!(data.dtz, None);
    assert_eq!(data.dtc, None);
    assert!(!data.variant_win);
    assert_eq!(data.moves.len(), 1);
    assert_eq!(data.moves[0].category, TablebaseCategory::SyzygyLoss);
    assert_eq!(data.moves[0].san, "");
    assert_eq!(
        parse::parse_tablebase(br#"{"category":"syzygy-win"}"#, &chess)
            .unwrap()
            .category,
        TablebaseCategory::SyzygyWin
    );
    assert_eq!(
        parse::parse_tablebase(b"{}", &chess).unwrap(),
        TablebaseData::default()
    );
}

#[test]
fn sorted_moves_wins_shortest_first_draws_then_losses_longest_first() {
    let chess = start();
    let entry = |uci: &str, category: TablebaseCategory, dtz: Option<i64>, dtm: Option<i64>| {
        TablebaseMove {
            chess_move: legal_move(&chess, uci),
            san: uci.to_owned(),
            zeroing: false,
            conversion: false,
            checkmate: false,
            stalemate: false,
            variant_win: false,
            variant_loss: false,
            insufficient_material: false,
            dtz,
            precise_dtz: None,
            dtm,
            dtc: None,
            dtw: None,
            category,
        }
    };
    let data = TablebaseData {
        moves: vec![
            entry("e2e4", TablebaseCategory::Win, Some(5), None),
            entry("d2d4", TablebaseCategory::Loss, Some(-3), None),
            entry("g1f3", TablebaseCategory::Draw, Some(0), None),
            entry("b1c3", TablebaseCategory::Loss, Some(-1), None),
            entry("a2a3", TablebaseCategory::Win, Some(10), None),
            entry("h2h3", TablebaseCategory::Win, None, None),
            entry("a2a4", TablebaseCategory::Unknown, None, None),
            entry("g2g3", TablebaseCategory::BlessedLoss, None, Some(-2)),
            entry("b2b3", TablebaseCategory::Loss, None, None),
            entry("c2c3", TablebaseCategory::Loss, None, None),
        ],
        ..TablebaseData::default()
    };
    let order: Vec<String> = data
        .sorted_moves()
        .into_iter()
        .map(|item| item.san)
        .collect();
    assert_eq!(
        order,
        vec![
            "b1c3", "g2g3", "d2d4", "b2b3", "c2c3", "g1f3", "a2a4", "a2a3", "e2e4", "h2h3"
        ]
    );
    assert_eq!(data.moves.len(), 10);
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
            .probe(
                &position("8/8/8/8/3PP3/5P2/4PPP1/K6k w - - 0 1"),
                &Cancel::new()
            )
            .await,
        Err(TablebaseError::NotProbeable { pieces: 8 })
    );
}

#[test]
fn error_messages_describe_each_failure() {
    let cases = [
        (TablebaseError::NotProbeable { pieces: 8 }, "8 pieces"),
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
