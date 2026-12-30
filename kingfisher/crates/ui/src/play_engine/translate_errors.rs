//! Translated setup problems, game failures and results.

use kingfisher_app::play_engine::{
    BookError, BookFault, DrawReason, EngineFailure, GameResult, PlayError, SetupError, SetupField,
    SetupProblem, WinReason,
};
use kingfisher_app::run_engine::{EngineError, OptionRejection};
use shakmaty::Color;

use crate::report_problem::Problem;
use crate::translate_text::{Language, tr, tr_args};

/// The translated colour name.
pub(crate) fn colour_name(language: Language, color: Color) -> &'static str {
    match color {
        Color::White => tr!(language, "play.side.white"),
        Color::Black => tr!(language, "play.side.black"),
    }
}

/// The translated name of a setup field.
pub(crate) fn field_name(language: Language, field: SetupField) -> &'static str {
    match field {
        SetupField::FirstPlayer => tr!(language, "play.setup.field.first_player"),
        SetupField::SecondPlayer => tr!(language, "play.setup.field.second_player"),
        SetupField::FirstClock => tr!(language, "play.setup.field.first_clock"),
        SetupField::SecondClock => tr!(language, "play.setup.field.second_clock"),
        SetupField::StartPosition => tr!(language, "play.setup.field.start_position"),
        SetupField::OpeningBook => tr!(language, "play.setup.field.opening_book"),
        SetupField::Date => tr!(language, "play.setup.field.date"),
    }
}

/// Describes one wrong setup problem.
pub(crate) fn setup_problem_text(language: Language, problem: &SetupProblem) -> String {
    let text = match problem {
        SetupProblem::EngineNotInstalled => tr!(language, "play.setup.error.engine_not_installed"),
        SetupProblem::NameTooLong => tr!(language, "play.setup.error.name_too_long"),
        SetupProblem::ControlCharacter => tr!(language, "play.setup.error.control_character"),
        SetupProblem::EmptyEnginePath => tr!(language, "play.setup.error.empty_engine_path"),
        SetupProblem::InvalidOption => tr!(language, "play.setup.error.invalid_option"),
        SetupProblem::ZeroStrength => tr!(language, "play.setup.error.zero_strength"),
        SetupProblem::NotANumber => tr!(language, "play.setup.error.not_a_number"),
        SetupProblem::NumberTooLarge => tr!(language, "play.setup.error.number_too_large"),
        SetupProblem::InvalidClock(_) => tr!(language, "play.setup.error.invalid_clock"),
        SetupProblem::InvalidFen => tr!(language, "play.setup.error.invalid_fen"),
        SetupProblem::Chess960OutOfRange => tr!(language, "play.setup.error.chess960_out_of_range"),
        SetupProblem::EmptyDate => tr!(language, "play.setup.error.empty_date"),
        SetupProblem::EmptyBookPath => tr!(language, "play.setup.error.empty_book_path"),
        SetupProblem::UnsupportedBookFormat => {
            tr!(language, "play.setup.error.unsupported_book_format")
        }
        SetupProblem::ZeroMaxPlies => tr!(language, "play.setup.error.zero_max_plies"),
        SetupProblem::MissingOpeningBook => tr!(language, "play.setup.error.missing_opening_book"),
        SetupProblem::BookDoesNotDefineStart => {
            tr!(language, "play.setup.error.book_does_not_define_start")
        }
        SetupProblem::BookIsStartOnly => tr!(language, "play.setup.error.book_is_start_only"),
        SetupProblem::ClockRequiredForTimeControl => {
            tr!(language, "play.setup.error.clock_required_for_time_control")
        }
    };
    text.to_owned()
}

/// Describes a setup error with its field and problem.
pub(crate) fn setup_error_text(language: Language, error: &SetupError) -> String {
    let field = field_name(language, error.field);
    let problem = setup_problem_text(language, &error.problem);
    tr_args!(
        language,
        "play.setup.problem",
        "field" => field,
        "problem" => problem
    )
}

