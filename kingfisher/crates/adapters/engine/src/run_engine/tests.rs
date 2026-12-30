//! Unit tests for parsing, encoding, line reading and line publishing.
#![allow(
    clippy::disallowed_types,
    clippy::disallowed_methods,
    reason = "async unit tests drive Tokio runtimes; production runtimes stay in desktop"
)]

use std::collections::BTreeSet;
use std::io::Cursor;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use kingfisher_app::run_engine::{
    BestMove, Clock, EngineDescription, EngineError, MultiPv, OptionRejection, OptionValue,
    ScoreBound, SearchLimit, SearchLine, SearchRequest,
};
use kingfisher_domain::position_score::{Score, Wdl};
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Move, Position, Square};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, ReadBuf};

use super::encode_command::{option_commands, plan_search};
use super::launch_engine::EngineTimeouts;
use super::parse_bestmove::{parse_bestmove, split_word};
use super::parse_description::apply_description_line;
use super::parse_info::parse_info_line;
use super::parse_option::parse_option_line;
use super::publish_lines::LineFeed;
use super::read_output::{LineOverflow, LineRead, LineReader, MAX_LINE_BYTES, OutputTail};
use super::run_session::{finish_stderr_task, read_logged_line, write_command};
use super::spawn_engine::{Deadline, lock_state};
use kingfisher_app::run_engine::EngineLog;

fn start_position() -> Chess {
    Chess::default()
}

fn after_e4() -> Chess {
    let position = Chess::default();
    let mv = parse_move(&position, "e2e4");
    position.play(mv).unwrap()
}

fn parse_move(position: &Chess, uci: &str) -> Move {
    let parsed = UciMove::from_ascii(uci.as_bytes()).unwrap();
    parsed.to_move(position).unwrap()
}

fn info(text: &str, position: &Chess) -> SearchLine {
    parse_info_line(text, position).unwrap()
}

fn check_option(name: &str, default: bool) -> kingfisher_app::run_engine::EngineOption {
    kingfisher_app::run_engine::EngineOption::Check {
        name: name.to_string(),
        default,
    }
}

#[test]
fn split_word_handles_spacing_and_single_words() {
    assert_eq!(split_word("  uci depth 3"), ("uci", "depth 3"));
    assert_eq!(split_word("readyok"), ("readyok", ""));
    assert_eq!(split_word("   "), ("", ""));
}

#[test]
fn bestmove_parses_legal_move_and_ponder() {
    let position = start_position();
    let end = parse_bestmove("e2e4 ponder e7e5", &position);
    assert_eq!(end.best_move, BestMove::Move(parse_move(&position, "e2e4")));
    assert_eq!(end.ponder, Some(parse_move(&after_e4(), "e7e5")));
}

#[test]
fn invalid_bestmove_token_keeps_the_printed_text() {
    let position = start_position();
    assert_eq!(
        parse_bestmove("notamove", &position).best_move,
        BestMove::Illegal {
            text: "notamove".into()
        }
    );
    assert_eq!(
        parse_bestmove("", &position).best_move,
        BestMove::Illegal {
            text: String::new()
        }
    );
    assert_eq!(
        parse_bestmove("e2e5", &position).best_move,
        BestMove::Illegal {
            text: "e2e5".into()
        }
    );
}

#[test]
fn bestmove_without_legal_move_or_ponder_yields_none() {
    let position = start_position();
    for rest in ["0000", "(none)", "none"] {
        let end = parse_bestmove(rest, &position);
        assert_eq!(end.best_move, BestMove::None, "{rest}");
        assert_eq!(end.ponder, None, "{rest}");
    }
    let end = parse_bestmove("e2e4 ponder e7e4", &position);
    assert_eq!(end.best_move, BestMove::Move(parse_move(&position, "e2e4")));
    assert_eq!(end.ponder, None);
    let end = parse_bestmove("e2e4 e7e5", &position);
    assert_eq!(end.ponder, None);
}

#[test]
fn description_lines_collect_name_author_and_options() {
    let mut description = EngineDescription::default();
    apply_description_line("id name Scripted Engine", &mut description);
    apply_description_line("id author Somebody", &mut description);
    apply_description_line("id other ignored", &mut description);
    apply_description_line(
        "option name Threads type spin default 1 min 1 max 8",
        &mut description,
    );
    apply_description_line("option name broken", &mut description);
    apply_description_line("something else", &mut description);
    assert_eq!(description.name, "Scripted Engine");
    assert_eq!(description.author, "Somebody");
    assert_eq!(description.options.len(), 1);
    assert_eq!(description.options[0].name(), "Threads");
}

