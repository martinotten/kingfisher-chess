use std::path::PathBuf;

use kingfisher_domain::game_tree::Outcome;

use super::*;

const LOST: Outcome = Outcome::BlackWins;

fn game(white: bool, outcome: Outcome) -> PlayerGame {
    PlayerGame {
        white,
        outcome,
        rating: None,
        date: 0,
        speed: None,
        opening: None,
    }
}

fn profile(games: Vec<PlayerGame>) -> PlayerState {
    let mut state = PlayerState::new(PathBuf::from("/tmp/a.duckdb"), "Ada".into());
    state.finish(Ok(games));
    state
}

#[test]
fn time_controls_have_a_speed() {
    for (tag, speed) in [
        ("60+0", Some(Speed::Bullet)),
        ("60+2", Some(Speed::Bullet)),
        ("60+3", Some(Speed::Blitz)),
        ("179", Some(Speed::Bullet)),
        ("180", Some(Speed::Blitz)),
        ("180+2", Some(Speed::Blitz)),
        ("479", Some(Speed::Blitz)),
        ("480", Some(Speed::Rapid)),
        ("1499", Some(Speed::Rapid)),
        ("1500", Some(Speed::Classical)),
        ("40/7200:3600", Some(Speed::Classical)),
        ("40/5400+30:1800+30", Some(Speed::Classical)),
        (" 300 + 0 ", Some(Speed::Blitz)),
        ("4294967295+4294967295", Some(Speed::Classical)),
        ("1/86400", Some(Speed::Correspondence)),
        ("-", Some(Speed::Correspondence)),
        ("?", None),
        ("", None),
        ("180+x", None),
    ] {
        assert_eq!(Speed::from_tag(tag), speed, "{tag}");
    }
}

#[test]
fn results_count_from_the_players_side() {
    let state = profile(vec![
        game(true, Outcome::WhiteWins),
        game(true, Outcome::WhiteWins),
        game(true, LOST),
        game(true, Outcome::Draw),
        game(false, LOST),
        game(false, Outcome::WhiteWins),
        game(false, Outcome::WhiteWins),
        game(false, Outcome::Draw),
        game(false, Outcome::Unknown),
    ]);
    let summary = state.summary();
    let tally = |wins, draws, losses| Tally {
        wins,
        draws,
        losses,
    };
    assert_eq!(summary.games, 9);
    assert_eq!(summary.white, tally(2, 1, 1));
    assert_eq!(summary.black, tally(1, 1, 2));
    assert_eq!(summary.both(), tally(3, 2, 3));
    assert_eq!(summary.both().games(), 8);
    assert_eq!(summary.white.score(), Some(0.625));
    assert_eq!(Tally::default().score(), None);
}

fn rated(date: i32, rating: u16) -> PlayerGame {
    PlayerGame {
        date,
        rating: Some(rating),
        ..game(true, Outcome::Draw)
    }
}

#[test]
fn each_day_has_its_highest_rating() {
    let state = profile(vec![
        rated(20_240_305, 2100),
        rated(20_240_101, 2000),
        rated(20_240_101, 2010),
        rated(20_240_101, 1995),
        rated(20_240_000, 1990),
        rated(20_240_401, 2060),
        rated(20_240_401, 2050),
        rated(20_240_402, 2050),
        rated(20_240_402, 2040),
        game(true, Outcome::Draw),
    ]);
    let point = |date, rating| RatingPoint { date, rating };
    let summary = state.summary();
    assert_eq!(
        summary.ratings,
        [
            point(20_240_000, 1990),
            point(20_240_101, 2010),
            point(20_240_305, 2100),
            point(20_240_401, 2060),
            point(20_240_402, 2050),
        ]
    );
    assert_eq!(summary.best_rating, Some(point(20_240_305, 2100)));
    assert_eq!(summary.last_rating, Some(point(20_240_402, 2040)));
}

#[test]
fn a_rating_without_a_year_can_still_be_the_best() {
    let state = profile(vec![
        rated(506, 2800),
        rated(9999, 2700),
        rated(10_000, 2600),
    ]);
    let point = |date, rating| RatingPoint { date, rating };
    let summary = state.summary();
    assert_eq!(summary.ratings, [point(10_000, 2600)]);
    assert_eq!(summary.best_rating, Some(point(506, 2800)));
    assert_eq!(summary.last_rating, Some(point(10_000, 2600)));
    // The first of two equal ratings is the one that was reached.
    let state = profile(vec![rated(20_240_101, 2000), rated(20_240_102, 2000)]);
    let best = state.summary().best_rating;
    assert_eq!(best, Some(point(20_240_101, 2000)));
}

#[test]
fn the_most_played_openings_come_first_for_each_colour() {
    let names = ["A", "B", "C", "D", "E", "F", "G"];
    let mut games = Vec::new();
    for (index, name) in names.into_iter().enumerate() {
        for _ in 0..=index {
            let mut game = game(name != "G", Outcome::WhiteWins);
            game.opening = Some(name);
            games.push(game);
        }
    }
    let mut unfinished = game(true, Outcome::Unknown);
    unfinished.opening = Some("Z");
    for _ in 0..9 {
        games.push(unfinished.clone());
    }
    games.push(game(true, Outcome::WhiteWins));
    let state = profile(games);
    let summary = state.summary();
    let white: Vec<_> = summary
        .white_openings
        .iter()
        .map(|row| (row.name, row.games, row.tally.wins))
        .collect();
    assert_eq!(
        white,
        [
            ("Z", 9, 0),
            ("F", 6, 6),
            ("E", 5, 5),
            ("D", 4, 4),
            ("C", 3, 3),
            ("B", 2, 2),
        ]
    );
    let [only] = summary.black_openings.as_slice() else {
        panic!("one opening with Black");
    };
    assert_eq!((only.name, only.games, only.tally.losses), ("G", 7, 7));
}

#[test]
fn one_speed_or_all_games_count() {
    let mut blitz = game(true, Outcome::WhiteWins);
    blitz.speed = Some(Speed::Blitz);
    let mut bullet = game(true, LOST);
    bullet.speed = Some(Speed::Bullet);
    let mut state = profile(vec![blitz, bullet, game(false, Outcome::Draw)]);
    assert_eq!(state.speeds(), [Speed::Bullet, Speed::Blitz]);
    assert_eq!((state.speed(), state.summary().games), (None, 3));
    state.choose_speed(Some(Speed::Blitz));
    assert_eq!(state.speed(), Some(Speed::Blitz));
    assert_eq!((state.summary().games, state.summary().white.wins), (1, 1));
    state.choose_speed(None);
    assert_eq!(state.summary().games, 3);
}

#[test]
fn a_profile_is_read_or_says_why_not() {
    let mut state = PlayerState::new(PathBuf::from("/tmp/a.duckdb"), "Ada".into());
    assert!(state.is_reading());
    assert_eq!(state.name(), "Ada");
    assert_eq!(state.database(), PathBuf::from("/tmp/a.duckdb"));
    assert_eq!(state.error(), None);
    let error = SummarizePlayerError::Failed("why".into());
    state.finish(Err(error.clone()));
    assert!(!state.is_reading());
    assert_eq!(state.error(), Some(&error));
    assert_eq!(state.summary(), &PlayerSummary::default());
    assert!(error.to_string().contains("why"));
    assert!(
        SummarizePlayerError::Cancelled
            .to_string()
            .contains("cancelled")
    );
}
