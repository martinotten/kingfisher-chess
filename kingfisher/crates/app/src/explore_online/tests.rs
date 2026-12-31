#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run async cases; production runtimes belong to desktop"
)]

use std::collections::VecDeque;

use futures_util::future::BoxFuture;
use shakmaty::Color;
use shakmaty::uci::UciMove;

use super::build_urls::{game_url, position_url};
use super::parse_position::parse_position;
use super::*;
use crate::remember_choice::{ChoiceStore, MemoryStore};

const START: &str = "rnbqkbnr%2Fpppppppp%2F8%2F8%2F8%2F8%2FPPPPPPPP%2FRNBQKBNR+w+KQkq+-+0+1";
const HOUR: Duration = Duration::from_secs(3600);

type Answer = Result<Vec<u8>, ExplorerError>;

struct FakeHttp {
    answers: Mutex<VecDeque<Answer>>,
    requests: Mutex<Vec<ExplorerRequest>>,
}

impl FakeHttp {
    fn new(answers: Vec<Answer>) -> Arc<Self> {
        Arc::new(Self {
            answers: Mutex::new(answers.into()),
            requests: Mutex::default(),
        })
    }

    fn requests(&self) -> Vec<ExplorerRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl ExplorerHttp for FakeHttp {
    fn fetch(&self, request: ExplorerRequest, _: Cancel) -> BoxFuture<'static, Answer> {
        self.requests.lock().unwrap().push(request);
        let answer = self.answers.lock().unwrap().pop_front();
        Box::pin(async move { answer.expect("an answer for every request") })
    }
}

fn query(source: OnlineSource) -> OnlineQuery {
    OnlineQuery {
        source,
        position: Chess::default(),
        filter: OnlineFilter::default(),
    }
}

fn url(query: &OnlineQuery) -> String {
    position_url(query).unwrap().url
}

fn read(endpoint: Endpoint, body: &str) -> OnlinePosition {
    parse_position(endpoint, body.as_bytes(), &Chess::default()).unwrap()
}

#[test]
fn master_games_are_filtered_by_year_only() {
    let mut query = query(OnlineSource::Masters);
    assert_eq!(
        url(&query),
        format!("{EXPLORER_BASE_URL}/masters?fen={START}")
    );
    query.filter.from_year = Some(1999);
    query.filter.to_year = Some(2024);
    query.filter.player = "alice".to_owned();
    assert_eq!(
        url(&query),
        format!("{EXPLORER_BASE_URL}/masters?fen={START}&since=1999&until=2024")
    );
    assert_eq!(position_url(&query).unwrap().endpoint, Endpoint::Masters);
}

#[test]
fn lichess_games_are_filtered_by_speed_rating_and_whole_years() {
    let mut query = query(OnlineSource::Lichess);
    query.filter.speeds = vec![GameSpeed::Blitz, GameSpeed::Rapid];
    query.filter.ratings = vec![Rating::ALL[4], Rating::ALL[8]];
    query.filter.from_year = Some(2020);
    query.filter.to_year = Some(2021);
    assert_eq!(
        url(&query),
        format!(
            "{EXPLORER_BASE_URL}/lichess?fen={START}&speeds=blitz%2Crapid&since=2020-01&until=2021-12&ratings=1600%2C2500"
        )
    );
    assert_eq!(position_url(&query).unwrap().endpoint, Endpoint::Lichess);
}

#[test]
fn games_of_one_player_have_a_side_and_no_ratings() {
    let mut query = query(OnlineSource::Lichess);
    query.filter.speeds = GameSpeed::ALL.to_vec();
    query.filter.player = "Some_Player-1".to_owned();
    let speeds = "ultraBullet%2Cbullet%2Cblitz%2Crapid%2Cclassical%2Ccorrespondence";
    let expected = |color: &str| {
        format!(
            "{EXPLORER_BASE_URL}/player?fen={START}&speeds={speeds}&player=Some_Player-1&color={color}"
        )
    };
    assert_eq!(url(&query), expected("white"));
    query.filter.color = PlayerColor::Black;
    assert_eq!(url(&query), expected("black"));
    assert_eq!(position_url(&query).unwrap().endpoint, Endpoint::Player);
}