#[test]
fn option_lines_parse_every_kind() {
    let check = parse_option_line("name OwnBook type check default true").unwrap();
    assert_eq!(
        check,
        kingfisher_app::run_engine::EngineOption::Check {
            name: "OwnBook".into(),
            default: true,
        }
    );
    let check = parse_option_line("name OwnBook type check default false").unwrap();
    assert_eq!(check.name(), "OwnBook");
    let check = parse_option_line("name OwnBook type check").unwrap();
    assert_eq!(
        check,
        kingfisher_app::run_engine::EngineOption::Check {
            name: "OwnBook".into(),
            default: false,
        }
    );
}

#[test]
fn spin_options_carry_defaults_and_limits() {
    let spin = parse_option_line("name Hash type spin default 16 min 1 max 1024").unwrap();
    assert_eq!(
        spin,
        kingfisher_app::run_engine::EngineOption::Spin {
            name: "Hash".into(),
            default: 16,
            min: 1,
            max: 1024,
        }
    );
    let bare = parse_option_line("name Hash type spin").unwrap();
    assert_eq!(
        bare,
        kingfisher_app::run_engine::EngineOption::Spin {
            name: "Hash".into(),
            default: 0,
            min: i64::MIN,
            max: i64::MAX,
        }
    );
    let broken = parse_option_line("name Hash type spin default x min y max z").unwrap();
    assert_eq!(
        broken,
        kingfisher_app::run_engine::EngineOption::Spin {
            name: "Hash".into(),
            default: 0,
            min: i64::MIN,
            max: i64::MAX,
        }
    );
}

#[test]
fn combo_string_button_and_unknown_options_parse() {
    let combo =
        parse_option_line("name Style type combo default Solid var Solid var Aggressive").unwrap();
    assert_eq!(
        combo,
        kingfisher_app::run_engine::EngineOption::Combo {
            name: "Style".into(),
            default: "Solid".into(),
            choices: vec!["Solid".into(), "Aggressive".into()],
        }
    );
    let no_keyword = parse_option_line("name Style type combo Solid var Solid").unwrap();
    assert_eq!(
        no_keyword,
        kingfisher_app::run_engine::EngineOption::Combo {
            name: "Style".into(),
            default: "Solid".into(),
            choices: vec!["Solid".into()],
        }
    );
    let string = parse_option_line("name Path type string default /a path with spaces").unwrap();
    assert_eq!(
        string,
        kingfisher_app::run_engine::EngineOption::String {
            name: "Path".into(),
            default: "/a path with spaces".into(),
        }
    );
    let empty = parse_option_line("name Path type string").unwrap();
    assert_eq!(empty.name(), "Path");
    let button = parse_option_line("name Clear Hash type button").unwrap();
    assert_eq!(
        button,
        kingfisher_app::run_engine::EngineOption::Button {
            name: "Clear Hash".into(),
        }
    );
}

#[test]
fn malformed_option_lines_are_ignored() {
    assert!(parse_option_line("Threads type spin").is_none());
    assert!(parse_option_line("name  type check").is_none());
    assert!(parse_option_line("name Bad\rName type check").is_none());
    assert!(parse_option_line("name X type other").is_none());
    assert!(parse_option_line("name X").is_none());
}

fn assert_detailed_line_counts(line: &SearchLine) {
    assert_eq!(line.multipv, MultiPv::new(2).unwrap());
    assert_eq!(line.depth, 12);
    assert_eq!(line.seldepth, 20);
    assert_eq!(line.nodes, 10_400_457_464);
    assert_eq!(line.nps, 9_000_000);
    assert_eq!(line.hashfull, 123);
    assert_eq!(line.tbhits, 7);
}

fn assert_detailed_line_result(line: &SearchLine, position: &Chess) {
    assert_eq!(line.time, Duration::from_millis(250));
    assert_eq!(line.score, Score::Centipawns(35));
    assert_eq!(line.bound, ScoreBound::Lower);
    assert_eq!(
        line.wdl,
        Some(Wdl {
            win: 400,
            draw: 350,
            loss: 250,
        })
    );
    assert_eq!(line.pv.len(), 4);
    assert_eq!(line.pv[0], parse_move(position, "e2e4"));
}

#[test]
fn info_line_parses_all_fields_and_legal_pv() {
    let position = start_position();
    let line = info(
        "depth 12 seldepth 20 multipv 2 nodes 10400457464 nps 9000000 hashfull 123 \
         tbhits 7 time 250 score cp 35 lowerbound wdl 400 350 250 \
         pv e2e4 e7e5 g1f3 b8c6",
        &position,
    );
    assert_detailed_line_counts(&line);
    assert_detailed_line_result(&line, &position);
}

#[test]
fn info_line_defaults_missing_and_invalid_numeric_fields() {
    let position = start_position();
    let line = info("depth bad score cp 10 upperbound pv e2e4", &position);
    assert_eq!(line.depth, 0);
    assert_eq!(line.seldepth, 0);
    assert_eq!(line.nodes, 0);
    assert_eq!(line.time, Duration::ZERO);
    assert_eq!(line.score, Score::Centipawns(10));
    assert_eq!(line.bound, ScoreBound::Upper);
}

