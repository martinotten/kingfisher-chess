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