/// Describes why the last start attempt failed at its field.
pub(crate) fn setup_failure_text(
    language: Language,
    reason: &kingfisher_app::play_engine::StartFailureReason,
) -> String {
    use kingfisher_app::play_engine::StartFailureReason;
    match reason {
        StartFailureReason::Setup(problem) => setup_problem_text(language, problem),
        StartFailureReason::Book(fault) => book_fault_text(language, fault),
        StartFailureReason::Engine { side, error } => {
            let side = colour_name(language, *side);
            tr_args!(
                language,
                "play.error.engine_start",
                "side" => side,
                "reason" => engine_error_message(language, error)
            )
        }
    }
}

fn engine_error_message(language: Language, error: &EngineError) -> String {
    match error {
        EngineError::NotFound(path) => tr_args!(
            language,
            "analysis.error.not_found",
            "path" => path.display().to_string()
        ),
        EngineError::NotExecutable(path) => tr_args!(
            language,
            "analysis.error.not_executable",
            "path" => path.display().to_string()
        ),
        EngineError::NotAnEngine => tr!(language, "analysis.error.not_an_engine").to_owned(),
        EngineError::Cancelled => tr!(language, "analysis.error.cancelled").to_owned(),
        EngineError::Silent => tr!(language, "analysis.error.silent").to_owned(),
        EngineError::Crashed { .. } => tr!(language, "analysis.error.crashed").to_owned(),
        EngineError::RejectedOption { name, reason } => {
            let reason_text = match reason {
                OptionRejection::WrongType => tr!(language, "analysis.rejection.wrong_type"),
                OptionRejection::OutOfRange => tr!(language, "analysis.rejection.out_of_range"),
                OptionRejection::InvalidChoice => {
                    tr!(language, "analysis.rejection.invalid_choice")
                }
                OptionRejection::InvalidText => tr!(language, "analysis.rejection.invalid_text"),
            };
            let name = name.clone();
            tr_args!(
                language,
                "analysis.error.rejected_option",
                "name" => name,
                "reason" => reason_text
            )
        }
        EngineError::InvalidRequest => tr!(language, "analysis.error.invalid_request").to_owned(),
    }
}

fn book_fault_text(language: Language, fault: &BookFault) -> String {
    match fault {
        BookFault::Missing(path) => tr_args!(
            language,
            "play.engine_failure.book.missing",
            "path" => path.display().to_string()
        ),
        BookFault::Empty(path) => tr_args!(
            language,
            "play.engine_failure.book.empty",
            "path" => path.display().to_string()
        ),
        BookFault::Broken { path, entry } => tr_args!(
            language,
            "play.engine_failure.book.broken",
            "path" => path.display().to_string(),
            "entry" => entry.to_string()
        ),
        BookFault::IllegalMove { path, entry } => tr_args!(
            language,
            "play.engine_failure.book.illegal_move",
            "path" => path.display().to_string(),
            "entry" => entry.to_string()
        ),
        BookFault::Unreadable(path) => tr_args!(
            language,
            "play.engine_failure.book.unreadable",
            "path" => path.display().to_string()
        ),
    }
}

/// Describes why an engine failed during play.
pub(crate) fn engine_failure_text(language: Language, failure: &EngineFailure) -> String {
    match failure {
        EngineFailure::NoMove => tr!(language, "play.engine_failure.no_move").to_owned(),
        EngineFailure::IllegalMove { text } => {
            let text = text.clone();
            tr_args!(language, "play.engine_failure.illegal_move", "text" => text)
        }
        EngineFailure::Engine(error) => engine_error_message(language, error),
        EngineFailure::Book(fault) => book_fault_text(language, fault),
        EngineFailure::Unavailable => tr!(language, "play.engine_failure.unavailable").to_owned(),
    }
}