#[test]
fn info_line_defaults_invalid_multipv_and_time() {
    let position = start_position();
    let line = info("multipv 0 score cp 10 pv e2e4", &position);
    assert_eq!(line.multipv, MultiPv::default());
    assert_eq!(line.bound, ScoreBound::Exact);
    let line = info("multipv 65536 time -1 score cp 0 pv e2e4", &position);
    assert_eq!(line.multipv, MultiPv::default());
    assert_eq!(line.time, Duration::ZERO);
}

#[test]
fn info_line_parses_and_clamps_wdl() {
    let position = start_position();
    let line = info("score cp 0 wdl 1 2 3 pv e2e4", &position);
    assert_eq!(
        line.wdl,
        Some(Wdl {
            win: 1,
            draw: 2,
            loss: 3,
        })
    );
    let line = info("score cp 0 wdl 1001 2000 3000 pv e2e4", &position);
    assert_eq!(
        line.wdl,
        Some(Wdl {
            win: 1000,
            draw: 1000,
            loss: 1000,
        })
    );
    let line = info("score cp 0 wdl 1 2 pv e2e4", &position);
    assert_eq!(line.wdl, None);
}

#[test]
fn info_line_parses_mate_and_drops_bad_or_missing_scores() {
    let position = start_position();
    assert_eq!(
        info("score mate 3 pv e2e4", &position).score,
        Score::Mate(3)
    );
    assert_eq!(
        info("score mate 0 pv e2e4", &position).score,
        Score::Mate(0)
    );
    for line in [
        "score weird 3 pv e2e4",
        "score cp bad pv e2e4",
        "depth 1 pv e2e4",
        "currmove e2e4 pv e2e4",
    ] {
        assert!(parse_info_line(line, &position).is_none(), "{line}");
    }
    assert!(parse_info_line("string this is ignored pv e2e4", &position).is_none());
}

#[test]
fn info_lines_without_pv_or_with_string_are_ignored() {
    let position = start_position();
    assert!(parse_info_line("depth 5 score cp 10", &position).is_none());
    assert!(parse_info_line("string score cp 10 pv e2e4", &position).is_none());
    assert!(parse_info_line("depth 5 string hello", &position).is_none());
    assert!(parse_info_line("pv", &position).is_none());
    assert!(parse_info_line("depth 1 pv e2e4", &position).is_none());
    let line = parse_info_line("score cp 0 pv", &position).unwrap();
    assert!(line.pv.is_empty());
}

#[test]
fn illegal_pv_moves_cut_the_pv_there() {
    let position = start_position();
    let line = info("score cp 10 pv e2e4 e2e5 d2d4", &position);
    assert_eq!(line.pv, vec![parse_move(&position, "e2e4")]);
    let line = info("score cp 10 pv e2e5 d2d4", &position);
    assert!(line.pv.is_empty());
    let line = info("score cp 10 pv 0000 d2d4", &position);
    assert!(line.pv.is_empty());
}

#[test]
fn black_to_move_scores_and_wdl_are_flipped_to_white() {
    let position = after_e4();
    let line = info(
        "depth 3 score cp 35 wdl 400 350 250 pv e7e5 g1f3",
        &position,
    );
    assert_eq!(line.score, Score::Centipawns(-35));
    assert_eq!(
        line.wdl,
        Some(Wdl {
            win: 250,
            draw: 350,
            loss: 400,
        })
    );
    let line = info("score mate -2 pv e7e5", &position);
    assert_eq!(line.score, Score::Mate(2));
    let line = info("score mate 0 pv e7e5", &position);
    assert_eq!(line.score, Score::Mate(0));
    let line = info("score cp -2147483648 pv e7e5", &position);
    assert_eq!(line.score, Score::Centipawns(i32::MAX));
    assert!(parse_info_line("score mate 2147483648 pv e7e5", &position).is_none());
}

#[test]
fn chess960_pv_castling_uses_king_to_rook_notation() {
    let fen: Fen = "4k3/8/8/8/8/8/8/4K2R w K - 0 1".parse().unwrap();
    let position = fen.into_position::<Chess>(CastlingMode::Chess960).unwrap();
    let line = info("score cp 10 pv e1h1", &position);
    assert_eq!(
        line.pv,
        vec![Move::Castle {
            king: Square::E1,
            rook: Square::H1,
        }]
    );
}

fn plan_for(
    description: &EngineDescription,
    position: Chess,
    moves: Vec<Move>,
    limit: SearchLimit,
) -> super::encode_command::SearchPlan {
    plan_search(
        description,
        &SearchRequest {
            position,
            moves,
            searchmoves: Vec::new(),
            multipv: MultiPv::new(2).unwrap(),
            limit,
        },
    )
    .unwrap()
}

