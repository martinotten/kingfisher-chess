//! Asks the real servers, because only they show when an answer changed its form.
//!
//! Not part of the normal run: `cargo test -p kingfisher-desktop --test live_servers -- --ignored`.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "live checks stop at the first unexpected answer"
)]

use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use kingfisher_app::allow_network::NetworkPermission;
use kingfisher_app::check_update::{Repository, UpdateChannel, UpdateChecker, UpdateOutcome};
use kingfisher_app::connect_account::{
    AccountError, DownloadCursor, DownloadOptions, GameFilter, PgnSink, Provider,
};
use kingfisher_app::explore_online::{Explorer, OnlineFilter, OnlineQuery, OnlineSource};
use kingfisher_app::find_fide_player::FideList;
use kingfisher_app::import_puzzles::{
    ImportAction, ImportPuzzlesFlow, ImportRequest, ImportSummary, ImportUpdate, PuzzleSource,
};
use kingfisher_app::install_engine::{EngineCatalogue, EngineTarget};
use kingfisher_app::paste_game::{GameFetcher, Pasted, read_pasted};
use kingfisher_app::probe_tablebase::{Outcome, Tablebase};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_desktop::connect_servers::Servers;
use kingfisher_desktop::start_analysis::LocalDownloads;
use kingfisher_duckdb::import_puzzles::DuckDbPuzzleImporter;
use kingfisher_ui::open_window::DownloadEngines as _;
use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess};
use tempfile::tempdir;
use tokio::runtime::Runtime;

fn connect() -> (Runtime, Servers) {
    let runtime = Runtime::new().unwrap();
    let servers = Servers::connect(&NetworkPermission::new(true), runtime.handle());
    (runtime, servers)
}

/// Keeps the games a server sends.
#[derive(Default)]
struct Kept(Mutex<Vec<u8>>);

impl PgnSink for Kept {
    fn write(&self, chunk: &[u8]) -> Result<(), AccountError> {
        self.0.lock().unwrap().extend_from_slice(chunk);
        Ok(())
    }

    fn checkpoint(&self, _: DownloadCursor) -> Result<(), AccountError> {
        Ok(())
    }
}

#[test]
#[ignore = "asks real servers"]
fn the_puzzle_list_of_lichess_can_be_read() {
    let (runtime, servers) = connect();
    let folder = tempdir().unwrap();
    let importer = Arc::new(DuckDbPuzzleImporter::new());
    let mut flow = ImportPuzzlesFlow::new(importer, servers.puzzles);
    let request = ImportRequest {
        source: PuzzleSource::Lichess,
        target: folder.path().join("puzzles.duckdb"),
    };
    flow.apply(ImportAction::Start(request.clone()), Duration::ZERO);
    let mut updates = flow.begin_job(runtime.handle(), 1, request).unwrap();
    let summary: ImportSummary = runtime.block_on(async {
        loop {
            if let Some(ImportUpdate::Finished(result)) = updates.next().await {
                return result.unwrap();
            }
        }
    });
    println!("{summary:?}");
    assert!(summary.puzzles > 6_000_000);
    assert!(summary.invalid_lines * 1000 < summary.puzzles);
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
}

#[test]
#[ignore = "asks real servers"]
fn the_engine_catalogue_offers_engines_for_every_system() {
    let (runtime, servers) = connect();
    let catalogue = EngineCatalogue::new(servers.engines);
    for system in ["macos", "windows", "linux"] {
        let target = EngineTarget::new(system, false).unwrap();
        let entries = runtime.block_on(catalogue.list(&target, &Cancel::new()));
        let entries = entries.unwrap();
        println!(
            "{system}: {:?}",
            entries
                .iter()
                .map(|e| (&e.name, &e.version))
                .collect::<Vec<_>>()
        );
        assert!(!entries.is_empty(), "{system}");
    }
}

#[test]
#[ignore = "asks real servers"]
fn a_listed_engine_can_be_unpacked() {
    let (runtime, servers) = connect();
    let folder = tempdir().unwrap();
    let catalogue = EngineCatalogue::new(servers.engines);
    let handle = runtime.handle().clone();
    let downloads = LocalDownloads::new(handle, catalogue, folder.path().to_path_buf());
    let target = EngineTarget::current();
    // The catalogue also lists engines whose own servers dropped them.
    let mut entries = downloads.list_catalogue(&target, Cancel::new()).unwrap();
    entries.retain(|entry| entry.name == "Stockfish");
    assert!(!entries.is_empty());
    for entry in entries {
        let engine = downloads.download_engine(&entry, Arc::new(|_| {}), Cancel::new());
        println!("{} {}: {engine:?}", entry.name, entry.version);
        assert!(engine.unwrap().binary.is_file());
    }
}

