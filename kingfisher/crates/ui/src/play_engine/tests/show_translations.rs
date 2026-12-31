//! Tests for translations.

use super::*;

#[test]
fn error_translation_covers_play_errors_failures_and_results() {
    use kingfisher_app::play_engine::{
        BookError, BookFault, DrawReason, EngineFailure, PlayError, SetupError,
    };
    use kingfisher_app::run_engine::OptionRejection;
    let path = std::path::PathBuf::from("book.bin");
    let failures = vec![
        EngineFailure::NoMove,
        EngineFailure::IllegalMove {
            text: "e2e5".into(),
        },
        EngineFailure::Engine(EngineError::NotFound(path.clone())),
        EngineFailure::Engine(EngineError::NotExecutable(path.clone())),
        EngineFailure::Engine(EngineError::NotAnEngine),
        EngineFailure::Engine(EngineError::Cancelled),
        EngineFailure::Engine(EngineError::Silent),
        EngineFailure::Engine(EngineError::Crashed {
            stderr: vec![],
            stdout: vec![],
        }),
        EngineFailure::Engine(EngineError::RejectedOption {
            name: "Threads".into(),
            reason: OptionRejection::WrongType,
        }),
        EngineFailure::Engine(EngineError::RejectedOption {
            name: "Threads".into(),
            reason: OptionRejection::OutOfRange,
        }),
        EngineFailure::Engine(EngineError::RejectedOption {
            name: "Threads".into(),
            reason: OptionRejection::InvalidChoice,
        }),
        EngineFailure::Engine(EngineError::RejectedOption {
            name: "Threads".into(),
            reason: OptionRejection::InvalidText,
        }),
        EngineFailure::Engine(EngineError::InvalidRequest),
        EngineFailure::Book(BookFault::Missing(path.clone())),
        EngineFailure::Book(BookFault::Empty(path.clone())),
        EngineFailure::Book(BookFault::Broken {
            path: path.clone(),
            entry: 2,
        }),
        EngineFailure::Book(BookFault::IllegalMove {
            path: path.clone(),
            entry: 3,
        }),
        EngineFailure::Book(BookFault::Unreadable(path.clone())),
        EngineFailure::Unavailable,
    ];
    for failure in &failures {
        for language in [Language::English, Language::German] {
            assert!(!engine_failure_text(language, failure).is_empty());
        }
    }
    let book_errors = vec![
        BookError::NotFound(path.clone()),
        BookError::Empty(path.clone()),
        BookError::BrokenEntry {
            path: path.clone(),
            entry: 1,
            problem: kingfisher_app::play_engine::BookEntryProblem::InvalidGame,
        },
        BookError::IllegalMove {
            path: path.clone(),
            entry: 2,
        },
        BookError::IsDirectory(path.clone()),
        BookError::NotAFile(path.clone()),
        BookError::PermissionDenied(path.clone()),
        BookError::Io {
            path: path.clone(),
            source: std::io::Error::other("x"),
        },
        BookError::NotUtf8(path.clone()),
        BookError::UnsupportedFormat(path.clone()),
        BookError::PolyglotSize {
            path: path.clone(),
            size: 17,
        },
        BookError::NotPolyglot(path.clone()),
        BookError::NoStartPosition(path),
    ];
    let setup_error = SetupError {
        field: SetupField::FirstPlayer,
        problem: SetupProblem::NameTooLong,
    };
    let errors = vec![
        PlayError::Setup(setup_error),
        PlayError::StartCancelled,
        PlayError::EngineStart {
            side: Color::White,
            source: EngineError::Silent,
        },
        PlayError::NotStarted,
        PlayError::AlreadyStarted,
        PlayError::GameOver,
        PlayError::NotPlayersTurn,
        PlayError::NotEngineTurn,
        PlayError::EnginePaused,
        PlayError::IllegalMove,
        PlayError::InvalidPremove,
        PlayError::PremoveNotAllowed,
        PlayError::NoPremove,
        PlayError::DrawOfferNotAllowed,
        PlayError::DrawOfferPending,
        PlayError::NoDrawOffer,
        PlayError::CannotAcceptOwnDrawOffer,
        PlayError::NothingToTakeBack,
        PlayError::TakebackOutOfRange {
            target: 1,
            moves: 2,
            minimum: 0,
        },
        PlayError::NotSideToMove { side: Color::White },
        PlayError::DrawNotClaimable,
        PlayError::NoEngineFailure,
        PlayError::History,
        PlayError::Clock(kingfisher_app::play_engine::ClockError::InvalidControl),
        PlayError::Edit(kingfisher_domain::edit_tree::EditError::RootNotRemovable),
    ];
    for error in &errors {
        let problem = play_error_problem(Language::English, error);
        assert!(!problem.message.is_empty());
        assert!(!problem.action.is_empty());
        assert!(
            !play_error_problem(Language::German, error)
                .message
                .is_empty()
        );
    }
    for reason in [
        StartFailureReason::Setup(SetupProblem::NameTooLong),
        StartFailureReason::Book(BookFault::Broken {
            path: std::path::PathBuf::from("book.bin"),
            entry: 2,
        }),
        StartFailureReason::Engine {
            side: Color::Black,
            error: EngineError::Silent,
        },
    ] {
        for language in [Language::English, Language::German] {
            assert!(!setup_failure_text(language, &reason).is_empty());
        }
    }
    for book in book_errors {
        let error = PlayError::Book(book);
        assert!(
            !play_error_problem(Language::English, &error)
                .message
                .is_empty()
        );
        assert!(
            !play_error_problem(Language::German, &error)
                .message
                .is_empty()
        );
    }
    let results = [
        GameResult::WhiteWins(WinReason::Checkmate),
        GameResult::WhiteWins(WinReason::Timeout),
        GameResult::WhiteWins(WinReason::Resignation),
        GameResult::WhiteWins(WinReason::Abandonment),
        GameResult::BlackWins(WinReason::IllegalMove),
        GameResult::Draw(DrawReason::Stalemate),
        GameResult::Draw(DrawReason::InsufficientMaterial),
        GameResult::Draw(DrawReason::ThreefoldRepetition),
        GameResult::Draw(DrawReason::FivefoldRepetition),
        GameResult::Draw(DrawReason::FiftyMoveRule),
        GameResult::Draw(DrawReason::SeventyFiveMoveRule),
        GameResult::Draw(DrawReason::Agreement),
        GameResult::Draw(DrawReason::TimeoutCannotMate),
        GameResult::Aborted,
    ];
    for result in results {
        for language in [Language::English, Language::German] {
            assert!(!result_outcome_text(language, result).is_empty());
            assert!(!result_reason_text(language, result).is_empty());
        }
    }
    assert!(command_enabled(
        CommandId::CancelPremove,
        Some(&running_with_premove())
    ));
    assert!(command_enabled(
        CommandId::RestartEngine,
        Some(&paused_game())
    ));
}

