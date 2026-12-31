//! A small UCI engine. The test program starts itself as this engine, so the journeys need no
//! engine on the machine and run the same on every system.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::Duration;

use kingfisher_app::run_engine::EngineBinary;
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Position};

/// Name the engine reports.
pub(crate) const ENGINE_NAME: &str = "Journey Engine";

/// This test program, started as the engine below.
pub(crate) fn engine_binary() -> EngineBinary {
    let path: PathBuf = std::env::current_exe().expect("path of this test program");
    let arguments = [
        "--ignored",
        "--exact",
        "play_uci_engine::acts_as_engine",
        "--nocapture",
    ];
    EngineBinary {
        path,
        arguments: arguments.map(str::to_owned).to_vec(),
    }
}

#[test]
#[ignore = "not a test: the journeys start this program again as their engine"]
fn acts_as_engine() {
    // The test runner has already begun a line of its own.
    say("");
    let mut position = Chess::new();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { return };
        match line.split_whitespace().next() {
            Some("uci") => {
                say(&format!("id name {ENGINE_NAME}"));
                say("uciok");
            }
            Some("isready") => say("readyok"),
            Some("position") => position = read_position(&line),
            Some("go") => {
                think(&position);
                if let Some((_, time)) = line.split_once("movetime ") {
                    let time = time
                        .split_whitespace()
                        .next()
                        .and_then(|text| text.parse().ok());
                    std::thread::sleep(Duration::from_millis(time.unwrap_or(0)));
                }
                if !line.contains("infinite") {
                    say(&format!("bestmove {}", best_move(&position).0));
                }
            }
            Some("stop") => say(&format!("bestmove {}", best_move(&position).0)),
            Some("quit") => return,
            _ => {}
        }
    }
}

fn think(position: &Chess) {
    let (best, lead) = best_move(position);
    let score = (100 * lead + 42) * if position.turn().is_white() { 1 } else { -1 };
    say(&format!(
        "info depth 9 multipv 1 score cp {score} nodes 1000 nps 1000 time 10 pv {best}"
    ));
}

/// The move that wins most at once, and White's lead in pawns after it.
fn best_move(position: &Chess) -> (String, i32) {
    let mut best = ("0000".to_owned(), white_lead(position));
    let sign = if position.turn().is_white() { 1 } else { -1 };
    for mv in position.legal_moves() {
        let lead = position
            .clone()
            .play(mv)
            .map_or(0, |next| white_lead(&next));
        if best.0 == "0000" || sign * lead > sign * best.1 {
            best = (mv.to_uci(CastlingMode::Standard).to_string(), lead);
        }
    }
    best
}

fn white_lead(position: &Chess) -> i32 {
    let value = |color| {
        let pieces = position.board().material_side(color);
        let minor = 3 * i32::from(pieces.knight + pieces.bishop);
        i32::from(pieces.pawn) + minor + 5 * i32::from(pieces.rook) + 9 * i32::from(pieces.queen)
    };
    value(shakmaty::Color::White) - value(shakmaty::Color::Black)
}

fn read_position(line: &str) -> Chess {
    let (start, moves) = line.split_once(" moves ").unwrap_or((line, ""));
    let mut position = match start.split_once("fen ") {
        Some((_, fen)) => fen
            .parse::<Fen>()
            .expect("the program sends a valid FEN")
            .into_position(CastlingMode::Standard)
            .expect("the program sends a legal position"),
        None => Chess::new(),
    };
    for text in moves.split_whitespace() {
        let uci: UciMove = text.parse().expect("the program sends UCI moves");
        let mv = uci
            .to_move(&position)
            .expect("the program sends legal moves");
        position = position.play(mv).expect("a legal move can be played");
    }
    position
}

fn say(line: &str) {
    let mut out = std::io::stdout();
    writeln!(out, "{line}")
        .and_then(|()| out.flush())
        .unwrap_or(());
}