#[test]
#[ignore = "asks real servers"]
fn the_explorer_and_the_tablebase_answer() {
    let (runtime, servers) = connect();
    let explorer = Explorer::new(servers.explorer);
    let query = OnlineQuery {
        source: OnlineSource::Masters,
        position: Chess::default(),
        filter: OnlineFilter::default(),
    };
    let cancel = Cancel::new();
    let answer = runtime
        .block_on(explorer.explore(&query, None, &cancel))
        .unwrap();
    assert!(answer.moves.len() > 5 && answer.total() > 1_000_000);
    let game = answer.games.first().expect("a notable game");
    let game = explorer.game(OnlineSource::Masters, &game.id, &cancel);
    runtime.block_on(game).unwrap();

    let endgame: Fen = "4k3/8/8/8/8/8/8/4K2Q w - - 0 1".parse().unwrap();
    let endgame: Chess = endgame.into_position(CastlingMode::Standard).unwrap();
    let tablebase = Tablebase::new(servers.tablebase);
    let probe = runtime
        .block_on(tablebase.probe(&endgame, &cancel))
        .unwrap();
    assert_eq!(probe.outcome(), Outcome::Win);
    assert!(probe.moves.len() > 20);
}

#[test]
#[ignore = "asks real servers"]
fn the_rating_list_knows_the_best() {
    let (runtime, servers) = connect();
    let list = FideList::new(servers.fide);
    let cancel = Cancel::new();
    for (name, id) in [("Carlsen,M", 1_503_014), ("Kasparov, Gary", 4_100_018)] {
        let found = runtime.block_on(list.find(name, &cancel)).unwrap();
        let player = found.iter().find(|player| player.id == id);
        assert!(
            player.is_some_and(|it| it.standard > Some(2500)),
            "{found:?}"
        );
    }
}

/// Opens the game behind the first link to `server` in `pgn`.
fn open_first_link(runtime: &Runtime, fetcher: &GameFetcher, pgn: &str, server: &str) {
    let start = pgn.find(server).expect("games name their address");
    let (_, rest) = pgn.split_at(start);
    let link = rest.split('"').next().unwrap();
    let Ok(Pasted::Link(link)) = read_pasted(link) else {
        panic!("{link} is no link");
    };
    let game = runtime.block_on(fetcher.fetch(&link, &Cancel::new()));
    assert!(game.is_ok(), "{link:?}: {:?}", game.err());
}

#[test]
#[ignore = "asks real servers"]
fn profiles_games_and_links_of_both_servers_arrive() {
    let (runtime, servers) = connect();
    let fetcher = GameFetcher::new(servers.games);
    let recent = SystemTime::now() - Duration::from_secs(7 * 86_400);
    let recent = recent.duration_since(UNIX_EPOCH).unwrap().as_millis();
    let recent = DownloadCursor::new(u64::try_from(recent).unwrap());
    for (provider, name, address) in [
        (Provider::Lichess, "german11", "https://lichess.org/"),
        (Provider::ChessCom, "hikaru", "https://www.chess.com/game/"),
    ] {
        let cancel = Cancel::new();
        let session = servers.accounts.look_up(provider, name, &cancel);
        let session = runtime.block_on(session).unwrap();
        println!("{:?}", session.profile());
        let kept = Arc::new(Kept::default());
        let options = DownloadOptions {
            since: Some(recent.clone()),
            sink: kept.clone(),
            cancel: &cancel,
            filter: GameFilter::default(),
        };
        let report = runtime.block_on(servers.accounts.download_games(&session, options));
        let report = report.unwrap();
        println!("{report:?}");
        let text = String::from_utf8(kept.0.lock().unwrap().clone()).unwrap();
        assert!(report.games > 0);
        assert_eq!(text.matches("[White ").count(), report.games);
        open_first_link(&runtime, &fetcher, &text, address);
    }
}

#[test]
#[ignore = "asks real servers"]
fn github_answers_the_question_for_updates() {
    let (runtime, servers) = connect();
    let checker = UpdateChecker::new(servers.releases, Repository::kingfisher());
    let cancel = Cancel::new();
    let answer = checker.check(UpdateChannel::Stable, "0.1.0", &cancel);
    let answer: UpdateOutcome = runtime.block_on(answer).unwrap();
    println!("{answer:?}");
}
