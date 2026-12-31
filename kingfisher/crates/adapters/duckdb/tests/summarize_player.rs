//! The profile of a player from a database that was filled game by game.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration tests set up fixtures with assertions"
)]

use std::path::{Path, PathBuf};

use duckdb::Connection;
use kingfisher_app::create_database::{CreateDatabasePort, CreateDatabaseRequest};
use kingfisher_app::insert_game::{InsertGamePort, InsertGameRequest};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_app::summarize_player::{
    PlayerGame, Speed, SummarizePlayerError, SummarizePlayerPort,
};
use kingfisher_domain::game_tree::Outcome;
use kingfisher_duckdb::create_database::DuckDbCreator;
use kingfisher_duckdb::insert_game::DuckDbInserter;
use kingfisher_duckdb::summarize_player::DuckDbPlayers;
use tempfile::{TempDir, tempdir};

fn database(games: &[&str]) -> (TempDir, PathBuf) {
    let folder = tempdir().unwrap();
    let path = folder.path().join("players.duckdb");
    let request = CreateDatabaseRequest {
        target: path.clone(),
        title: "Players".into(),
        description: String::new(),
    };
    let creator = DuckDbCreator::new();
    creator.create_database(&request, &Cancel::new()).unwrap();
    for pgn in games {
        let request = InsertGameRequest {
            database: path.clone(),
            replaces: None,
            pgn: (*pgn).to_owned(),
        };
        DuckDbInserter.insert_game(&request).unwrap();
    }
    (folder, path)
}

fn games_of(path: &Path, player: &str) -> Vec<PlayerGame> {
    let games = DuckDbPlayers.list_games(path, player, &Cancel::new());
    games.unwrap()
}

#[test]
fn a_players_games_are_read_from_their_side() {
    let (_folder, path) = database(&[
        "[White \"Ada\"]\n[Black \"Ben\"]\n[WhiteElo \"2100\"]\n[BlackElo \"1900\"]\n\
         [Date \"2024.05.06\"]\n[TimeControl \"180+2\"]\n[Result \"1-0\"]\n\n\
         1. e4 c5 2. Nf3 d6 3. d4 cxd4 4. Nxd4 Nf6 5. Nc3 a6 1-0",
        "[White \"Cleo\"]\n[Black \"Ada\"]\n[WhiteElo \"2000\"]\n[Result \"1/2-1/2\"]\n\n\
         1. d4 d5 2. c4 1/2-1/2",
        "[White \"Ben\"]\n[Black \"Cleo\"]\n\n1. e4 *",
        "[White \"Ada Lovelace\"]\n[Black \"Ben\"]\n\n1. c4 *",
        "[Black \"Ada\"]\n\n*",
    ]);
    let first = PlayerGame {
        white: true,
        outcome: Outcome::WhiteWins,
        rating: Some(2100),
        date: 20_240_506,
        speed: Some(Speed::Blitz),
        opening: Some("Sicilian Defense"),
    };
    let second = PlayerGame {
        white: false,
        outcome: Outcome::Draw,
        rating: None,
        date: 0,
        speed: None,
        opening: Some("Queen's Gambit"),
    };
    let third = PlayerGame {
        outcome: Outcome::Unknown,
        opening: None,
        ..second
    };
    assert_eq!(games_of(&path, "Ada"), [first, second, third]);
    assert_eq!(games_of(&path, "Nobody"), []);
}

#[test]
fn a_set_up_position_and_a_damaged_game_do_not_stop_the_reading() {
    let fen = "[FEN \"4k3/8/8/8/8/8/8/4K2R w K - 0 1\"]\n[SetUp \"1\"]\n";
    let (_folder, path) = database(&[
        &format!("[White \"Ada\"]\n{fen}\n1. O-O *"),
        "[White \"Ada\"]\n[Black \"Ben\"]\n\n1. e4 e6 2. d4 d5 *",
    ]);
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch("UPDATE games SET moves = moves || '\\xFA'::BLOB WHERE id = 2;")
        .unwrap();
    connection.close().unwrap();
    let openings: Vec<_> = games_of(&path, "Ada")
        .into_iter()
        .map(|game| game.opening)
        .collect();
    assert_eq!(openings, [None, Some("French Defense")]);
}

#[test]
fn a_cancelled_reading_and_a_missing_file_give_no_games() {
    let (folder, path) = database(&["[White \"Ada\"]\n\n1. e4 *"]);
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        DuckDbPlayers.list_games(&path, "Ada", &cancel),
        Err(SummarizePlayerError::Cancelled)
    );
    let missing = folder.path().join("missing.duckdb");
    assert!(matches!(
        DuckDbPlayers.list_games(&missing, "Ada", &Cancel::new()),
        Err(SummarizePlayerError::Failed(_))
    ));
}