fn book_error_text(language: Language, error: &BookError) -> String {
    match error {
        BookError::NotFound(path) => tr_args!(
            language,
            "play.engine_failure.book.missing",
            "path" => path.display().to_string()
        ),
        BookError::Empty(path) => tr_args!(
            language,
            "play.engine_failure.book.empty",
            "path" => path.display().to_string()
        ),
        BookError::BrokenEntry { path, entry, .. } => tr_args!(
            language,
            "play.engine_failure.book.broken",
            "path" => path.display().to_string(),
            "entry" => entry.to_string()
        ),
        BookError::IllegalMove { path, entry } => tr_args!(
            language,
            "play.engine_failure.book.illegal_move",
            "path" => path.display().to_string(),
            "entry" => entry.to_string()
        ),
        BookError::IsDirectory(path)
        | BookError::NotAFile(path)
        | BookError::PermissionDenied(path)
        | BookError::Io { path, .. }
        | BookError::NotUtf8(path)
        | BookError::UnsupportedFormat(path)
        | BookError::PolyglotSize { path, .. }
        | BookError::NotPolyglot(path)
        | BookError::NoStartPosition(path) => tr_args!(
            language,
            "play.engine_failure.book.unreadable",
            "path" => path.display().to_string()
        ),
    }
}

/// Describes a failed play action with what to do next.
pub(crate) fn play_error_problem(language: Language, error: &PlayError) -> Problem {
    match error {
        PlayError::Setup(setup) => Problem::new(
            tr_args!(
                language,
                "play.error.setup",
                "problem" => setup_error_text(language, setup)
            ),
            tr!(language, "play.error.action.check_fields"),
        ),
        PlayError::Book(book) => Problem::new(
            book_error_text(language, book),
            tr!(language, "play.error.action.check_book"),
        ),
        PlayError::EngineStart { side, source } => {
            let side = colour_name(language, *side);
            Problem::new(
                tr_args!(
                    language,
                    "play.error.engine_start",
                    "side" => side,
                    "reason" => engine_error_message(language, source)
                ),
                tr!(language, "play.error.action.check_engine"),
            )
        }
        PlayError::Clock(_) => fixed(
            tr!(language, "play.error.clock"),
            tr!(language, "play.error.action.continue"),
        ),
        PlayError::Edit(_) => fixed(
            tr!(language, "play.error.edit"),
            tr!(language, "play.error.action.retry"),
        ),
        PlayError::StartCancelled => fixed(
            tr!(language, "play.error.start_cancelled"),
            tr!(language, "play.error.action.retry"),
        ),
        _ => play_state_error_problem(language, error),
    }
}

fn fixed(message: &'static str, action: &'static str) -> Problem {
    Problem::new(message.to_owned(), action)
}

fn play_state_error_problem(language: Language, error: &PlayError) -> Problem {
    let (message, action) = match error {
        PlayError::NotStarted => (
            tr!(language, "play.error.not_started"),
            tr!(language, "play.error.action.retry"),
        ),
        PlayError::AlreadyStarted => (
            tr!(language, "play.error.already_started"),
            tr!(language, "play.error.action.continue"),
        ),
        PlayError::GameOver => (
            tr!(language, "play.error.game_over"),
            tr!(language, "play.error.action.continue"),
        ),
        PlayError::NotPlayersTurn => (
            tr!(language, "play.error.not_players_turn"),
            tr!(language, "play.error.action.continue"),
        ),
        PlayError::NotEngineTurn => (
            tr!(language, "play.error.not_engine_turn"),
            tr!(language, "play.error.action.continue"),
        ),
        PlayError::EnginePaused => (
            tr!(language, "play.error.engine_paused"),
            tr!(language, "play.error.action.choose_failure"),
        ),
        PlayError::IllegalMove => (
            tr!(language, "play.error.illegal_move"),
            tr!(language, "play.error.action.retry"),
        ),
        PlayError::InvalidPremove => (
            tr!(language, "play.error.invalid_premove"),
            tr!(language, "play.error.action.retry"),
        ),
        _ => return other_play_error_problem(language, error),
    };
    fixed(message, action)
}

fn other_play_error_problem(language: Language, error: &PlayError) -> Problem {
    let (message, action) = match error {
        PlayError::PremoveNotAllowed => (
            tr!(language, "play.error.premove_not_allowed"),
            tr!(language, "play.error.action.continue"),
        ),
        PlayError::NoPremove => (
            tr!(language, "play.error.no_premove"),
            tr!(language, "play.error.action.continue"),
        ),
        PlayError::NoEngineFailure => (
            tr!(language, "play.error.no_engine_failure"),
            tr!(language, "play.error.action.continue"),
        ),
        PlayError::StaleBackground { .. } => (
            tr!(language, "play.error.stale"),
            tr!(language, "play.error.action.continue"),
        ),
        _ => return draw_or_takeback_problem(language, error),
    };
    fixed(message, action)
}