#[test]
fn plan_search_formats_position_moves_and_depth_limit() {
    let description = EngineDescription::default();
    let position = start_position();
    let e4 = parse_move(&position, "e2e4");
    let e5 = parse_move(&after_e4(), "e7e5");
    let plan = plan_for(&description, position, vec![e4, e5], SearchLimit::Depth(12));
    assert_eq!(
        plan.position,
        "position fen rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1 moves e2e4 e7e5"
    );
    assert_eq!(plan.go, "go depth 12");
    assert_eq!(plan.current.turn(), shakmaty::Color::White);
    assert!(plan.options.is_empty());
}

#[test]
fn plan_search_formats_searchmoves_and_rejects_illegal_ones() {
    let description = EngineDescription::default();
    let position = start_position();
    let e4 = parse_move(&position, "e2e4");
    let plan = plan_search(
        &description,
        &SearchRequest {
            position: position.clone(),
            moves: Vec::new(),
            searchmoves: vec![e4],
            multipv: MultiPv::new(2).unwrap(),
            limit: SearchLimit::Depth(12),
        },
    )
    .unwrap();
    assert_eq!(plan.go, "go depth 12 searchmoves e2e4");
    let illegal = Move::Normal {
        role: shakmaty::Role::Pawn,
        from: shakmaty::Square::D2,
        to: shakmaty::Square::D5,
        capture: None,
        promotion: None,
    };
    let error = plan_search(
        &description,
        &SearchRequest {
            position,
            moves: Vec::new(),
            searchmoves: vec![illegal],
            multipv: MultiPv::default(),
            limit: SearchLimit::Infinite,
        },
    )
    .err()
    .expect("illegal searchmove");
    assert_eq!(error, EngineError::InvalidRequest);
}

#[test]
fn plan_search_omits_a_pseudo_legal_en_passant_square() {
    let before: Chess = "4k3/8/8/8/8/8/4P3/4K3 w - - 0 1"
        .parse::<Fen>()
        .unwrap()
        .into_position(CastlingMode::Standard)
        .unwrap();
    let e4 = parse_move(&before, "e2e4");
    let after = before.play(e4).unwrap();
    let plan = plan_for(
        &EngineDescription::default(),
        after,
        Vec::new(),
        SearchLimit::Infinite,
    );
    assert_eq!(
        plan.position,
        "position fen 4k3/8/8/8/4P3/8/8/4K3 b - - 0 1"
    );
}

#[test]
fn plan_search_formats_simple_search_limits() {
    let description = EngineDescription::default();
    let limits = [
        (SearchLimit::Infinite, "go infinite"),
        (SearchLimit::Nodes(500), "go nodes 500"),
        (
            SearchLimit::MoveTime(Duration::from_millis(1500)),
            "go movetime 1500",
        ),
    ];
    for (limit, expected) in limits {
        let plan = plan_for(&description, start_position(), Vec::new(), limit);
        assert_eq!(plan.go, expected);
    }
}

#[test]
fn plan_search_formats_clock_limits_with_optional_moves_to_go() {
    let description = EngineDescription::default();
    let clock = Clock {
        white: Duration::from_secs(60),
        black: Duration::from_secs(30),
        white_increment: Duration::from_secs(1),
        black_increment: Duration::from_secs(2),
        moves_to_go: Some(40),
    };
    let plan = plan_for(
        &description,
        start_position(),
        Vec::new(),
        SearchLimit::Clock(clock),
    );
    assert_eq!(
        plan.go,
        "go wtime 60000 btime 30000 winc 1000 binc 2000 movestogo 40"
    );
    let no_moves = Clock {
        moves_to_go: None,
        ..clock
    };
    let plan = plan_for(
        &description,
        start_position(),
        Vec::new(),
        SearchLimit::Clock(no_moves),
    );
    assert_eq!(plan.go, "go wtime 60000 btime 30000 winc 1000 binc 2000");
}

#[test]
fn plan_search_encodes_chess960_castling_and_rejects_illegal_moves() {
    let fen: Fen = "4k3/8/8/8/8/8/8/4K2R w K - 0 1".parse().unwrap();
    let position = fen.into_position::<Chess>(CastlingMode::Chess960).unwrap();
    let castle = Move::Castle {
        king: Square::E1,
        rook: Square::H1,
    };
    let plan = plan_for(
        &EngineDescription::default(),
        position.clone(),
        vec![castle],
        SearchLimit::Infinite,
    );
    assert_eq!(
        plan.position,
        "position fen 4k3/8/8/8/8/8/8/4K2R w K - 0 1 moves e1h1"
    );
    let e4 = parse_move(&start_position(), "e2e4");
    let error = plan_search(
        &EngineDescription::default(),
        &SearchRequest {
            position,
            moves: vec![e4],
            searchmoves: Vec::new(),
            multipv: MultiPv::default(),
            limit: SearchLimit::Infinite,
        },
    )
    .err()
    .unwrap();
    assert_eq!(error, EngineError::InvalidRequest);
}

