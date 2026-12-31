//! Integration tests for the UCI engine adapter.
#![allow(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "integration tests drive Tokio runtimes and fail fast on broken fixtures"
)]

use std::path::PathBuf;
#[cfg(unix)]
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kingfisher_app::run_engine::{
    BestMove, EngineBinary, EngineError, EngineLauncher, EngineLog, EngineLogDirection,
    EngineSession, LineSink, MultiPv, OptionValue, ScoreBound, SearchEnd, SearchLimit, SearchLine,
    SearchRequest,
};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_domain::position_score::Score;
use kingfisher_engine::run_engine::{EngineTimeouts, UciEngineLauncher};
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Move, Position};

fn scripted(script: &str) -> EngineBinary {
    EngineBinary {
        path: PathBuf::from(env!("CARGO_BIN_EXE_scripted_engine")),
        arguments: vec![script.to_string()],
    }
}

fn launcher_full(handshake: u64, ready: u64, stop: u64, close: u64) -> UciEngineLauncher {
    UciEngineLauncher::with_timeouts(EngineTimeouts {
        handshake: Duration::from_millis(handshake),
        ready: Duration::from_millis(ready),
        stop: Duration::from_millis(stop),
        close: Duration::from_millis(close),
    })
}

fn launcher_ms(handshake: u64, stop: u64, close: u64) -> UciEngineLauncher {
    launcher_full(handshake, handshake, stop, close)
}

fn launcher() -> UciEngineLauncher {
    launcher_ms(2000, 200, 200)
}

async fn open_with(script: &str, launcher: UciEngineLauncher) -> Box<dyn EngineSession> {
    launcher
        .launch(scripted(script), Cancel::new())
        .await
        .expect("engine should launch")
}

async fn open(script: &str) -> Box<dyn EngineSession> {
    open_with(script, launcher()).await
}

async fn launch_error_with(binary: EngineBinary, launcher: UciEngineLauncher) -> EngineError {
    launcher
        .launch(binary, Cancel::new())
        .await
        .err()
        .expect("launch should fail")
}

fn sent_lines(log: &EngineLog) -> Vec<String> {
    log.entries()
        .into_iter()
        .filter(|entry| entry.direction == EngineLogDirection::Sent)
        .map(|entry| entry.text)
        .collect()
}

fn has_line(log: &EngineLog, direction: EngineLogDirection, text: &str) -> bool {
    log.entries()
        .iter()
        .any(|entry| entry.direction == direction && entry.text == text)
}