#[test]
fn a_game_name_never_leads_to_another_address() {
    let masters = game_url(OnlineSource::Masters, "zEaZZlau").unwrap();
    assert_eq!(
        masters.url,
        "https://explorer.lichess.org/masters/pgn/zEaZZlau"
    );
    let lichess = game_url(OnlineSource::Lichess, "q7ZvsdUF").unwrap();
    assert_eq!(lichess.url, "https://lichess.org/game/export/q7ZvsdUF");
    assert_eq!(lichess.endpoint, Endpoint::Game);
    for id in ["", "../api/account", "a/b", "a?b", "ä"] {
        let refused = game_url(OnlineSource::Lichess, id);
        assert!(
            matches!(refused, Err(ExplorerError::InvalidResponse { .. })),
            "{id}"
        );
    }
}

fn check(change: impl Fn(&mut OnlineFilter)) -> Result<(), ExplorerError> {
    let mut filter = OnlineFilter::default();
    change(&mut filter);
    filter.check()
}

#[test]
fn a_player_name_has_only_letters_a_lichess_name_can_have() {
    let player = Err(ExplorerError::InvalidFilter(FilterField::Player));
    assert_eq!(check(|_| {}), Ok(()));
    assert_eq!(check(|filter| filter.player = "a".repeat(30)), Ok(()));
    assert_eq!(check(|filter| filter.player = "a".repeat(31)), player);
    assert_eq!(check(|filter| filter.player = "a b".to_owned()), player);
}

#[test]
fn years_have_four_digits_and_the_right_order() {
    let years = Err(ExplorerError::InvalidFilter(FilterField::Years));
    assert_eq!(check(|filter| filter.from_year = Some(1000)), Ok(()));
    assert_eq!(check(|filter| filter.from_year = Some(999)), years);
    assert_eq!(check(|filter| filter.to_year = Some(10_000)), years);
    let span = |from: u16, to: u16| {
        check(move |filter| {
            filter.from_year = Some(from);
            filter.to_year = Some(to);
        })
    };
    assert_eq!(span(2020, 2020), Ok(()));
    assert_eq!(span(2021, 2020), years);
    let mut refused = query(OnlineSource::Masters);
    refused.filter.to_year = Some(1);
    assert_eq!(
        position_url(&refused).map(|target| target.url),
        years.map(|()| String::new())
    );
}

#[test]
fn choices_keep_their_order_and_the_last_one_stays() {
    let mut filter = OnlineFilter::default();
    assert!(!filter.speeds.contains(&GameSpeed::UltraBullet));
    assert_eq!(filter.ratings[0].lowest(), 1000);
    filter.toggle_speed(GameSpeed::UltraBullet);
    assert_eq!(filter.speeds, GameSpeed::ALL);
    filter.toggle_speed(GameSpeed::Blitz);
    filter.toggle_speed(GameSpeed::Blitz);
    assert_eq!(filter.speeds, GameSpeed::ALL, "the same filter as before");
    for speed in GameSpeed::ALL {
        filter.toggle_speed(speed);
    }
    assert_eq!(filter.speeds, [GameSpeed::Correspondence]);
    filter.toggle_rating(Rating::ALL[0]);
    assert_eq!(filter.ratings, Rating::ALL);
    for rating in Rating::ALL {
        filter.toggle_rating(rating);
    }
    assert_eq!(filter.ratings, [Rating::ALL[8]]);
}

#[test]
fn settings_survive_a_restart_and_unusable_ones_are_replaced() {
    let store = MemoryStore::new();
    let (first, replaced) = OnlineSettings::load(&store);
    assert_eq!((first.source, replaced), (None, false));
    let mut settings = first;
    settings.source = Some(OnlineSource::Lichess);
    settings.filter.toggle_rating(Rating::ALL[1]);
    settings.filter.player = "alice".to_owned();
    settings.filter.from_year = Some(2015);
    settings.save(&store).unwrap();
    assert_eq!(OnlineSettings::load(&store), (settings, false));
    for broken in [
        r#"{"filter":{"speeds":[]}}"#,
        r#"{"filter":{"ratings":[]}}"#,
        r#"{"filter":{"ratings":[1300]}}"#,
        r#"{"filter":{"player":"a b"}}"#,
        r#"{"source":"elsewhere"}"#,
    ] {
        store.write(SETTINGS_KEY, broken).unwrap();
        assert_eq!(
            OnlineSettings::load(&store),
            (OnlineSettings::default(), true),
            "{broken}"
        );
    }
}