#[test]
fn plan_search_sets_only_offered_options_and_checks_multipv_limits() {
    let mut description = EngineDescription::default();
    description.options.push(check_option("UCI_Chess960", true));
    description.options.push(check_option("UCI_ShowWDL", false));
    description
        .options
        .push(kingfisher_app::run_engine::EngineOption::Spin {
            name: "MultiPV".into(),
            default: 1,
            min: 1,
            max: 2,
        });
    let plan = plan_for(
        &description,
        start_position(),
        Vec::new(),
        SearchLimit::Infinite,
    );
    assert_eq!(
        plan.options,
        vec![
            "setoption name UCI_Chess960 value false",
            "setoption name UCI_ShowWDL value true",
            "setoption name MultiPV value 2",
        ]
    );
    let fen: Fen = "4k3/8/8/8/8/8/8/4K2R w K - 0 1".parse().unwrap();
    let position = fen.into_position::<Chess>(CastlingMode::Chess960).unwrap();
    let plan = plan_for(&description, position, Vec::new(), SearchLimit::Infinite);
    assert_eq!(plan.options[0], "setoption name UCI_Chess960 value true");
    let error = plan_search(
        &description,
        &SearchRequest {
            position: start_position(),
            moves: Vec::new(),
            searchmoves: Vec::new(),
            multipv: MultiPv::new(3).unwrap(),
            limit: SearchLimit::Infinite,
        },
    )
    .err()
    .unwrap();
    assert_eq!(
        error,
        EngineError::RejectedOption {
            name: "MultiPV".into(),
            reason: OptionRejection::OutOfRange,
        }
    );
}

fn full_description() -> EngineDescription {
    let mut description = EngineDescription::default();
    description
        .options
        .push(kingfisher_app::run_engine::EngineOption::Spin {
            name: "Threads".into(),
            default: 1,
            min: 1,
            max: 8,
        });
    description.options.push(check_option("OwnBook", false));
    description
        .options
        .push(kingfisher_app::run_engine::EngineOption::Combo {
            name: "Style".into(),
            default: "Solid".into(),
            choices: vec!["Solid".into(), "Aggressive".into()],
        });
    description
        .options
        .push(kingfisher_app::run_engine::EngineOption::String {
            name: "SyzygyPath".into(),
            default: "".into(),
        });
    description
        .options
        .push(kingfisher_app::run_engine::EngineOption::Button {
            name: "Clear Hash".into(),
        });
    description
}

fn full_option_values() -> Vec<OptionValue> {
    vec![
        OptionValue::Spin {
            name: "threads".into(),
            value: 4,
        },
        OptionValue::Check {
            name: "OwnBook".into(),
            value: true,
        },
        OptionValue::Combo {
            name: "Style".into(),
            value: "Aggressive".into(),
        },
        OptionValue::String {
            name: "SyzygyPath".into(),
            value: "/tb with spaces".into(),
        },
        OptionValue::Button {
            name: "Clear Hash".into(),
        },
        OptionValue::Spin {
            name: "Unknown".into(),
            value: 1,
        },
    ]
}

#[test]
fn options_commands_format_all_kinds_and_skip_unknown_options() {
    let description = full_description();
    let options = full_option_values();
    let commands = option_commands(&description, &options).unwrap();
    assert_eq!(
        commands,
        vec![
            "setoption name Threads value 4",
            "setoption name OwnBook value true",
            "setoption name Style value Aggressive",
            "setoption name SyzygyPath value /tb with spaces",
            "setoption name Clear Hash",
        ]
    );
}

fn rejection_description() -> EngineDescription {
    let mut description = EngineDescription::default();
    description
        .options
        .push(kingfisher_app::run_engine::EngineOption::Spin {
            name: "Hash".into(),
            default: 16,
            min: 1,
            max: 1024,
        });
    description.options.push(check_option("OwnBook", false));
    description
        .options
        .push(kingfisher_app::run_engine::EngineOption::Combo {
            name: "Style".into(),
            default: "Solid".into(),
            choices: vec!["Solid".into()],
        });
    description
        .options
        .push(kingfisher_app::run_engine::EngineOption::String {
            name: "Path".into(),
            default: "".into(),
        });
    description
}

#[test]
fn option_commands_reject_wrong_types_ranges_and_choices() {
    let description = rejection_description();
    let cases = [
        (
            OptionValue::Spin {
                name: "Hash".into(),
                value: 0,
            },
            OptionRejection::OutOfRange,
        ),
        (
            OptionValue::Spin {
                name: "Hash".into(),
                value: 1025,
            },
            OptionRejection::OutOfRange,
        ),
        (
            OptionValue::Check {
                name: "Hash".into(),
                value: true,
            },
            OptionRejection::WrongType,
        ),
        (
            OptionValue::Combo {
                name: "Style".into(),
                value: "Fast".into(),
            },
            OptionRejection::InvalidChoice,
        ),
    ];
    for (value, reason) in cases {
        let name = value.name().to_string();
        let error = option_commands(&description, std::slice::from_ref(&value)).unwrap_err();
        assert_eq!(error, EngineError::RejectedOption { name, reason });
    }
}

