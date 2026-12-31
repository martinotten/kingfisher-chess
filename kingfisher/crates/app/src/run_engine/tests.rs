use std::path::{Path, PathBuf};
use std::time::Duration;

use shakmaty::Chess;

use kingfisher_domain::position_score::{Score, Wdl};

use super::{
    BestMove, EngineBinary, EngineDescription, EngineError, EngineLog, EngineLogDirection,
    EngineOption, LineSink, MultiPv, OptionRejection, OptionValue, ScoreBound, SearchEnd,
    SearchLimit, SearchLine, SearchRequest,
};

#[test]
fn engine_binary_uses_the_folder_of_the_binary_as_working_directory() {
    let binary = EngineBinary::new("/opt/engine/stockfish");
    assert_eq!(binary.working_dir(), Some(Path::new("/opt/engine")));
    assert!(binary.arguments.is_empty());
    let bare = EngineBinary::new("stockfish");
    assert_eq!(bare.working_dir(), None);
}

#[test]
fn engine_option_names_are_exposed_for_every_kind() {
    let check = EngineOption::Check {
        name: "OwnBook".into(),
        default: false,
    };
    let spin = EngineOption::Spin {
        name: "Hash".into(),
        default: 16,
        min: 1,
        max: 1024,
    };
    let combo = EngineOption::Combo {
        name: "Style".into(),
        default: "Solid".into(),
        choices: vec!["Solid".into()],
    };
    let button = EngineOption::Button {
        name: "Clear Hash".into(),
    };
    let string = EngineOption::String {
        name: "SyzygyPath".into(),
        default: String::new(),
    };
    assert_eq!(check.name(), "OwnBook");
    assert_eq!(spin.name(), "Hash");
    assert_eq!(combo.name(), "Style");
    assert_eq!(button.name(), "Clear Hash");
    assert_eq!(string.name(), "SyzygyPath");
}

#[test]
fn option_value_names_are_exposed_for_every_kind() {
    let values = [
        OptionValue::Check {
            name: "a".into(),
            value: true,
        },
        OptionValue::Spin {
            name: "b".into(),
            value: 1,
        },
        OptionValue::Combo {
            name: "c".into(),
            value: "x".into(),
        },
        OptionValue::String {
            name: "d".into(),
            value: "y".into(),
        },
        OptionValue::Button { name: "e".into() },
    ];
    let names: Vec<&str> = values.iter().map(OptionValue::name).collect();
    assert_eq!(names, ["a", "b", "c", "d", "e"]);
}

#[test]
fn multipv_rejects_zero_and_defaults_to_one() {
    assert_eq!(MultiPv::new(0), None);
    let two = MultiPv::new(2).unwrap();
    assert_eq!(two.get(), 2);
    assert_eq!(two.to_string(), "2");
    let one = MultiPv::default();
    assert_eq!(one.get(), 1);
    assert_eq!(one.to_string(), "1");
}

#[test]
fn engine_log_keeps_only_the_newest_entries_within_capacity() {
    let log = EngineLog::new(3);
    for index in 0..5 {
        log.record(EngineLogDirection::Sent, format!("cmd {index}"));
    }
    let entries = log.entries();
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].text, "cmd 2");
    assert_eq!(entries[2].text, "cmd 4");
    assert_eq!(entries[0].direction, EngineLogDirection::Sent);
}

#[test]
fn engine_log_clones_share_entries_and_zero_capacity_keeps_nothing() {
    let log = EngineLog::new(2);
    let clone = log.clone();
    clone.record(EngineLogDirection::Received, "uciok");
    assert_eq!(log.entries().len(), 1);
    let empty = EngineLog::new(0);
    empty.record(EngineLogDirection::Stderr, "ignored");
    assert!(empty.entries().is_empty());
}