fn assert_play_problem(error: &PlayError, message: &str, action: &str) {
    let problem = play_error_problem(Language::English, error);
    assert_eq!(problem.message, message);
    assert_eq!(problem.action, action);
}

#[test]
fn stale_background_reply_has_its_own_message() {
    use kingfisher_app::play_engine::{PlayError, SearchToken};
    let error = PlayError::StaleBackground {
        token: SearchToken::new(7),
    };
    assert_play_problem(
        &error,
        "An outdated engine reply was ignored.",
        "Continue playing.",
    );
}

#[test]
fn book_failure_messages_are_exact() {
    use kingfisher_app::play_engine::{BookError, BookFault, EngineFailure, PlayError};
    let path = std::path::PathBuf::from("book.bin");
    let faults = [
        (
            BookFault::Missing(path.clone()),
            "The opening book is missing: book.bin",
        ),
        (
            BookFault::Empty(path.clone()),
            "The opening book is empty: book.bin",
        ),
        (
            BookFault::Broken {
                path: path.clone(),
                entry: 2,
            },
            "The opening book book.bin has a broken entry at 2.",
        ),
        (
            BookFault::IllegalMove {
                path: path.clone(),
                entry: 3,
            },
            "The opening book book.bin has an illegal move at entry 3.",
        ),
        (
            BookFault::Unreadable(path.clone()),
            "The opening book book.bin cannot be read.",
        ),
    ];
    for (fault, expected) in &faults {
        assert_eq!(
            engine_failure_text(Language::English, &EngineFailure::Book(fault.clone())),
            *expected
        );
        assert_eq!(
            setup_failure_text(Language::English, &StartFailureReason::Book(fault.clone())),
            *expected
        );
    }
    let unreadable = "The opening book book.bin cannot be read.";
    let book_errors = [
        (BookError::NotFound(path.clone()), faults[0].1),
        (BookError::Empty(path.clone()), faults[1].1),
        (
            BookError::BrokenEntry {
                path: path.clone(),
                entry: 1,
                problem: kingfisher_app::play_engine::BookEntryProblem::InvalidGame,
            },
            "The opening book book.bin has a broken entry at 1.",
        ),
        (
            BookError::IllegalMove {
                path: path.clone(),
                entry: 2,
            },
            "The opening book book.bin has an illegal move at entry 2.",
        ),
        (BookError::IsDirectory(path.clone()), unreadable),
        (BookError::NotAFile(path.clone()), unreadable),
        (BookError::PermissionDenied(path.clone()), unreadable),
        (
            BookError::Io {
                path: path.clone(),
                source: std::io::Error::other("x"),
            },
            unreadable,
        ),
        (BookError::NotUtf8(path.clone()), unreadable),
        (BookError::UnsupportedFormat(path.clone()), unreadable),
        (
            BookError::PolyglotSize {
                path: path.clone(),
                size: 17,
            },
            unreadable,
        ),
        (BookError::NotPolyglot(path.clone()), unreadable),
        (BookError::NoStartPosition(path), unreadable),
    ];
    for (book, expected) in book_errors {
        assert_play_problem(
            &PlayError::Book(book),
            expected,
            "Check the opening book file and try again.",
        );
    }
}

