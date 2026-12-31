//! Validates options and formats UCI commands from typed requests.

use std::time::Duration;

use kingfisher_app::run_engine::{
    Clock, EngineDescription, EngineError, EngineOption, OptionRejection, OptionValue, SearchLimit,
    SearchRequest,
};
use shakmaty::fen::Fen;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, EnPassantMode, Move, Position};

/// The commands and positions needed to run one search request.
pub(super) struct SearchPlan {
    /// Option commands sent before the search barrier.
    pub(super) options: Vec<String>,
    /// The `position` command.
    pub(super) position: String,
    /// The `go` command.
    pub(super) go: String,
    /// The position after all request moves, used to parse lines.
    pub(super) current: Chess,
}

/// Checks a search request and builds its commands without writing anything.
pub(super) fn plan_search(
    description: &EngineDescription,
    request: &SearchRequest,
) -> Result<SearchPlan, EngineError> {
    let current = apply_moves(&request.position, &request.moves)?;
    validate_searchmoves(&current, &request.searchmoves)?;
    let options = search_options(description, request)?;
    Ok(SearchPlan {
        options,
        position: position_command(request),
        go: go_command(request),
        current,
    })
}

fn apply_moves(start: &Chess, moves: &[Move]) -> Result<Chess, EngineError> {
    let mut current = start.clone();
    for mv in moves {
        current = current.play(*mv).map_err(|_| EngineError::InvalidRequest)?;
    }
    Ok(current)
}

fn validate_searchmoves(current: &Chess, searchmoves: &[Move]) -> Result<(), EngineError> {
    if searchmoves.iter().all(|mv| current.is_legal(*mv)) {
        Ok(())
    } else {
        Err(EngineError::InvalidRequest)
    }
}

fn search_options(
    description: &EngineDescription,
    request: &SearchRequest,
) -> Result<Vec<String>, EngineError> {
    let mut commands = Vec::new();
    if offered_check(description, "UCI_Chess960") {
        let value = if request.position.castles().mode().is_chess960() {
            "true"
        } else {
            "false"
        };
        commands.push(format_setoption("UCI_Chess960", value));
    }
    if offered_check(description, "UCI_ShowWDL") {
        commands.push(format_setoption("UCI_ShowWDL", "true"));
    }
    if let Some(EngineOption::Spin { min, max, .. }) = find_option(description, "MultiPV") {
        let value = i64::from(request.multipv.get());
        if value < *min || value > *max {
            return Err(rejected("MultiPV", OptionRejection::OutOfRange));
        }
        commands.push(format_setoption("MultiPV", &value.to_string()));
    }
    Ok(commands)
}

fn offered_check(description: &EngineDescription, name: &str) -> bool {
    matches!(
        find_option(description, name),
        Some(EngineOption::Check { .. })
    )
}

fn position_command(request: &SearchRequest) -> String {
    let fen = Fen::from_position(&request.position, EnPassantMode::Legal);
    let mode = request.position.castles().mode();
    let mut command = format!("position fen {fen}");
    if !request.moves.is_empty() {
        command.push_str(" moves");
        for mv in &request.moves {
            command.push(' ');
            command.push_str(&UciMove::from_move(*mv, mode).to_string());
        }
    }
    command
}

fn go_command(request: &SearchRequest) -> String {
    // Stockfish treats every token after `searchmoves` as another move, so
    // the limit must come before the move restriction.
    let mut command = String::from("go ");
    command.push_str(&limit_command(request.limit));
    append_searchmoves(&mut command, request);
    command
}

fn append_searchmoves(command: &mut String, request: &SearchRequest) {
    if request.searchmoves.is_empty() {
        return;
    }
    command.push_str(" searchmoves");
    let mode = request.position.castles().mode();
    for mv in &request.searchmoves {
        command.push(' ');
        command.push_str(&UciMove::from_move(*mv, mode).to_string());
    }
}