async fn wait_for_log(log: &EngineLog, direction: EngineLogDirection, text: &str) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(2);
    while !has_line(log, direction, text) {
        assert!(tokio::time::Instant::now() < deadline, "log missing {text}");
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

fn move_on(position: &Chess, uci: &str) -> Move {
    let parsed = UciMove::from_ascii(uci.as_bytes()).expect("uci");
    parsed.to_move(position).expect("legal move")
}

fn request(limit: SearchLimit) -> SearchRequest {
    SearchRequest {
        position: Chess::default(),
        moves: Vec::new(),
        searchmoves: Vec::new(),
        multipv: MultiPv::default(),
        limit,
    }
}

fn request_from(position: Chess, moves: Vec<Move>, multipv: MultiPv) -> SearchRequest {
    SearchRequest {
        position,
        moves,
        searchmoves: Vec::new(),
        multipv,
        limit: SearchLimit::Infinite,
    }
}

fn collecting_sink() -> (LineSink, std::sync::mpsc::Receiver<SearchLine>) {
    let (sender, receiver) = std::sync::mpsc::channel();
    let sink = LineSink::new(move |line| {
        drop(sender.send(line));
    });
    (sink, receiver)
}

fn channel_sink() -> (LineSink, tokio::sync::mpsc::UnboundedReceiver<SearchLine>) {
    let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
    let sink = LineSink::new(move |line| {
        drop(sender.send(line));
    });
    (sink, receiver)
}

async fn search_collect(
    session: &mut Box<dyn EngineSession>,
    request: SearchRequest,
) -> (Result<SearchEnd, EngineError>, Vec<SearchLine>) {
    let (sink, receiver) = collecting_sink();
    let result = session.search(request, Cancel::new(), sink).await;
    (result, receiver.try_iter().collect())
}

fn log_pid(log: &EngineLog, marker: &str) -> u32 {
    log.entries()
        .iter()
        .find_map(|entry| {
            entry
                .text
                .strip_prefix(marker)
                .and_then(|rest| rest.trim().parse::<u32>().ok())
        })
        .expect("pid line in log")
}

#[cfg(unix)]
fn process_alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn process_alive(_pid: u32) -> bool {
    false
}

async fn await_dead(pid: u32) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(3);
    while process_alive(pid) {
        assert!(
            tokio::time::Instant::now() < deadline,
            "process {pid} survived"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn launch_handshake_collects_description_and_options() {
    let script = "uci=>send:id name Scripted Engine|send:id author Tester|send:option name Threads type spin default 1 min 1 max 8|send:option name OwnBook type check default true|send:option name Style type combo default Solid var Solid var Fast|send:option name Path type string default /a b|send:option name Clear Hash type button|send:uciok\nisready=>send:readyok\nquit=>exit:0";
    let session = UciEngineLauncher::new()
        .launch(scripted(script), Cancel::new())
        .await
        .expect("launch");
    let description = session.description();
    assert_eq!(description.name, "Scripted Engine");
    assert_eq!(description.author, "Tester");
    let names: Vec<&str> = description.options.iter().map(|o| o.name()).collect();
    assert_eq!(names, ["Threads", "OwnBook", "Style", "Path", "Clear Hash"]);
    let log = session.log();
    assert_eq!(sent_lines(&log), ["uci", "isready"]);
    assert!(has_line(&log, EngineLogDirection::Received, "uciok"));
    assert!(has_line(&log, EngineLogDirection::Received, "readyok"));
    session.close().await;
    assert!(has_line(&log, EngineLogDirection::Sent, "quit"));
}

#[tokio::test]
async fn launch_maps_missing_and_non_executable_binaries() {
    let error = launch_error_with(
        EngineBinary::new("/nonexistent/kingfisher-engine"),
        launcher(),
    )
    .await;
    assert!(matches!(error, EngineError::NotFound(_)));
    #[cfg(unix)]
    {
        let directory = tempfile::tempdir().expect("tempdir");
        let error = launch_error_with(EngineBinary::new(directory.path()), launcher()).await;
        assert!(matches!(error, EngineError::NotExecutable(_)));
        let file = tempfile::NamedTempFile::new().expect("tempfile");
        let error = launch_error_with(EngineBinary::new(file.path()), launcher()).await;
        assert!(matches!(error, EngineError::NotExecutable(_)));
    }
}

#[tokio::test]
async fn handshake_times_out_on_a_silent_program() {
    let started = Instant::now();
    let error = launch_error_with(scripted("uci=>"), launcher_ms(50, 50, 50)).await;
    assert_eq!(error, EngineError::Silent);
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn handshake_reports_programs_that_exit_or_close_before_uciok() {
    let error = launch_error_with(scripted("@startup=>exit:0"), launcher()).await;
    assert_eq!(error, EngineError::NotAnEngine);
    let error = launch_error_with(scripted("uci=>exit:0"), launcher()).await;
    assert_eq!(error, EngineError::NotAnEngine);
}

#[tokio::test]
async fn handshake_reports_closed_stdout_after_uciok_and_silent_readyok() {
    let closed = launch_error_with(scripted("uci=>send:uciok\nisready=>exit:0"), launcher()).await;
    assert_eq!(closed, EngineError::NotAnEngine);
    let silent = launch_error_with(scripted("uci=>send:uciok"), launcher_ms(50, 50, 50)).await;
    assert_eq!(silent, EngineError::Silent);
}

#[tokio::test]
async fn handshake_rejects_oversized_readyok_line() {
    let huge = "x".repeat(70_000);
    let script = format!("uci=>send:uciok\nisready=>raw:{huge}");
    let error = launch_error_with(scripted(&script), launcher()).await;
    assert_eq!(error, EngineError::NotAnEngine);
}

#[tokio::test]
async fn handshake_rejects_endless_garbage_without_newline() {
    let started = Instant::now();
    let error = launch_error_with(scripted("@startup=>forever:x"), launcher_ms(5000, 50, 50)).await;
    assert_eq!(error, EngineError::NotAnEngine);
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[tokio::test]
async fn handshake_times_out_on_endless_garbage_lines_in_bounded_memory() {
    let started = Instant::now();
    let error = launch_error_with(
        scripted("@startup=>forever:junk\\n"),
        launcher_ms(50, 50, 50),
    )
    .await;
    assert_eq!(error, EngineError::Silent);
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[cfg(unix)]
#[tokio::test]
async fn handshake_reports_not_an_engine_when_stdout_is_closed() {
    let binary = EngineBinary {
        path: PathBuf::from("/bin/sh"),
        arguments: vec![
            "-c".into(),
            "exec 1>&-; exec \"$1\" \"$2\"".into(),
            "sh".into(),
            env!("CARGO_BIN_EXE_scripted_engine").into(),
            "uci=>".into(),
        ],
    };
    let started = Instant::now();
    let error = launch_error_with(binary, launcher_ms(2000, 50, 50)).await;
    assert_eq!(error, EngineError::NotAnEngine);
    assert!(started.elapsed() < Duration::from_secs(1));
}

fn thread_hash_options() -> [OptionValue; 2] {
    [
        OptionValue::Spin {
            name: "Threads".into(),
            value: 4,
        },
        OptionValue::Spin {
            name: "Hash".into(),
            value: 16,
        },
    ]
}

#[tokio::test]
async fn configure_sends_valid_options_and_skips_unknown_ones() {
    let script = "uci=>send:option name Threads type spin default 1 min 1 max 8|send:option name Hash type spin default 16 min 1 max 32|send:option name Path type string default|send:option name Clear Hash type button|send:uciok\nisready=>send:readyok\nquit=>exit:0";
    let mut session = open(script).await;
    let mut options: Vec<OptionValue> = thread_hash_options().to_vec();
    options.push(OptionValue::String {
        name: "Path".into(),
        value: "a b".into(),
    });
    options.push(OptionValue::Button {
        name: "Clear Hash".into(),
    });
    options.push(OptionValue::Spin {
        name: "Unknown".into(),
        value: 3,
    });
    session.configure(&options).await.expect("configure");
    let log = session.log();
    let sent = sent_lines(&log);
    assert!(sent.contains(&"setoption name Threads value 4".into()));
    assert!(sent.contains(&"setoption name Clear Hash".into()));
    assert!(!sent.iter().any(|line| line.contains("Unknown")));
    session.close().await;
}

#[tokio::test]
async fn configure_rejects_bad_options_before_sending_anything() {
    let script = "uci=>send:option name Threads type spin default 1 min 1 max 8|send:option name Hash type spin default 16 min 1 max 32|send:option name Path type string default|send:uciok\nisready=>send:readyok\nquit=>exit:0";
    let mut session = open(script).await;
    let log = session.log();
    let valid = thread_hash_options();
    session.configure(&valid).await.expect("configure");
    let before = sent_lines(&log).len();
    let invalid = [
        OptionValue::Spin {
            name: "Threads".into(),
            value: 8,
        },
        OptionValue::Spin {
            name: "Hash".into(),
            value: 99,
        },
    ];
    let error = session.configure(&invalid).await.expect_err("rejected");
    assert_eq!(
        error,
        EngineError::RejectedOption {
            name: "Hash".into(),
            reason: kingfisher_app::run_engine::OptionRejection::OutOfRange,
        }
    );
    assert_eq!(sent_lines(&log).len(), before);
    let injected = [OptionValue::String {
        name: "Path".into(),
        value: "x\nsetoption name Hash value 1".into(),
    }];
    let error = session.configure(&injected).await.expect_err("rejected");
    assert_eq!(
        error,
        EngineError::RejectedOption {
            name: "Path".into(),
            reason: kingfisher_app::run_engine::OptionRejection::InvalidText,
        }
    );
    assert!(
        !sent_lines(&log)
            .iter()
            .any(|line| line == "setoption name Hash value 1")
    );
    session.close().await;
}

#[tokio::test]
async fn configure_reports_closed_engine_and_silent_readyok() {
    let script = "uci=>send:uciok\nisready#1=>send:readyok\nisready#2=>exit:0\nquit=>exit:0";
    let mut session = open(script).await;
    let error = session.configure(&[]).await.expect_err("closed");
    assert!(matches!(error, EngineError::Crashed { .. }));
    let script = "@startup=>raw:info string engine {pid}\\n|spawn_child|raw:info string child {child}\\n\nuci=>send:uciok\nisready#1=>send:readyok\nquit=>exit:0";
    let mut session = open_with(script, launcher_ms(50, 50, 50)).await;
    let log = session.log();
    let engine_pid = log_pid(&log, "info string engine ");
    let child_pid = log_pid(&log, "info string child ");
    let started = Instant::now();
    let error = session.configure(&[]).await.expect_err("timeout");
    assert_eq!(error, EngineError::Silent);
    assert!(started.elapsed() < Duration::from_secs(1));
    await_dead(engine_pid).await;
    await_dead(child_pid).await;
    drop(session);
}

#[tokio::test]
async fn search_delivers_typed_white_perspective_lines_and_result() {
    let script = "uci=>send:uciok\nisready=>send:readyok\ngo#1=>send:info depth 1 score cp 35 pv e2e4 e7e5|send:info depth 2 seldepth 4 multipv 2 score cp 15 upperbound wdl 400 350 250 nodes 123 nps 456 hashfull 7 tbhits 2 time 10 pv d2d4 d7d5|send:info string ignored|send:bestmove e2e4 ponder e7e5\ngo#2=>send:info depth 3 score cp 35 wdl 400 350 250 pv e7e5 g1f3|send:bestmove 0000\nquit=>exit:0";
    let mut session = open(script).await;
    let (result, lines) = search_collect(&mut session, request(SearchLimit::Infinite)).await;
    let end = result.expect("search");
    assert_eq!(
        end.best_move,
        BestMove::Move(move_on(&Chess::default(), "e2e4"))
    );
    let after_e4 = Chess::default()
        .play(move_on(&Chess::default(), "e2e4"))
        .expect("e4");
    assert_eq!(end.ponder, Some(move_on(&after_e4, "e7e5")));
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].multipv, MultiPv::default());
    assert_eq!(lines[0].score, Score::Centipawns(35));
    assert_eq!(lines[0].pv.len(), 2);
    let second = &lines[1];
    assert_eq!(second.multipv, MultiPv::new(2).unwrap());
    assert_eq!(second.bound, ScoreBound::Upper);
    assert_eq!(second.nodes, 123);
    assert_eq!(second.nps, 456);
    assert_eq!(second.hashfull, 7);
    assert_eq!(second.tbhits, 2);
    assert_eq!(second.time, Duration::from_millis(10));
    assert_eq!(second.wdl.map(|w| w.win), Some(400));
    let e4 = move_on(&Chess::default(), "e2e4");
    let (result, lines) = search_collect(
        &mut session,
        request_from(Chess::default(), vec![e4], MultiPv::default()),
    )
    .await;
    assert_eq!(result.unwrap().best_move, BestMove::None);
    assert_eq!(lines[0].score, Score::Centipawns(-35));
    assert_eq!(lines[0].wdl.map(|w| (w.win, w.loss)), Some((250, 400)));
    assert_eq!(lines[0].pv.len(), 2);
    let log = session.log();
    assert!(
        sent_lines(&log)
            .iter()
            .any(|line| line.ends_with("moves e2e4"))
    );
    session.close().await;
}

#[tokio::test]
async fn search_sends_limit_before_searchmoves_restriction() {
    let script = "uci=>send:uciok\nisready=>send:readyok\ngo=>send:info depth 1 score cp 5 pv e2e4|send:bestmove e2e4\nquit=>exit:0";
    let mut session = open(script).await;
    let e4 = move_on(&Chess::default(), "e2e4");
    let mut req = request(SearchLimit::Depth(12));
    req.searchmoves = vec![e4];
    let (result, lines) =
        tokio::time::timeout(Duration::from_secs(1), search_collect(&mut session, req))
            .await
            .expect("search with a limited searchmoves request must finish");
    assert_eq!(result.expect("search").best_move, BestMove::Move(e4));
    assert_eq!(lines.len(), 1);
    let sent = sent_lines(&session.log());
    assert!(
        sent.iter()
            .any(|line| line == "go depth 12 searchmoves e2e4")
    );
    session.close().await;
}

#[tokio::test]
async fn unlimited_searchmoves_waits_for_stop() {
    let script = "uci=>send:uciok\nisready=>send:readyok\ngo=>send:info depth 1 score cp 5 pv e2e4|send:bestmove e2e4\nstop=>send:bestmove d2d4\nquit=>exit:0";
    let mut session = open(script).await;
    let log = session.log();
    let e4 = move_on(&Chess::default(), "e2e4");
    let mut req = request(SearchLimit::Infinite);
    req.searchmoves = vec![e4];
    let cancel = Cancel::new();
    let (sink, _receiver) = channel_sink();
    let mut future = Box::pin(session.search(req, cancel.clone(), sink));
    let mut saw_go = false;
    for _ in 0..5000 {
        tokio::select! {
            biased;
            result = &mut future => panic!("search returned before stop: {result:?}"),
            _ = tokio::time::sleep(Duration::from_millis(1)) => {}
        }
        if has_line(
            &log,
            EngineLogDirection::Sent,
            "go infinite searchmoves e2e4",
        ) {
            saw_go = true;
            break;
        }
    }
    assert!(saw_go);
    cancel.cancel();
    let end = future.await.expect("cancelled search");
    assert_eq!(
        end.best_move,
        BestMove::Move(move_on(&Chess::default(), "d2d4"))
    );
    assert!(has_line(&log, EngineLogDirection::Sent, "stop"));
    assert!(!has_line(
        &log,
        EngineLogDirection::Received,
        "bestmove e2e4"
    ));
    session.close().await;
}

#[tokio::test]
async fn scripted_engine_exits_on_quit_without_quit_directive() {
    use std::io::Write;
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_scripted_engine"))
        .arg("uci=>send:uciok")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("spawn scripted engine");
    let mut stdin = child.stdin.take().expect("stdin");
    stdin.write_all(b"uci\nquit\n").expect("write commands");
    stdin.flush().expect("flush");
    let deadline = Instant::now() + Duration::from_secs(2);
    loop {
        if let Some(status) = child.try_wait().expect("wait status") {
            assert!(status.success());
            drop(stdin);
            return;
        }
        if Instant::now() >= deadline {
            drop(child.kill());
            drop(child.wait());
            drop(stdin);
            panic!("scripted engine did not exit on quit");
        }
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn search_uses_readyok_barrier_to_ignore_stale_search_lines() {
    let script = "uci=>send:uciok\nisready=>send:info depth 9 score cp 999 pv d2d4|send:bestmove d2d4|send:readyok\ngo=>send:info depth 1 score cp 10 pv e2e4|send:bestmove e2e4\nquit=>exit:0";
    let mut session = open(script).await;
    let (result, lines) = search_collect(&mut session, request(SearchLimit::Infinite)).await;
    let end = result.expect("search");
    assert_eq!(
        end.best_move,
        BestMove::Move(move_on(&Chess::default(), "e2e4"))
    );
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0].score, Score::Centipawns(10));
    let log = session.log();
    assert!(
        log.entries()
            .iter()
            .any(|entry| entry.direction == EngineLogDirection::Received
                && entry.text.contains("cp 999"))
    );
    session.close().await;
}

#[tokio::test]
async fn search_sets_only_offered_options_and_validates_multipv() {
    let script = "uci=>send:option name UCI_Chess960 type check default false|send:option name UCI_ShowWDL type check default false|send:option name MultiPV type spin default 1 min 1 max 2|send:uciok\nisready=>send:readyok\ngo=>send:info depth 1 score cp 5 pv e2e4|send:bestmove e2e4\nquit=>exit:0";
    let mut session = open(script).await;
    let fen =
        Fen::from_ascii(b"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").expect("fen");
    let chess960 = fen
        .into_position::<Chess>(CastlingMode::Chess960)
        .expect("chess960");
    let req = request_from(chess960, Vec::new(), MultiPv::new(2).unwrap());
    let (result, _) = search_collect(&mut session, req).await;
    result.expect("search");
    let log = session.log();
    let sent = sent_lines(&log);
    let index = sent
        .iter()
        .position(|line| line == "setoption name UCI_Chess960 value true")
        .expect("chess960 option");
    assert_eq!(sent[index + 1], "setoption name UCI_ShowWDL value true");
    assert_eq!(sent[index + 2], "setoption name MultiPV value 2");
    let before = sent.len();
    let too_many = request_from(Chess::default(), Vec::new(), MultiPv::new(3).unwrap());
    let error = session
        .search(too_many, Cancel::new(), collecting_sink().0)
        .await
        .expect_err("multipv limit");
    assert_eq!(
        error,
        EngineError::RejectedOption {
            name: "MultiPV".into(),
            reason: kingfisher_app::run_engine::OptionRejection::OutOfRange,
        }
    );
    assert_eq!(sent_lines(&log).len(), before);
    let (result, _) = search_collect(&mut session, request(SearchLimit::Infinite)).await;
    result.expect("standard search");
    assert!(sent_lines(&log).contains(&"setoption name UCI_Chess960 value false".into()));
    session.close().await;
}

#[tokio::test]
async fn search_without_offered_options_sends_no_setoption() {
    let script = "uci=>send:uciok\nisready=>send:readyok\ngo=>send:info depth 1 score cp 5 pv e2e4|send:bestmove e2e4\nquit=>exit:0";
    let mut session = open(script).await;
    let fen =
        Fen::from_ascii(b"rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1").expect("fen");
    let chess960 = fen
        .into_position::<Chess>(CastlingMode::Chess960)
        .expect("chess960");
    let req = request_from(chess960, Vec::new(), MultiPv::new(2).unwrap());
    search_collect(&mut session, req).await.0.expect("search");
    let log = session.log();
    assert!(
        !sent_lines(&log)
            .iter()
            .any(|line| line.starts_with("setoption"))
    );
    session.close().await;
}

#[tokio::test]
async fn search_rejects_illegal_request_moves_without_sending_commands() {
    let script = "uci=>send:uciok\nisready=>send:readyok\nquit=>exit:0";
    let mut session = open(script).await;
    let e4 = move_on(&Chess::default(), "e2e4");
    let illegal = Move::Normal {
        role: shakmaty::Role::Pawn,
        from: shakmaty::Square::D2,
        to: shakmaty::Square::D5,
        capture: None,
        promotion: None,
    };
    let error = session
        .search(
            request_from(Chess::default(), vec![e4, illegal], MultiPv::default()),
            Cancel::new(),
            collecting_sink().0,
        )
        .await
        .expect_err("illegal");
    assert_eq!(error, EngineError::InvalidRequest);
    let log = session.log();
    assert!(
        !sent_lines(&log)
            .iter()
            .any(|line| line.starts_with("position"))
    );
    session.close().await;
}

#[tokio::test]
async fn cancel_waits_for_bestmove_after_stop_and_session_can_search_again() {
    let script = "uci=>send:uciok\nisready=>send:readyok\ngo#1=>send:info depth 1 score cp 20 pv e2e4\nstop#1=>send:bestmove e2e4\ngo#2=>send:info depth 2 score cp 30 pv d2d4|send:bestmove d2d4\nquit=>exit:0";
    let mut session = open(script).await;
    let log = session.log();
    let cancel = Cancel::new();
    let (sink, mut receiver) = channel_sink();
    let mut future = Box::pin(session.search(request(SearchLimit::Infinite), cancel.clone(), sink));
    tokio::select! {
        line = receiver.recv() => assert!(line.is_some()),
        result = &mut future => panic!("finished early: {result:?}"),
    }
    cancel.cancel();
    let end = future.await.expect("cancelled search");
    assert_eq!(
        end.best_move,
        BestMove::Move(move_on(&Chess::default(), "e2e4"))
    );
    let (result, _) = search_collect(&mut session, request(SearchLimit::Infinite)).await;
    assert_eq!(
        result.expect("second").best_move,
        BestMove::Move(move_on(&Chess::default(), "d2d4"))
    );
    let sent = sent_lines(&log);
    assert!(sent.contains(&"stop".into()));
    assert_eq!(sent.iter().filter(|line| *line == "go infinite").count(), 2);
    session.close().await;
}

#[cfg(unix)]
#[tokio::test]
async fn stop_reporting_a_closed_stdin_ends_as_silent() {
    let shell = r#"while IFS= read -r line; do
case "$line" in
uci) printf 'id name Fake\nuciok\n' ;;
isready) printf 'readyok\n' ;;
go*) printf 'info depth 1 score cp 0 pv e2e4\n'; exec 0<&-; exec sleep 30 ;;
quit) exit 0 ;;
esac
done"#;
    let binary = EngineBinary {
        path: PathBuf::from("/bin/sh"),
        arguments: vec!["-c".into(), shell.into()],
    };
    let mut session = launcher()
        .launch(binary, Cancel::new())
        .await
        .expect("launch");
    let cancel = Cancel::new();
    let (sink, mut receiver) = channel_sink();
    let mut future = Box::pin(session.search(request(SearchLimit::Infinite), cancel.clone(), sink));
    tokio::select! {
        line = receiver.recv() => assert!(line.is_some()),
        result = &mut future => panic!("finished early: {result:?}"),
    }
    cancel.cancel();
    assert_eq!(future.await, Err(EngineError::Silent));
    drop(session);
}