#[test]
fn option_commands_accept_spin_limits_at_both_boundaries() {
    let description = rejection_description();
    for value in [1, 1024] {
        let option = OptionValue::Spin {
            name: "Hash".into(),
            value,
        };
        let commands = option_commands(&description, &[option]).unwrap();
        assert_eq!(commands, vec![format!("setoption name Hash value {value}")]);
    }
}

#[test]
fn option_commands_reject_newlines_and_blank_names() {
    let description = rejection_description();
    let cases = [
        (
            OptionValue::String {
                name: "Path".into(),
                value: "a\nb".into(),
            },
            "Path",
        ),
        (
            OptionValue::Check {
                name: "Bad\nName".into(),
                value: true,
            },
            "Bad\nName",
        ),
        (OptionValue::Button { name: "  ".into() }, "  "),
    ];
    for (value, name) in cases {
        let error = option_commands(&description, std::slice::from_ref(&value)).unwrap_err();
        assert_eq!(
            error,
            EngineError::RejectedOption {
                name: name.into(),
                reason: OptionRejection::InvalidText,
            }
        );
    }
}

#[test]
fn option_commands_check_counter_and_button_values_do_not_need_text_checks() {
    let mut description = EngineDescription::default();
    description
        .options
        .push(kingfisher_app::run_engine::EngineOption::Check {
            name: "OwnBook".into(),
            default: false,
        });
    description
        .options
        .push(kingfisher_app::run_engine::EngineOption::Button {
            name: "Clear".into(),
        });
    let options = [
        OptionValue::Check {
            name: "OwnBook".into(),
            value: false,
        },
        OptionValue::Button {
            name: "Clear".into(),
        },
    ];
    let commands = option_commands(&description, &options).unwrap();
    assert_eq!(
        commands,
        vec!["setoption name OwnBook value false", "setoption name Clear"]
    );
}

#[tokio::test]
async fn line_reader_reads_lines_and_strips_carriage_returns() {
    let data = b"uciok\r\ninfo depth 1\nlast";
    let mut reader = LineReader::new(Cursor::new(&data[..]), 100, LineOverflow::Refuse);
    assert!(matches!(
        reader.next_line().await.unwrap(),
        LineRead::Line(line) if line == "uciok"
    ));
    assert!(matches!(
        reader.next_line().await.unwrap(),
        LineRead::Line(line) if line == "info depth 1"
    ));
    assert!(matches!(
        reader.next_line().await.unwrap(),
        LineRead::Line(line) if line == "last"
    ));
    assert!(matches!(reader.next_line().await.unwrap(), LineRead::Eof));
}

#[tokio::test]
async fn line_reader_refuses_oversized_lines() {
    let mut reader = LineReader::new(Cursor::new(&b"12345\n"[..]), 4, LineOverflow::Refuse);
    assert!(matches!(
        reader.next_line().await.unwrap(),
        LineRead::TooLong
    ));
    let mut generous = LineReader::new(Cursor::new(&b"1234\r\n"[..]), 5, LineOverflow::Refuse);
    assert!(matches!(
        generous.next_line().await.unwrap(),
        LineRead::Line(line) if line == "1234"
    ));
    let mut exact = LineReader::new(Cursor::new(&b"1234\n"[..]), 4, LineOverflow::Refuse);
    assert!(matches!(
        exact.next_line().await.unwrap(),
        LineRead::Line(line) if line == "1234"
    ));
    let mut lossy = LineReader::new(Cursor::new(&b"\xff\n"[..]), 10, LineOverflow::Refuse);
    assert!(matches!(
        lossy.next_line().await.unwrap(),
        LineRead::Line(line) if line == "\u{FFFD}"
    ));
}

#[tokio::test]
async fn line_reader_truncates_oversized_lines_and_keeps_draining() {
    let data = b"short\r\n\nabcdefgh\nlast";
    let mut reader = LineReader::new(Cursor::new(&data[..]), 100, LineOverflow::Truncate);
    assert!(matches!(
        reader.next_line().await.unwrap(),
        LineRead::Line(line) if line == "short"
    ));
    assert!(matches!(
        reader.next_line().await.unwrap(),
        LineRead::Line(line) if line.is_empty()
    ));
    let mut narrow = LineReader::new(Cursor::new(&data[..]), 3, LineOverflow::Truncate);
    assert!(matches!(
        narrow.next_line().await.unwrap(),
        LineRead::Line(line) if line == "sho"
    ));
    assert!(matches!(
        narrow.next_line().await.unwrap(),
        LineRead::Line(line) if line.is_empty()
    ));
    assert!(matches!(
        narrow.next_line().await.unwrap(),
        LineRead::Line(line) if line == "abc"
    ));
    assert!(matches!(
        narrow.next_line().await.unwrap(),
        LineRead::Line(line) if line == "las"
    ));
    assert!(matches!(narrow.next_line().await.unwrap(), LineRead::Eof));
    let mut lossy = LineReader::new(Cursor::new(&b"\xff\xfe\n"[..]), 10, LineOverflow::Truncate);
    assert!(matches!(
        lossy.next_line().await.unwrap(),
        LineRead::Line(_)
    ));
    let mut long = LineReader::new(Cursor::new(&b"abcdefghi"[..]), 3, LineOverflow::Truncate);
    assert!(matches!(
        long.next_line().await.unwrap(),
        LineRead::Line(line) if line == "abc"
    ));
    let mut zero = LineReader::new(Cursor::new(&b"abc"[..]), 0, LineOverflow::Truncate);
    assert!(matches!(
        zero.next_line().await.unwrap(),
        LineRead::Line(line) if line.is_empty()
    ));
    assert!(matches!(zero.next_line().await.unwrap(), LineRead::Eof));
}