fn limit_command(limit: SearchLimit) -> String {
    match limit {
        SearchLimit::Infinite => "infinite".to_string(),
        SearchLimit::Depth(depth) => format!("depth {depth}"),
        SearchLimit::Nodes(nodes) => format!("nodes {nodes}"),
        SearchLimit::MoveTime(time) => format!("movetime {}", millis(time)),
        SearchLimit::Clock(clock) => clock_command(clock),
    }
}

fn clock_command(clock: Clock) -> String {
    let mut command = format!(
        "wtime {} btime {} winc {} binc {}",
        millis(clock.white),
        millis(clock.black),
        millis(clock.white_increment),
        millis(clock.black_increment)
    );
    if let Some(moves) = clock.moves_to_go {
        command.push_str(&format!(" movestogo {moves}"));
    }
    command
}

fn millis(duration: Duration) -> u128 {
    duration.as_millis()
}

/// Validates a full option list and formats the commands to send.
pub(super) fn option_commands(
    description: &EngineDescription,
    options: &[OptionValue],
) -> Result<Vec<String>, EngineError> {
    let mut commands = Vec::new();
    for value in options {
        let name = value.name();
        if !option_value_safe(value) {
            return Err(rejected(name, OptionRejection::InvalidText));
        }
        let Some(option) = find_option(description, name) else {
            continue;
        };
        validate_option_value(option, value).map_err(|reason| rejected(name, reason))?;
        commands.push(set_option_command(option.name(), value));
    }
    Ok(commands)
}

fn option_value_safe(value: &OptionValue) -> bool {
    let name = value.name();
    if name.trim().is_empty() || !is_safe_text(name) {
        return false;
    }
    match value {
        OptionValue::Combo { value, .. } | OptionValue::String { value, .. } => is_safe_text(value),
        OptionValue::Check { .. } | OptionValue::Spin { .. } | OptionValue::Button { .. } => true,
    }
}

fn validate_option_value(
    option: &EngineOption,
    value: &OptionValue,
) -> Result<(), OptionRejection> {
    match (option, value) {
        (EngineOption::Check { .. }, OptionValue::Check { .. }) => Ok(()),
        (EngineOption::Spin { min, max, .. }, OptionValue::Spin { value, .. }) => {
            if value < min || value > max {
                Err(OptionRejection::OutOfRange)
            } else {
                Ok(())
            }
        }
        (EngineOption::Combo { choices, .. }, OptionValue::Combo { value, .. }) => {
            if choices.iter().any(|choice| choice == value) {
                Ok(())
            } else {
                Err(OptionRejection::InvalidChoice)
            }
        }
        (EngineOption::String { .. }, OptionValue::String { .. }) => Ok(()),
        (EngineOption::Button { .. }, OptionValue::Button { .. }) => Ok(()),
        _ => Err(OptionRejection::WrongType),
    }
}

fn set_option_command(name: &str, value: &OptionValue) -> String {
    match value {
        OptionValue::Button { .. } => format!("setoption name {name}"),
        OptionValue::Check { value, .. } => {
            let value = if *value { "true" } else { "false" };
            format_setoption(name, value)
        }
        OptionValue::Spin { value, .. } => format_setoption(name, &value.to_string()),
        OptionValue::Combo { value, .. } | OptionValue::String { value, .. } => {
            format_setoption(name, value)
        }
    }
}

fn format_setoption(name: &str, value: &str) -> String {
    format!("setoption name {name} value {value}")
}

fn find_option<'a>(description: &'a EngineDescription, name: &str) -> Option<&'a EngineOption> {
    description
        .options
        .iter()
        .find(|option| option.name().eq_ignore_ascii_case(name))
}

fn rejected(name: &str, reason: OptionRejection) -> EngineError {
    EngineError::RejectedOption {
        name: name.to_string(),
        reason,
    }
}

/// Whether text is free of line breaks that could inject another command.
pub(super) fn is_safe_text(text: &str) -> bool {
    !text.contains(['\n', '\r'])
}