#[tokio::test]
async fn lost_bestmove_after_stop_kills_the_whole_process_tree() {
    let script = "@startup=>raw:info string engine {pid}\\n|spawn_child|raw:info string child {child}\\n\nuci=>send:uciok\nisready=>send:readyok\ngo=>send:info depth 1 score cp 0 pv e2e4\nstop=>stderr:ignoring stop\nquit=>exit:0";
    let mut session = open_with(script, launcher_ms(2000, 50, 50)).await;
    let log = session.log();
    let engine_pid = log_pid(&log, "info string engine ");
    let child_pid = log_pid(&log, "info string child ");
    let cancel = Cancel::new();
    let (sink, mut receiver) = channel_sink();
    let mut future = Box::pin(session.search(request(SearchLimit::Infinite), cancel.clone(), sink));
    tokio::select! {
        line = receiver.recv() => assert!(line.is_some()),
        result = &mut future => panic!("finished early: {result:?}"),
    }
    cancel.cancel();
    let result = future.await;
    assert_eq!(result, Err(EngineError::Silent));
    await_dead(engine_pid).await;
    await_dead(child_pid).await;
    drop(session);
}

#[tokio::test]
async fn lost_bestmove_when_engine_exits_after_stop_is_silent() {
    let script = "uci=>send:uciok\nisready=>send:readyok\ngo=>send:info depth 1 score cp 0 pv e2e4\nstop=>exit:3\nquit=>exit:0";
    let mut session = open_with(script, launcher_ms(2000, 50, 50)).await;
    let cancel = Cancel::new();
    let (sink, mut receiver) = channel_sink();
    let mut future = Box::pin(session.search(request(SearchLimit::Infinite), cancel.clone(), sink));
    tokio::select! {
        line = receiver.recv() => assert!(line.is_some()),
        result = &mut future => panic!("finished early: {result:?}"),
    }
    cancel.cancel();
    assert_eq!(future.await, Err(EngineError::Silent));
    drop(session);
}