#[tokio::test]
async fn line_reader_keeps_a_partial_line_across_cancelled_reads() {
    let (mut writer, stream) = tokio::io::duplex(64);
    writer.write_all(b"bestm").await.unwrap();
    let mut reader = LineReader::new(stream, 1024, LineOverflow::Refuse);
    tokio::select! {
        biased;
        _ = reader.next_line() => panic!("partial line should wait for its end"),
        () = tokio::task::yield_now() => {}
    }
    writer.write_all(b"ove e2e4\n").await.unwrap();
    assert!(matches!(
        reader.next_line().await.unwrap(),
        LineRead::Line(line) if line == "bestmove e2e4"
    ));
}

#[tokio::test]
async fn line_reader_accepts_the_64_kib_limit_and_refuses_one_byte_more() {
    let mut exact = vec![b'a'; MAX_LINE_BYTES];
    exact.push(b'\n');
    let mut reader = LineReader::new(Cursor::new(exact), MAX_LINE_BYTES, LineOverflow::Refuse);
    assert!(matches!(
        reader.next_line().await.unwrap(),
        LineRead::Line(line) if line.len() == MAX_LINE_BYTES
    ));
    let mut over = vec![b'a'; MAX_LINE_BYTES + 1];
    over.push(b'\n');
    let mut reader = LineReader::new(Cursor::new(over), MAX_LINE_BYTES, LineOverflow::Refuse);
    assert!(matches!(
        reader.next_line().await.unwrap(),
        LineRead::TooLong
    ));
}

struct FailingReader;

impl AsyncRead for FailingReader {
    fn poll_read(
        self: Pin<&mut Self>,
        _context: &mut Context<'_>,
        _buffer: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Poll::Ready(Err(std::io::Error::other("read failed")))
    }
}

struct FailingWriter;

impl AsyncWrite for FailingWriter {
    fn poll_write(
        self: Pin<&mut Self>,
        _context: &mut Context<'_>,
        _buffer: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Poll::Ready(Err(std::io::Error::other("write failed")))
    }

