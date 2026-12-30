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

use crate::run_jobs::Cancel;

use super::*;

const SEVEN_PIECES: &str = "8/8/8/8/4P3/5P2/4PPP1/K6k w - - 0 1";
const TWO_KINGS: &str = "8/8/8/8/8/8/4K3/7k w - - 0 1";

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
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, TablebaseError>> {
        let _ = cancel;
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
fn inspect_position_decides_probeability_from_the_position() {
    assert_eq!(inspect_position(TWO_KINGS), Ok(2));
    assert_eq!(inspect_position(SEVEN_PIECES), Ok(7));
    assert_eq!(
        inspect_position("8/8/8/8/3PP3/5P2/4PPP1/K6k w - - 0 1"),
        Err(TablebaseError::NotProbeable { pieces: 8 })
    );
    assert_eq!(
        inspect_position("not a fen"),
        Err(TablebaseError::InvalidFen)
    );
    assert_eq!(
        inspect_position("8/8/8/8/8/8/8/Kk6 w - - 0 1"),
        Err(TablebaseError::InvalidFen)
    );
    assert_eq!(
        inspect_position("8/8/8/8/8/8/8/8 w - - 0 1"),
        Err(TablebaseError::InvalidFen)
    );
}

#[test]
fn tablebase_url_encodes_the_whole_fen() {
    let url = tablebase_url(SEVEN_PIECES);
    assert_eq!(
        url,
        "https://tablebase.lichess.org/standard?fen=8%2F8%2F8%2F8%2F4P3%2F5P2%2F4PPP1%2FK6k+w+-+-+0+1"
    );
}

#[tokio::test]
async fn probe_returns_parsed_category_dtz_dtm_and_moves() {
    let body = br#"{
        "checkmate": false, "stalemate": false, "variant_win": true,
        "variant_loss": false, "insufficient_material": false,
        "dtz": 3, "precise_dtz": 4, "dtm": 5, "category": "cursed-win",
        "moves": [{
            "uci": "a1b1", "san": "Kb1", "zeroing": true, "checkmate": false,
            "stalemate": false, "variant_win": false, "variant_loss": false,
            "insufficient_material": false, "dtz": -1, "precise_dtz": -2,
            "dtm": -3, "category": "blessed-loss"
        }]
    }"#;
    let source = FakeTablebase::new(vec![Ok(body.to_vec())]);
    let tablebase = Tablebase::new(source.clone());
    let data = tablebase.probe(SEVEN_PIECES, &Cancel::new()).await.unwrap();
    assert!(data.variant_win);
    assert_eq!(data.dtz, 3);
    assert_eq!(data.precise_dtz, 4);
    assert_eq!(data.dtm, 5);
    assert_eq!(data.category, Some(TablebaseCategory::CursedWin));
    assert_eq!(data.moves[0].uci, "a1b1");
    assert_eq!(data.moves[0].san, "Kb1");
    assert!(data.moves[0].zeroing);
    assert_eq!(data.moves[0].dtz, -1);
    assert_eq!(data.moves[0].precise_dtz, -2);
    assert_eq!(data.moves[0].dtm, -3);
    assert_eq!(data.moves[0].category, Some(TablebaseCategory::BlessedLoss));
    let requests = source.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].url, tablebase_url(SEVEN_PIECES));
}

#[test]
fn every_category_spelling_deserializes() {
    let cases = [
        ("win", TablebaseCategory::Win),
        ("unknown", TablebaseCategory::Unknown),
        ("maybe-win", TablebaseCategory::MaybeWin),
        ("cursed-win", TablebaseCategory::CursedWin),
        ("draw", TablebaseCategory::Draw),
        ("blessed-loss", TablebaseCategory::BlessedLoss),
        ("maybe-loss", TablebaseCategory::MaybeLoss),
        ("loss", TablebaseCategory::Loss),
    ];
    for (text, expected) in cases {
        let decoded: TablebaseCategory = serde_json::from_str(&format!("\"{text}\"")).unwrap();
        assert_eq!(decoded, expected);
    }
}

#[test]
fn sorted_moves_orders_losses_then_others_then_wins_stably() {
    let entry = |san: &str, category: Option<TablebaseCategory>| TablebaseMove {
        san: san.to_owned(),
        category,
        ..TablebaseMove::default()
    };
    let data = TablebaseData {
        moves: vec![
            entry("win-1", Some(TablebaseCategory::Win)),
            entry("draw-1", Some(TablebaseCategory::Draw)),
            entry("loss-1", Some(TablebaseCategory::Loss)),
            entry("none-1", None),
            entry("win-2", Some(TablebaseCategory::Win)),
            entry("cursed", Some(TablebaseCategory::CursedWin)),
        ],
        ..TablebaseData::default()
    };
    let order: Vec<String> = data
        .sorted_moves()
        .into_iter()
        .map(|entry| entry.san)
        .collect();
    assert_eq!(
        order,
        vec!["loss-1", "draw-1", "none-1", "cursed", "win-1", "win-2"]
    );
    assert_eq!(data.moves.len(), 6);
}

#[tokio::test]
async fn missing_fields_default_and_invalid_responses_fail() {
    let source = FakeTablebase::new(vec![Ok(b"{}".to_vec()), Ok(b"not json".to_vec())]);
    let tablebase = Tablebase::new(source.clone());
    assert_eq!(
        tablebase.probe(SEVEN_PIECES, &Cancel::new()).await.unwrap(),
        TablebaseData::default()
    );
    let error = tablebase
        .probe(TWO_KINGS, &Cancel::new())
        .await
        .unwrap_err();
    assert!(matches!(error, TablebaseError::InvalidResponse { .. }));
    assert_eq!(source.requests().len(), 2);
}

#[tokio::test]
async fn invalid_positions_and_cancellation_never_reach_the_port() {
    let source = FakeTablebase::new(Vec::new());
    let tablebase = Tablebase::new(source.clone());
    assert_eq!(
        tablebase.probe("bad fen", &Cancel::new()).await,
        Err(TablebaseError::InvalidFen)
    );
    assert_eq!(
        tablebase
            .probe("8/8/8/8/3PP3/5P2/4PPP1/K6k w - - 0 1", &Cancel::new())
            .await,
        Err(TablebaseError::NotProbeable { pieces: 8 })
    );
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        tablebase.probe(SEVEN_PIECES, &cancel).await,
        Err(TablebaseError::Cancelled)
    );
    assert!(source.requests().is_empty());
}

#[tokio::test]
async fn port_errors_are_propagated() {
    let source = FakeTablebase::new(vec![Err(TablebaseError::Offline)]);
    let tablebase = Tablebase::new(source);
    assert_eq!(
        tablebase.probe(TWO_KINGS, &Cancel::new()).await,
        Err(TablebaseError::Offline)
    );
}

#[test]
fn error_messages_describe_each_failure() {
    let cases = [
        (TablebaseError::InvalidFen, "valid FEN"),
        (TablebaseError::NotProbeable { pieces: 8 }, "8 pieces"),
        (TablebaseError::NotAllowed, "disabled"),
        (TablebaseError::Offline, "reached"),
        (TablebaseError::TimedOut, "timed out"),
        (TablebaseError::TooLarge, "too large"),
        (
            TablebaseError::RateLimited { retry_after: None },
            "rate limited",
        ),
        (TablebaseError::Status { status: 503 }, "503"),
        (TablebaseError::Cancelled, "cancelled"),
        (TablebaseError::Malformed, "malformed"),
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