#[test]
fn line_sink_debug_is_stable_and_call_forwards_the_line() {
    let depths = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
    let target = std::sync::Arc::clone(&depths);
    let sink = LineSink::new(move |line| {
        target.store(line.depth, std::sync::atomic::Ordering::SeqCst);
    });
    assert_eq!(format!("{sink:?}"), "LineSink");
    let mut sink = sink;
    sink.call(SearchLine {
        multipv: MultiPv::default(),
        depth: 2,
        seldepth: 0,
        nodes: 0,
        nps: 0,
        hashfull: 0,
        tbhits: 0,
        time: Duration::ZERO,
        score: Score::Centipawns(0),
        bound: ScoreBound::Exact,
        wdl: None,
        pv: Vec::new(),
    });
    assert_eq!(depths.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[test]
fn engine_errors_display_paths_reasons_and_status() {
    let errors = [
        EngineError::NotFound(PathBuf::from("/missing")),
        EngineError::NotExecutable(PathBuf::from("/plain")),
        EngineError::NotAnEngine,
        EngineError::Cancelled,
        EngineError::Silent,
        EngineError::Crashed {
            stderr: vec!["err".into()],
            stdout: vec!["out".into()],
        },
        EngineError::RejectedOption {
            name: "Hash".into(),
            reason: OptionRejection::OutOfRange,
        },
        EngineError::InvalidRequest,
    ];
    let messages: Vec<String> = errors.iter().map(ToString::to_string).collect();
    assert!(messages[0].contains("/missing"));
    assert!(messages[1].contains("/plain"));
    assert!(messages[2].contains("UCI"));
    assert!(messages[3].contains("cancelled"));
    assert!(messages[4].contains("in time"));
    assert!(messages[5].contains("crashed"));
    assert!(messages[6].contains("Hash"));
    assert!(messages[7].contains("legal"));
}

#[test]
fn option_rejections_display_their_reason() {
    assert_eq!(
        OptionRejection::WrongType.to_string(),
        "the option has a different kind"
    );
    assert_eq!(
        OptionRejection::InvalidChoice.to_string(),
        "the value is not one of the choices"
    );
    assert_eq!(
        OptionRejection::InvalidText.to_string(),
        "the name or value contains a line break"
    );
}

#[test]
fn descriptions_requests_and_lines_hold_typed_values() {
    let description = EngineDescription {
        name: "Test".into(),
        author: "Author".into(),
        options: Vec::new(),
    };
    assert_eq!(description.name, "Test");
    let request = SearchRequest {
        position: Chess::default(),
        moves: Vec::new(),
        searchmoves: Vec::new(),
        multipv: MultiPv::default(),
        limit: SearchLimit::Infinite,
    };
    assert_eq!(request.multipv.get(), 1);
    assert_eq!(
        SearchEnd {
            best_move: BestMove::None,
            ponder: None,
        }
        .best_move,
        BestMove::None
    );
    let line = SearchLine {
        multipv: MultiPv::default(),
        depth: 1,
        seldepth: 1,
        nodes: 1,
        nps: 1,
        hashfull: 0,
        tbhits: 0,
        time: Duration::from_millis(1),
        score: Score::Mate(0),
        bound: ScoreBound::Lower,
        wdl: Some(Wdl {
            win: 1,
            draw: 2,
            loss: 3,
        }),
        pv: Vec::new(),
    };
    assert_eq!(line.bound, ScoreBound::Lower);
    assert_eq!(ScoreBound::default(), ScoreBound::Exact);
}

#[test]
fn best_move_legal_returns_only_a_legal_move() {
    let mv = shakmaty::uci::UciMove::from_ascii(b"e2e4")
        .unwrap()
        .to_move(&Chess::default())
        .unwrap();
    assert_eq!(BestMove::Move(mv).legal(), Some(mv));
    let end = SearchEnd {
        best_move: BestMove::Illegal {
            text: "e2e5".into(),
        },
        ponder: None,
    };
    assert_eq!(end.best_move.legal(), None);
    assert_eq!(BestMove::None.legal(), None);
}
