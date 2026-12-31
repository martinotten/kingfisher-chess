//! A small UCI engine. The test program starts itself as this engine, so the journeys need no
//! engine on the machine and run the same on every system.

use std::io::{BufRead, Write};
use std::path::PathBuf;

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
                if !line.contains("infinite") {
                    say(&format!("bestmove {}", first_move(&position)));
                }
            }
            Some("stop") => say(&format!("bestmove {}", first_move(&position))),
            Some("quit") => return,
            _ => {}
        }
    }
}

fn think(position: &Chess) {
    let best = first_move(position);
    say(&format!(
        "info depth 9 multipv 1 score cp 42 nodes 1000 nps 1000 time 10 pv {best}"
    ));
}

fn first_move(position: &Chess) -> String {
    position.legal_moves().first().map_or_else(
        || "0000".to_owned(),
        |mv| mv.to_uci(CastlingMode::Standard).to_string(),
    )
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