fn draw_or_takeback_problem(language: Language, error: &PlayError) -> Problem {
    let (message, action) = match error {
        PlayError::DrawOfferNotAllowed => (
            tr!(language, "play.error.draw_offer_not_allowed"),
            tr!(language, "play.error.action.continue"),
        ),
        PlayError::DrawOfferPending => (
            tr!(language, "play.error.draw_offer_pending"),
            tr!(language, "play.error.action.continue"),
        ),
        PlayError::NoDrawOffer => (
            tr!(language, "play.error.no_draw_offer"),
            tr!(language, "play.error.action.continue"),
        ),
        PlayError::CannotAcceptOwnDrawOffer => (
            tr!(language, "play.error.cannot_accept_own"),
            tr!(language, "play.error.action.continue"),
        ),
        PlayError::NothingToTakeBack => (
            tr!(language, "play.error.nothing_to_take_back"),
            tr!(language, "play.error.action.continue"),
        ),
        PlayError::TakebackOutOfRange { .. } => (
            tr!(language, "play.error.takeback_out_of_range"),
            tr!(language, "play.error.action.continue"),
        ),
        PlayError::NotSideToMove { .. } => (
            tr!(language, "play.error.not_side_to_move"),
            tr!(language, "play.error.action.continue"),
        ),
        PlayError::DrawNotClaimable => (
            tr!(language, "play.error.draw_not_claimable"),
            tr!(language, "play.error.action.continue"),
        ),
        _ => (
            tr!(language, "play.error.history"),
            tr!(language, "play.error.action.retry"),
        ),
    };
    fixed(message, action)
}

/// The translated outcome of a finished game.
pub(crate) fn result_outcome_text(language: Language, result: GameResult) -> &'static str {
    match result {
        GameResult::WhiteWins(_) => tr!(language, "play.result.white_wins"),
        GameResult::BlackWins(_) => tr!(language, "play.result.black_wins"),
        GameResult::Draw(_) => tr!(language, "play.result.draw"),
        GameResult::Aborted => tr!(language, "play.result.aborted"),
    }
}

/// The translated reason of a finished game.
pub(crate) fn result_reason_text(language: Language, result: GameResult) -> &'static str {
    match result {
        GameResult::WhiteWins(reason) | GameResult::BlackWins(reason) => {
            win_reason_text(language, reason)
        }
        GameResult::Draw(reason) => draw_reason_text(language, reason),
        GameResult::Aborted => tr!(language, "play.reason.aborted_detail"),
    }
}

fn win_reason_text(language: Language, reason: WinReason) -> &'static str {
    match reason {
        WinReason::Checkmate => tr!(language, "play.reason.checkmate"),
        WinReason::Timeout => tr!(language, "play.reason.timeout"),
        WinReason::Resignation => tr!(language, "play.reason.resignation"),
        WinReason::Abandonment => tr!(language, "play.reason.abandonment"),
        WinReason::IllegalMove => tr!(language, "play.reason.illegal_move"),
    }
}

pub(crate) fn draw_reason_text(language: Language, reason: DrawReason) -> &'static str {
    match reason {
        DrawReason::Stalemate => tr!(language, "play.reason.stalemate"),
        DrawReason::InsufficientMaterial => tr!(language, "play.reason.insufficient_material"),
        DrawReason::ThreefoldRepetition => tr!(language, "play.reason.threefold"),
        DrawReason::FivefoldRepetition => tr!(language, "play.reason.fivefold"),
        DrawReason::FiftyMoveRule => tr!(language, "play.reason.fifty"),
        DrawReason::SeventyFiveMoveRule => tr!(language, "play.reason.seventy_five"),
        DrawReason::Agreement => tr!(language, "play.reason.agreement"),
        DrawReason::TimeoutCannotMate => tr!(language, "play.reason.timeout_cannot_mate"),
    }
}