#[test]
fn setup_start_clock_and_edit_error_messages_are_exact() {
    use kingfisher_app::play_engine::{PlayError, SetupError};
    let setup = SetupError {
        field: SetupField::FirstPlayer,
        problem: SetupProblem::NameTooLong,
    };
    let cases: [(PlayError, &str, &str); 7] = [
        (
            PlayError::Setup(setup),
            "The game could not start: First side: The name may have at most 256 characters.",
            "Check the highlighted fields and try again.",
        ),
        (
            PlayError::EngineStart {
                side: Color::White,
                source: EngineError::Silent,
            },
            "The White engine could not start: The engine did not answer in time.",
            "Install an engine or choose another one.",
        ),
        (
            PlayError::Clock(kingfisher_app::play_engine::ClockError::InvalidControl),
            "The clock rejected that action.",
            "Continue playing.",
        ),
        (
            PlayError::Edit(kingfisher_domain::edit_tree::EditError::RootNotRemovable),
            "The game could not be changed.",
            "Try again.",
        ),
        (
            PlayError::StartCancelled,
            "Starting the game was cancelled.",
            "Try again.",
        ),
        (
            PlayError::NotStarted,
            "The game has not started yet.",
            "Try again.",
        ),
        (
            PlayError::AlreadyStarted,
            "The game has already started.",
            "Continue playing.",
        ),
    ];
    for (error, message, action) in cases {
        assert_play_problem(&error, message, action);
    }
}

#[test]
fn state_premove_and_draw_error_messages_are_exact() {
    use kingfisher_app::play_engine::PlayError;
    let cases: [(PlayError, &str, &str); 14] = [
        (
            PlayError::GameOver,
            "The game is already over.",
            "Continue playing.",
        ),
        (
            PlayError::NotPlayersTurn,
            "It is not your turn.",
            "Continue playing.",
        ),
        (
            PlayError::NotEngineTurn,
            "It is not the engine's turn.",
            "Continue playing.",
        ),
        (
            PlayError::EnginePaused,
            "Restart or end the failed engine first.",
            "Restart the engine or end the game.",
        ),
        (
            PlayError::IllegalMove,
            "That move is not legal.",
            "Try again.",
        ),
        (
            PlayError::InvalidPremove,
            "A premove must be a normal move.",
            "Try again.",
        ),
        (
            PlayError::PremoveNotAllowed,
            "A premove is only possible while the engine is thinking.",
            "Continue playing.",
        ),
        (
            PlayError::NoPremove,
            "There is no premove to cancel.",
            "Continue playing.",
        ),
        (
            PlayError::NoEngineFailure,
            "No engine failure needs a decision.",
            "Continue playing.",
        ),
        (
            PlayError::DrawOfferNotAllowed,
            "A draw offer needs two people at the board.",
            "Continue playing.",
        ),
        (
            PlayError::DrawOfferPending,
            "A draw offer is already pending.",
            "Continue playing.",
        ),
        (
            PlayError::NoDrawOffer,
            "There is no draw offer to accept.",
            "Continue playing.",
        ),
        (
            PlayError::CannotAcceptOwnDrawOffer,
            "You cannot accept your own draw offer.",
            "Continue playing.",
        ),
        (
            PlayError::NothingToTakeBack,
            "There is nothing to take back.",
            "Continue playing.",
        ),
    ];
    for (error, message, action) in cases {
        assert_play_problem(&error, message, action);
    }
    let more: [(PlayError, &str); 4] = [
        (
            PlayError::TakebackOutOfRange {
                target: 1,
                moves: 2,
                minimum: 0,
            },
            "That takeback is not possible.",
        ),
        (
            PlayError::NotSideToMove { side: Color::White },
            "Only the side to move can claim a draw.",
        ),
        (PlayError::DrawNotClaimable, "No draw can be claimed here."),
        (PlayError::History, "The game history is inconsistent."),
    ];
    for (error, message) in more {
        let action = if matches!(error, PlayError::History) {
            "Try again."
        } else {
            "Continue playing."
        };
        assert_play_problem(&error, message, action);
    }
}
