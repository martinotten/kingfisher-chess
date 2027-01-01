#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run async cases"
)]

use std::sync::Mutex;

use futures_util::future::{BoxFuture, ready};

use super::*;
use crate::allow_network::RequestError;

const ANSWER: &str = r#"[
    {"id": 1503014, "name": "Carlsen, Magnus", "federation": "NOR", "year": 1990, "title": "GM",
     "standard": 2804, "rapid": 2792, "blitz": 2867, "gender": "M", "photo": {"small": "x"}},
    {"id": 584001860, "name": "Sanico, Magnus Carlsen", "year": 2019},
    {"id": 16234464, "name": "Ermitsch, Magnus", "inactive": true}]"#;

struct Answering {
    answer: Result<&'static str, FideError>,
    asked: Mutex<Vec<String>>,
}

impl FideHttp for Answering {
    fn fetch(
        &self,
        request: FideRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, FideError>> {
        self.asked.lock().unwrap().push(request.url);
        let answer = self.answer.clone();
        Box::pin(ready(answer.map(|body| body.as_bytes().to_vec())))
    }
}

fn answering(answer: Result<&'static str, FideError>) -> (Arc<Answering>, FideList) {
    let source = Arc::new(Answering {
        answer,
        asked: Mutex::default(),
    });
    (Arc::clone(&source), FideList::new(source))
}

fn named(name: &str) -> FidePlayer {
    FidePlayer {
        id: 7,
        name: name.to_owned(),
        title: None,
        federation: None,
        year: None,
        standard: None,
        rapid: None,
        blitz: None,
        inactive: false,
    }
}

#[tokio::test]
async fn only_entries_with_the_name_are_found_with_all_they_say() {
    let (source, list) = answering(Ok(ANSWER));
    let found = list.find("Carlsen, Magnus", &Cancel::new()).await.unwrap();
    assert_eq!(
        *source.asked.lock().unwrap(),
        ["https://lichess.org/api/fide/player?q=carlsen+magnus"]
    );
    let names: Vec<_> = found.iter().map(|player| player.name.as_str()).collect();
    assert_eq!(names, ["Carlsen, Magnus", "Sanico, Magnus Carlsen"]);
    let carlsen = FidePlayer {
        id: 1_503_014,
        title: Some("GM".into()),
        federation: Some("NOR".into()),
        year: Some(1990),
        standard: Some(2804),
        rapid: Some(2792),
        blitz: Some(2867),
        ..named("Carlsen, Magnus")
    };
    assert_eq!(found.first(), Some(&carlsen));
    assert_eq!(carlsen.page(), "https://ratings.fide.com/profile/1503014");

    let found = list.find("Ermitsch", &Cancel::new()).await.unwrap();
    assert!(found.iter().all(|player| player.inactive) && found.len() == 1);
}

#[tokio::test]
async fn a_common_name_offers_three_entries() {
    let (_, list) = answering(Ok(
        r#"[{"id": 1, "name": "Li, Wei"}, {"id": 2, "name": "Li, Wei"},
        {"id": 3, "name": "Li, Wei"}, {"id": 4, "name": "Li, Wei"}]"#,
    ));
    let found = list.find("Li, Wei", &Cancel::new()).await.unwrap();
    let ids: Vec<_> = found.iter().map(|player| player.id).collect();
    assert_eq!(ids, [1, 2, 3]);
}

/// Names of the entries offered for `asked` when the list answers with `listed`.
async fn offered(listed: &[&str], asked: &str) -> Vec<String> {
    let entry = |name| format!(r#"{{"id": 1, "name": "{name}"}}"#);
    let entries: Vec<String> = listed.iter().map(entry).collect();
    let answer = format!("[{}]", entries.join(","));
    let (source, list) = answering(Ok(Box::leak(answer.into_boxed_str())));
    let found = list.find(asked, &Cancel::new()).await.unwrap();
    assert_eq!(source.asked.lock().unwrap().len(), 1);
    found.into_iter().map(|player| player.name).collect()
}

#[tokio::test]
async fn names_fit_in_any_order_with_initials_and_without_accents() {
    for (own, asked, fits) in [
        ("Carlsen, Magnus", "Magnus Carlsen", true),
        ("Carlsen, Magnus", "Carlsen,M", true),
        ("Carlsen, Magnus", "carlsen", true),
        ("Carlsen, Magnus", "Carlsen, Henrik", false),
        ("Carlsen, Magnus", "arlsen", false),
        ("Duda, Jan-Krzysztof", "Duda, Jan Krzysztof", true),
        ("Wisniewska, Anna", "Wiśniewska, Anna", true),
        ("Kasparov, Garry", "Kasparov, Gary", true),
        ("Korchnoi, Viktor", "Victor Korchnoi", true),
        ("Ding, Liren", "Ding, Lei", false),
        ("Kasparow, Garry", "Kasparov, Gary", false),
    ] {
        let found = offered(&[own], asked).await;
        assert_eq!(found.len(), usize::from(fits), "{own} / {asked}");
    }
}

#[tokio::test]
async fn another_spelling_is_only_offered_when_nobody_has_the_name() {
    let listed = ["Kasparov, Garry", "Kasparov, Sergey", "Kasparov, Gary"];
    assert_eq!(offered(&listed, "Kasparov, Gary").await, ["Kasparov, Gary"]);
    let listed = ["Kasparov, Garry", "Kasparov, Sergey"];
    assert_eq!(
        offered(&listed, "Kasparov, Gary").await,
        ["Kasparov, Garry"]
    );
}

#[tokio::test]
async fn the_server_gets_plain_words_and_is_not_asked_without_any() {
    let (source, list) = answering(Ok(ANSWER));
    list.find("Carlsen,M", &Cancel::new()).await.unwrap();
    let asked = std::mem::take(&mut *source.asked.lock().unwrap());
    assert_eq!(asked, ["https://lichess.org/api/fide/player?q=carlsen+m"]);
    for nobody in ["", "?", " , "] {
        assert_eq!(list.find(nobody, &Cancel::new()).await, Ok(vec![]));
    }
    assert!(source.asked.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_failure_and_an_unreadable_answer_are_told_apart() {
    let offline = FideError::Request(RequestError::Offline);
    let (_, list) = answering(Err(offline.clone()));
    let answer = list.find("Carlsen", &Cancel::new()).await;
    assert_eq!(FideState::from_answer(answer), FideState::Failed(offline));

    let (_, list) = answering(Ok("{}"));
    let answer = list.find("Carlsen", &Cancel::new()).await;
    assert!(matches!(answer, Err(FideError::InvalidResponse { .. })));

    assert_eq!(FideState::default(), FideState::NotAsked);
    assert_eq!(FideState::from_answer(Ok(vec![])), FideState::Found(vec![]));
}