fn full_answer() -> OnlinePosition {
    read(
        Endpoint::Masters,
        r#"{"white": 10, "draws": 30, "black": 20,
        "moves": [
            {"uci": "e2e4", "san": "wrong", "averageRating": 2400, "white": 5, "draws": 4, "black": 3},
            {"uci": "g1f3", "averageOpponentRating": 1500, "white": null},
            {"uci": "b1c3", "averageRating": 0},
            {"uci": "e2e5"}, {"uci": null}, null],
        "topGames": [
            {"uci": "e2e4", "id": "one", "winner": "white", "year": 2025,
             "white": {"name": "W", "rating": 2800}, "black": {"name": "B", "rating": 0}},
            {"uci": "d2d4", "id": "two", "winner": "black"}, {"uci": "d2d4"}, null],
        "recentGames": [
            {"uci": "e2e4", "id": "one"}, {"uci": "c2c4", "id": "three", "winner": null}],
        "opening": {"eco": "A00", "name": "Start"}}"#,
    )
}

#[test]
fn an_answer_lists_the_legal_moves() {
    let answer = full_answer();
    assert_eq!((answer.white, answer.draws, answer.black), (10, 30, 20));
    assert_eq!(answer.total(), 60);
    assert_eq!(answer.moves.len(), 3);
    let e4 = &answer.moves[0];
    let uci = UciMove::from_ascii(b"e2e4").unwrap();
    assert_eq!(e4.chess_move, uci.to_move(&Chess::default()).unwrap());
    assert_eq!((e4.san.as_str(), e4.average_rating), ("e4", Some(2400)));
    assert_eq!((e4.white, e4.draws, e4.black), (5, 4, 3));
    assert_eq!(answer.moves[1].average_rating, Some(1500));
    assert_eq!(answer.moves[2].average_rating, None, "0 stands for unknown");
    assert_eq!(answer.opening.unwrap().eco, "A00");
}

#[test]
fn a_notable_game_that_is_also_new_is_listed_once() {
    let answer = full_answer();
    let ids: Vec<_> = answer.games.iter().map(|game| game.id.as_str()).collect();
    assert_eq!(ids, ["one", "two", "three"]);
    let winners: Vec<_> = answer.games.iter().map(|game| game.winner).collect();
    assert_eq!(winners, [Some(Color::White), Some(Color::Black), None]);
    let game = &answer.games[0];
    assert_eq!((game.san.as_str(), game.year), ("e4", Some(2025)));
    assert_eq!(
        (game.white.name.as_str(), game.white.rating),
        ("W", Some(2800))
    );
    assert_eq!(game.black.rating, None);
}

#[test]
fn missing_fields_are_no_failure_but_other_text_is() {
    assert_eq!(read(Endpoint::Masters, "{}"), OnlinePosition::default());
    let nameless = r#"{"moves": null, "opening": null, "topGames": null, "white": null}"#;
    assert_eq!(read(Endpoint::Lichess, nameless), OnlinePosition::default());
    let error = parse_position(Endpoint::Masters, b"<html>", &Chess::default());
    assert!(matches!(error, Err(ExplorerError::InvalidResponse { .. })));
}

#[test]
fn the_newest_line_counts_for_the_games_of_a_player() {
    let body = "{\"white\": 1}\n{\"white\": 2}\n\n";
    assert_eq!(read(Endpoint::Player, body).white, 2);
    let error = parse_position(Endpoint::Lichess, body.as_bytes(), &Chess::default());
    assert!(error.is_err(), "only the games of a player come in lines");
    let error = parse_position(Endpoint::Player, b"\n", &Chess::default());
    assert!(error.is_err());
}