#[tokio::test]
async fn dropping_a_search_future_kills_the_process_tree() {
    let script = "@startup=>raw:info string engine {pid}\\n|spawn_child|raw:info string child {child}\\n\nuci=>send:uciok\nisready=>send:readyok\ngo=>send:info depth 1 score cp 0 pv e2e4\nquit=>exit:0";
    let mut session = open(script).await;
    let log = session.log();
    let engine_pid = log_pid(&log, "info string engine ");
    let child_pid = log_pid(&log, "info string child ");
    let (sink, mut receiver) = channel_sink();
    {
        let mut future =
            Box::pin(session.search(request(SearchLimit::Infinite), Cancel::new(), sink));
        tokio::select! {
            line = receiver.recv() => assert!(line.is_some()),
            result = &mut future => panic!("finished early: {result:?}"),
        }
        drop(future);
    }
    await_dead(engine_pid).await;
    await_dead(child_pid).await;
    drop(session);
}

#[tokio::test]
async fn dropping_a_session_kills_the_process_tree() {
    let script = "@startup=>raw:info string engine {pid}\\n|spawn_child|raw:info string child {child}\\n\nuci=>send:uciok\nisready=>send:readyok\nquit=>exit:0";
    let session = open(script).await;
    let log = session.log();
    let engine_pid = log_pid(&log, "info string engine ");
    let child_pid = log_pid(&log, "info string child ");
    drop(session);
    await_dead(engine_pid).await;
    await_dead(child_pid).await;
}