    fn poll_flush(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(
        self: Pin<&mut Self>,
        _context: &mut Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

#[tokio::test]
async fn finish_stderr_task_awaits_completion_and_aborts_pending_tasks() {
    let finished = std::sync::Arc::new(AtomicBool::new(false));
    let flag = finished.clone();
    let task = tokio::spawn(async move {
        flag.store(true, Ordering::SeqCst);
    });
    finish_stderr_task(Some(task), Duration::from_secs(1)).await;
    assert!(finished.load(Ordering::SeqCst));
    let aborted = std::sync::Arc::new(AtomicBool::new(false));
    let guard_flag = aborted.clone();
    struct SetOnDrop(std::sync::Arc<AtomicBool>);
    impl Drop for SetOnDrop {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    let pending = tokio::spawn(async move {
        let _guard = SetOnDrop(guard_flag);
        std::future::pending::<()>().await;
    });
    finish_stderr_task(Some(pending), Duration::from_millis(1)).await;
    tokio::task::yield_now().await;
    assert!(aborted.load(Ordering::SeqCst));
}
#[tokio::test]
async fn writing_commands_reports_missing_stdin_and_write_errors() {
    assert!(write_command::<tokio::io::Sink>(None, "uci").await.is_err());
    let mut writer = FailingWriter;
    assert!(write_command(Some(&mut writer), "uci").await.is_err());
}

#[tokio::test]
async fn reading_logged_line_propagates_io_errors() {
    let log = EngineLog::new(4);
    let output = OutputTail::new();
    let mut reader = LineReader::new(FailingReader, 10, LineOverflow::Refuse);
    assert!(read_logged_line(&mut reader, &log, &output).await.is_err());
    let mut truncating = LineReader::new(FailingReader, 10, LineOverflow::Truncate);
    assert!(truncating.next_line().await.is_err());
}

#[tokio::test]
async fn missing_value_fields_yield_no_line() {
    let position = start_position();
    assert!(parse_info_line("depth", &position).is_none());
    assert!(parse_info_line("score", &position).is_none());
    assert!(parse_info_line("score cp 1 wdl", &position).is_none());
}

#[test]
fn unknown_info_fields_and_bad_wdl_are_ignored() {
    let position = start_position();
    let line = info("currmove e2e4 score cp 1 pv e2e4", &position);
    assert_eq!(line.pv.len(), 1);
    let line = info("score cp 1 wdl 1 pv e2e4", &position);
    assert_eq!(line.score, Score::Centipawns(1));
    assert_eq!(line.wdl, None);
    let line = info("score cp 1 wdl 1 pv e2e4", &position);
    assert_eq!(line.wdl, None);
    let line = info("score cp 1 wdl pv e2e4", &position);
    assert_eq!(line.wdl, None);
}

#[test]
fn output_tail_keeps_the_last_lines_of_each_stream() {
    let tail = OutputTail::new();
    let clone = tail.clone();
    for index in 0..25 {
        tail.push_stdout(format!("out {index}"));
        tail.push_stderr(format!("err {index}"));
    }
    let (stderr, stdout) = clone.snapshot();
    assert_eq!(stdout.len(), 20);
    assert_eq!(stderr.len(), 20);
    assert_eq!(stdout[0], "out 5");
    assert_eq!(stderr[19], "err 24");
}

#[tokio::test]
async fn line_feed_coalesces_per_rank_and_closes() {
    let feed = LineFeed::new();
    let mut ranks = BTreeSet::new();
    for depth in 1..=4 {
        feed.push(line(2, depth));
        feed.push(line(1, depth));
        ranks.insert(depth);
    }
    let batch = feed.next_batch().await.unwrap();
    assert_eq!(batch.len(), 2);
    assert_eq!(batch[0].multipv, MultiPv::default());
    assert_eq!(batch[0].depth, 4);
    assert_eq!(batch[1].multipv, MultiPv::new(2).unwrap());
    assert_eq!(batch[1].depth, 4);
    assert_eq!(ranks.len(), 4);
    feed.close();
    assert!(feed.next_batch().await.is_none());
}

#[tokio::test]
async fn line_feed_wakes_a_waiting_consumer() {
    let feed = LineFeed::new();
    let waiting = feed.clone();
    let task = tokio::spawn(async move { waiting.next_batch().await });
    feed.push(line(1, 7));
    let batch = task.await.unwrap().unwrap();
    assert_eq!(batch[0].depth, 7);
    let waiting = feed.clone();
    let task = tokio::spawn(async move { waiting.next_batch().await });
    feed.close();
    assert!(task.await.unwrap().is_none());
}

fn line(rank: u16, depth: u32) -> SearchLine {
    SearchLine {
        multipv: MultiPv::new(rank).unwrap(),
        depth,
        seldepth: depth,
        nodes: 0,
        nps: 0,
        hashfull: 0,
        tbhits: 0,
        time: Duration::ZERO,
        score: Score::Centipawns(0),
        bound: ScoreBound::Exact,
        wdl: None,
        pv: Vec::new(),
    }
}

#[test]
fn default_timeouts_are_short_enough_for_interactive_engines() {
    let timeouts = EngineTimeouts::default();
    assert_eq!(timeouts.handshake, Duration::from_secs(5));
    assert_eq!(timeouts.ready, Duration::from_secs(60));
    assert_eq!(timeouts.stop, Duration::from_secs(2));
    assert_eq!(timeouts.close, Duration::from_millis(500));
}

#[test]
fn deadlines_expire_and_report_their_instant() {
    let expired = Deadline::after(Duration::ZERO);
    assert!(expired.expired());
    let future = Deadline::after(Duration::from_secs(60));
    assert!(!future.expired());
    assert!(future.at() > tokio::time::Instant::now());
}

#[test]
fn lock_state_recovers_a_poisoned_mutex() {
    let mutex = Arc::new(Mutex::new(7));
    let poisoned = mutex.clone();
    let flag = Arc::new(AtomicBool::new(false));
    let worker_flag = flag.clone();
    drop(
        std::thread::spawn(move || {
            let _guard = poisoned.lock().unwrap();
            worker_flag.store(true, Ordering::SeqCst);
            panic!("poison the lock");
        })
        .join(),
    );
    assert!(flag.load(Ordering::SeqCst));
    assert_eq!(*lock_state(&mutex), 7);
}

#[test]
fn plan_errors_do_not_consume_the_description() {
    let description = EngineDescription::default();
    let error = plan_search(
        &description,
        &SearchRequest {
            position: start_position(),
            moves: Vec::new(),
            searchmoves: Vec::new(),
            multipv: MultiPv::default(),
            limit: SearchLimit::Infinite,
        },
    )
    .unwrap();
    assert_eq!(error.go, "go infinite");
    assert_eq!(description.options.len(), 0);
}