#[tokio::test]
async fn answers_are_remembered_for_three_hours() {
    let http = FakeHttp::new(vec![Ok(br#"{"white": 7}"#.to_vec())]);
    let explorer = Explorer::new(http.clone());
    let masters = query(OnlineSource::Masters);
    assert_eq!(explorer.known(&masters, HOUR), None);
    let answer = explorer
        .explore(&masters, Some(ExplorerToken::new("")), &Cancel::new())
        .await
        .unwrap();
    explorer.remember(&masters, &answer, HOUR);
    assert_eq!(explorer.known(&masters, HOUR * 3), Some(answer));
    assert_eq!(explorer.known(&query(OnlineSource::Lichess), HOUR), None);
    assert_eq!(explorer.known(&masters, HOUR * 4), None);
    let requests = http.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].endpoint, Endpoint::Masters);
    assert_eq!(requests[0].token, None, "an empty token is none");
    let mut refused = masters;
    refused.filter.to_year = Some(1);
    explorer.remember(&refused, &OnlinePosition::default(), HOUR);
    assert_eq!(explorer.known(&refused, HOUR), None);
}

#[tokio::test]
async fn a_failed_or_cancelled_request_says_so() {
    let refused = ExplorerError::Request(RequestError::Status(401));
    let http = FakeHttp::new(vec![Err(refused.clone()), Ok(b"no json".to_vec())]);
    let explorer = Explorer::new(http.clone());
    let lichess = query(OnlineSource::Lichess);
    let token = ExplorerToken::new("tok");
    let cancel = Cancel::new();
    let ask = || explorer.explore(&lichess, Some(token.clone()), &cancel);
    assert_eq!(ask().await, Err(refused));
    assert!(matches!(
        ask().await,
        Err(ExplorerError::InvalidResponse { .. })
    ));
    cancel.cancel();
    assert_eq!(ask().await, Err(RequestError::Cancelled.into()));
    let requests = http.requests();
    assert_eq!(requests.len(), 2, "nothing is sent after cancelling");
    assert_eq!(requests[0].token.as_ref(), Some(&token));
}

#[tokio::test]
async fn a_listed_game_is_fetched_with_its_moves() {
    let http = FakeHttp::new(vec![
        Ok(b"1. e4 *".to_vec()),
        Ok(b"<html>busy</html>".to_vec()),
    ]);
    let explorer = Explorer::new(http.clone());
    let cancel = Cancel::new();
    let game = explorer.game(OnlineSource::Masters, "abc", &cancel).await;
    let game = game.unwrap();
    assert_eq!(game.children(game.root()).unwrap().len(), 1);
    let game = explorer.game(OnlineSource::Masters, "abc", &cancel).await;
    assert!(matches!(game, Err(ExplorerError::InvalidResponse { .. })));
    let game = explorer.game(OnlineSource::Masters, "/", &cancel).await;
    assert!(game.is_err());
    assert_eq!(http.requests().len(), 2);
}

#[test]
fn a_token_never_shows_up_in_debug_output() {
    let empty = ExplorerToken::new("");
    assert_eq!(empty.authorization_header(), None);
    let token = ExplorerToken::new("secret-token");
    assert_eq!(
        token.authorization_header().as_deref(),
        Some("Bearer secret-token")
    );
    assert_eq!(format!("{token:?}"), "ExplorerToken(<redacted>)");
}

#[test]
fn only_a_refused_request_asks_for_a_sign_in() {
    assert!(ExplorerError::Request(RequestError::Status(401)).needs_sign_in());
    assert!(!ExplorerError::Request(RequestError::Status(500)).needs_sign_in());
    assert!(!ExplorerError::Request(RequestError::Offline).needs_sign_in());
}

#[test]
fn the_cache_drops_the_answer_unused_for_longest() {
    let mut cache = ExplorerCache::new(2, HOUR);
    let answer = |white| OnlinePosition {
        white,
        ..OnlinePosition::default()
    };
    cache.insert("a".to_owned(), answer(1), Duration::ZERO);
    cache.insert("b".to_owned(), answer(2), Duration::ZERO);
    cache.insert("a".to_owned(), answer(3), Duration::ZERO);
    assert_eq!(cache.get("b", Duration::ZERO), Some(answer(2)));
    cache.insert("c".to_owned(), answer(4), Duration::ZERO);
    assert_eq!(cache.get("a", Duration::ZERO), None, "used longest ago");
    assert_eq!(cache.get("b", Duration::ZERO), Some(answer(2)));
    assert_eq!(cache.get("b", HOUR), None, "too old");
    assert_eq!(cache.get("c", Duration::ZERO), Some(answer(4)));
    let mut none = ExplorerCache::new(0, HOUR);
    none.insert("a".to_owned(), answer(1), Duration::ZERO);
    assert_eq!(none.get("a", Duration::ZERO), None);
}