#[tokio::test]
async fn close_kills_an_engine_that_ignores_quit_within_the_timeout() {
    let script = "@startup=>raw:info string engine {pid}\\n|spawn_child|raw:info string child {child}\\n\nuci=>send:uciok\nisready=>send:readyok\nquit=>sleep";
    let session = open_with(script, launcher_ms(2000, 200, 50)).await;
    let log = session.log();
    let engine_pid = log_pid(&log, "info string engine ");
    let child_pid = log_pid(&log, "info string child ");
    let started = Instant::now();
    session.close().await;
    assert!(started.elapsed() < Duration::from_secs(1));
    assert!(has_line(&log, EngineLogDirection::Sent, "quit"));
    await_dead(engine_pid).await;
    await_dead(child_pid).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn slow_line_consumer_neither_blocks_the_engine_nor_sees_old_lines() {
    let script = "uci=>send:uciok\nisready=>send:readyok\ngo=>repeat:200:info depth 1 score cp 1 pv e2e4\\n|send:info depth 9 score cp 99 pv d2d4|send:info depth 5 multipv 2 score cp 20 pv c2c4|send:bestmove d2d4\nquit=>exit:0";
    let mut session = open(script).await;
    let received = Arc::new(Mutex::new(Vec::new()));
    let target = received.clone();
    let sink = LineSink::new(move |line| {
        std::thread::sleep(Duration::from_millis(30));
        target.lock().expect("lock").push(line);
    });
    let started = Instant::now();
    let end = session
        .search(request(SearchLimit::Infinite), Cancel::new(), sink)
        .await
        .expect("search");
    assert_eq!(
        end.best_move,
        BestMove::Move(move_on(&Chess::default(), "d2d4"))
    );
    assert!(started.elapsed() < Duration::from_secs(2));
    let lines = received.lock().expect("lock").clone();
    assert!(lines.len() <= 4, "{lines:?}");
    let first = lines
        .iter()
        .rev()
        .find(|line| line.multipv == MultiPv::default())
        .expect("rank 1");
    assert_eq!(first.depth, 9);
    assert_eq!(first.score, Score::Centipawns(99));
    let second = lines
        .iter()
        .rev()
        .find(|line| line.multipv == MultiPv::new(2).unwrap())
        .expect("rank 2");
    assert_eq!(second.depth, 5);
    session.close().await;
}

#[tokio::test]
async fn engine_log_is_bounded_and_stderr_is_drained() {
    let script = "uci=>send:uciok\nisready=>send:readyok\ngo=>repeat:250:info depth 1 score cp 1 pv e2e4\\n|stderr:warning line|send:bestmove e2e4\nquit=>exit:0";
    let mut session = open(script).await;
    let log = session.log();
    search_collect(&mut session, request(SearchLimit::Infinite))
        .await
        .0
        .expect("search");
    session.close().await;
    let entries = log.entries();
    assert_eq!(entries.len(), 200);
    assert!(!entries.iter().any(|entry| entry.text == "uci"));
    assert!(has_line(&log, EngineLogDirection::Stderr, "warning line"));
}

#[tokio::test]
async fn crash_reports_last_stderr_and_stdout_lines_and_marks_session_dead() {
    let script = "uci=>send:uciok\nisready=>send:readyok\ngo=>send:info depth 1 score cp 10 pv e2e4|stderr:boom one|stderr:boom two|exit:3\nquit=>exit:0";
    let mut session = open(script).await;
    let (result, _) = search_collect(&mut session, request(SearchLimit::Infinite)).await;
    let error = result.expect_err("crash");
    let EngineError::Crashed { stderr, stdout } = error else {
        panic!("not crashed: {error:?}");
    };
    assert_eq!(stderr, ["boom one", "boom two"]);
    assert!(stdout.iter().any(|line| line.contains("score cp 10")));
    let log = session.log();
    let sent_before = sent_lines(&log).len();
    let configure_error = session.configure(&[]).await.expect_err("dead");
    assert_eq!(sent_lines(&log).len(), sent_before);
    assert!(matches!(configure_error, EngineError::Crashed { .. }));
    let search_error = session
        .search(
            request(SearchLimit::Infinite),
            Cancel::new(),
            collecting_sink().0,
        )
        .await
        .expect_err("dead");
    assert!(matches!(search_error, EngineError::Crashed { .. }));
    session.close().await;
}

#[tokio::test]
async fn search_reports_silent_when_the_barrier_times_out() {
    let script = "uci=>send:uciok\nisready#1=>send:readyok\ngo=>send:bestmove e2e4\nquit=>exit:0";
    let mut session = open_with(script, launcher_ms(50, 50, 50)).await;
    let started = Instant::now();
    let error = session
        .search(
            request(SearchLimit::Infinite),
            Cancel::new(),
            collecting_sink().0,
        )
        .await
        .expect_err("barrier timeout");
    assert_eq!(error, EngineError::Silent);
    assert!(started.elapsed() < Duration::from_secs(1));
    drop(session);
}

#[tokio::test]
async fn launch_can_be_cancelled_before_the_handshake_reads() {
    let cancel = Cancel::new();
    cancel.cancel();
    let started = Instant::now();
    let error = launcher()
        .launch(scripted("uci=>send:uciok"), cancel)
        .await
        .err()
        .expect("cancelled launch");
    assert_eq!(error, EngineError::Cancelled);
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[cfg(unix)]
#[tokio::test]
async fn handshake_reports_not_an_engine_when_stdin_is_closed() {
    let binary = EngineBinary {
        path: PathBuf::from("/bin/sh"),
        arguments: vec![
            "-c".into(),
            "exec 0<&-; exec \"$1\" \"$2\"".into(),
            "sh".into(),
            env!("CARGO_BIN_EXE_scripted_engine").into(),
            "@closed=>sleep\nuci=>send:uciok".into(),
        ],
    };
    let started = Instant::now();
    let error = launch_error_with(binary, launcher_ms(2000, 50, 50)).await;
    assert_eq!(error, EngineError::NotAnEngine);
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn search_ignores_unknown_engine_lines() {
    let script = "uci=>send:uciok\nisready=>send:readyok\ngo=>send:unknown line|send:info depth 1 score cp 3 pv e2e4|send:bestmove e2e4\nquit=>exit:0";
    let mut session = open(script).await;
    let (result, lines) = search_collect(&mut session, request(SearchLimit::Infinite)).await;
    assert_eq!(
        result.expect("search").best_move,
        BestMove::Move(move_on(&Chess::default(), "e2e4"))
    );
    assert_eq!(lines.len(), 1);
    session.close().await;
}

#[tokio::test]
async fn flooding_output_after_stop_still_times_out_to_silent() {
    let script = "uci=>send:uciok\nisready=>send:readyok\ngo=>send:info depth 1 score cp 0 pv e2e4\nstop=>forever:info depth 2 score cp 0 pv e2e4\\n\nquit=>exit:0";
    let mut session = open_with(script, launcher_ms(2000, 50, 50)).await;
    let cancel = Cancel::new();
    let (sink, mut receiver) = channel_sink();
    let mut future = Box::pin(session.search(request(SearchLimit::Infinite), cancel.clone(), sink));
    tokio::select! {
        line = receiver.recv() => assert!(line.is_some()),
        result = &mut future => panic!("finished early: {result:?}"),
    }
    let started = Instant::now();
    cancel.cancel();
    assert_eq!(future.await, Err(EngineError::Silent));
    assert!(started.elapsed() < Duration::from_secs(1));
    drop(session);
}

#[tokio::test]
async fn launch_maps_a_missing_relative_binary_to_not_found() {
    let error = launch_error_with(EngineBinary::new("missing-kingfisher-engine"), launcher()).await;
    assert!(matches!(error, EngineError::NotFound(_)));
}

#[tokio::test]
async fn handshake_times_out_when_readyok_lines_never_stop() {
    let script = "uci=>send:uciok\nisready=>forever:info junk\\n";
    let started = Instant::now();
    let error = launch_error_with(scripted(script), launcher_ms(50, 50, 50)).await;
    assert_eq!(error, EngineError::Silent);
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn close_with_zero_timeout_aborts_stderr_drain_after_killing() {
    let script = "@startup=>raw:info string engine {pid}\\n\nuci=>send:uciok\nisready=>send:readyok\nquit=>sleep";
    let session = open_with(script, launcher_ms(2000, 50, 0)).await;
    let log = session.log();
    let engine_pid = log_pid(&log, "info string engine ");
    session.close().await;
    await_dead(engine_pid).await;
}

#[tokio::test]
async fn handshake_cancel_reacts_while_waiting_for_uciok() {
    let launcher = launcher_full(5000, 5000, 100, 100);
    let cancel = Cancel::new();
    let signal = cancel.clone();
    let task = tokio::spawn(async move { launcher.launch(scripted("uci=>"), cancel).await });
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    signal.cancel();
    let result = tokio::time::timeout(Duration::from_millis(500), task)
        .await
        .expect("prompt cancel")
        .expect("join");
    let error = result.err().expect("cancelled launch");
    assert_eq!(error, EngineError::Cancelled);
}

#[tokio::test]
async fn configure_uses_the_ready_timeout_not_the_handshake_timeout() {
    let script =
        "uci=>send:uciok\nisready#1=>send:readyok\nisready#2=>pause:100|send:readyok\nquit=>exit:0";
    let mut session = open_with(script, launcher_full(50, 500, 200, 100)).await;
    session.configure(&[]).await.expect("slow readyok");
    session.close().await;
}

#[tokio::test]
async fn search_barrier_uses_the_ready_timeout_not_the_handshake_timeout() {
    let script = "uci=>send:uciok\nisready#1=>send:readyok\nisready#2=>pause:100|send:readyok\ngo=>send:info depth 1 score cp 0 pv e2e4|send:bestmove e2e4\nquit=>exit:0";
    let mut session = open_with(script, launcher_full(50, 500, 200, 100)).await;
    let (result, lines) = search_collect(&mut session, request(SearchLimit::Infinite)).await;
    assert_eq!(
        result.expect("search").best_move,
        BestMove::Move(move_on(&Chess::default(), "e2e4"))
    );
    assert_eq!(lines.len(), 1);
    session.close().await;
}

#[tokio::test]
async fn cancel_during_search_barrier_waits_for_readyok_and_skips_go() {
    let script = "uci=>send:uciok\nisready#1=>send:readyok\nisready#2=>pause:20|send:readyok\nisready#3=>send:readyok\ngo=>send:info depth 1 score cp 0 pv e2e4|send:bestmove e2e4\nquit=>exit:0";
    let mut session = open_with(script, launcher_full(2000, 2000, 200, 200)).await;
    let cancel = Cancel::new();
    cancel.cancel();
    let log = session.log();
    let end = session
        .search(request(SearchLimit::Infinite), cancel, collecting_sink().0)
        .await
        .expect("cancelled barrier");
    assert_eq!(
        end,
        SearchEnd {
            best_move: BestMove::None,
            ponder: None,
        }
    );
    assert!(!sent_lines(&log).iter().any(|line| line == "go infinite"));
    let (result, _) = search_collect(&mut session, request(SearchLimit::Infinite)).await;
    assert_eq!(
        result.expect("second search").best_move,
        BestMove::Move(move_on(&Chess::default(), "e2e4"))
    );
    session.close().await;
}

#[tokio::test]
async fn cancel_after_barrier_started_still_returns_empty_search_after_readyok() {
    let script = "uci=>send:uciok\nisready#1=>send:readyok\nisready#2=>stderr:barrier|pause:100|send:readyok\ngo=>send:bestmove e2e4\nquit=>exit:0";
    let mut session = open_with(script, launcher_full(2000, 2000, 500, 200)).await;
    let log = session.log();
    let cancel = Cancel::new();
    let signal = cancel.clone();
    let task = tokio::spawn(async move {
        let result = session
            .search(request(SearchLimit::Infinite), cancel, collecting_sink().0)
            .await;
        (session, result)
    });
    wait_for_log(&log, EngineLogDirection::Stderr, "barrier").await;
    signal.cancel();
    let (session, result) = task.await.expect("join");
    assert_eq!(
        result.expect("cancelled barrier"),
        SearchEnd {
            best_move: BestMove::None,
            ponder: None,
        }
    );
    assert!(!sent_lines(&log).iter().any(|line| line == "go infinite"));
    session.close().await;
}

#[tokio::test]
async fn cancel_during_search_barrier_without_readyok_kills_to_silent() {
    let script = "@startup=>raw:info string engine {pid}\\n\nuci=>send:uciok\nisready#1=>send:readyok\nisready#2=>pause:5000|send:readyok\nquit=>exit:0";
    let mut session = open_with(script, launcher_full(2000, 5000, 50, 50)).await;
    let log = session.log();
    let engine_pid = log_pid(&log, "info string engine ");
    let cancel = Cancel::new();
    cancel.cancel();
    let started = Instant::now();
    let future = session.search(request(SearchLimit::Infinite), cancel, collecting_sink().0);
    let result = tokio::time::timeout(Duration::from_secs(1), future)
        .await
        .expect("bounded barrier cancel");
    assert_eq!(result, Err(EngineError::Silent));
    assert!(started.elapsed() < Duration::from_secs(1));
    await_dead(engine_pid).await;
    drop(session);
}

#[tokio::test]
async fn writes_have_a_stop_timeout_and_kill_a_stuck_engine() {
    let script = "@startup=>raw:info string engine {pid}\\n\nuci=>send:option name Path type string default|send:uciok\nisready=>send:readyok|sleep\nquit=>exit:0";
    let mut session = open_with(script, launcher_full(2000, 2000, 50, 50)).await;
    let log = session.log();
    let engine_pid = log_pid(&log, "info string engine ");
    let huge = "x".repeat(200_000);
    let options = [OptionValue::String {
        name: "Path".into(),
        value: huge,
    }];
    let result = tokio::time::timeout(Duration::from_secs(2), session.configure(&options))
        .await
        .expect("bounded write");
    assert_eq!(result, Err(EngineError::Silent));
    await_dead(engine_pid).await;
    drop(session);
}

#[tokio::test]
async fn cancel_safe_reading_keeps_a_partial_bestmove_line() {
    let script = "uci=>send:uciok\nisready=>send:readyok\ngo#1=>raw:bestm|pause:50|stderr:partial\nstop#1=>raw:ove e2e4\\n\ngo#2=>send:info depth 1 score cp 1 pv e2e4|send:bestmove e2e4\nquit=>exit:0";
    let mut session = open(script).await;
    let log = session.log();
    let cancel = Cancel::new();
    let signal = cancel.clone();
    let task = tokio::spawn(async move {
        let result = session
            .search(request(SearchLimit::Infinite), cancel, collecting_sink().0)
            .await;
        (session, result)
    });
    wait_for_log(&log, EngineLogDirection::Stderr, "partial").await;
    signal.cancel();
    let (mut session, result) = task.await.expect("join");
    assert_eq!(
        result.expect("partial line search").best_move,
        BestMove::Move(move_on(&Chess::default(), "e2e4"))
    );
    let (second, _) = search_collect(&mut session, request(SearchLimit::Infinite)).await;
    assert_eq!(
        second.expect("second search").best_move,
        BestMove::Move(move_on(&Chess::default(), "e2e4"))
    );
    session.close().await;
}

#[tokio::test]
async fn handshake_accepts_lines_up_to_the_64_kib_limit() {
    let long_name = "a".repeat(20_000);
    let script =
        format!("uci=>send:id name {long_name}|send:uciok\nisready=>send:readyok\nquit=>exit:0");
    let session = open(&script).await;
    assert_eq!(session.description().name.len(), long_name.len());
    session.close().await;
}
