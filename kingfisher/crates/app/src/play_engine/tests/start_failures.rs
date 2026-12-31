//! Tests for start failures.

use super::*;

#[tokio::test]
async fn start_failures_return_to_the_form_at_the_right_field() {
    let mut tab = PlayTab::new(PlaySettings::default(), Vec::new());
    tab.apply(
        &PlayAction::EditSetup(SetupEdit::UseEngine {
            side: SideSlot::First,
            binary: Some(EngineBinary::new("/gone")),
        }),
        Timestamp(0),
        "2026.12.30",
    )
    .unwrap();
    let effects = tab
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    assert!(effects.start.is_none());
    let PlayScreen::Setup(view) = tab.snapshot(Timestamp(0)).screen else {
        panic!("setup expected");
    };
    let failure = view.failure.expect("start failure");
    assert_eq!(failure.field, SetupField::FirstPlayer);
    assert_eq!(
        failure.reason,
        StartFailureReason::Setup(SetupProblem::EngineNotInstalled)
    );

    let mut tab = PlayTab::new(PlaySettings::default(), engine_choices());
    let effects = tab
        .apply(&PlayAction::StartGame, Timestamp(0), "2026.12.30")
        .unwrap();
    let start = effects.start.unwrap();
    let deps = PlayDeps::new(
        Arc::new(NoopLauncher),
        Arc::new(FakeBooks::default()),
        tokio::runtime::Handle::current(),
        RandomSource::seeded(7),
    );
    let error = PlayGame::start_with_cancel(start.setup, deps, Timestamp(0), &start.cancel)
        .await
        .err()
        .unwrap();
    let finished = tab.finish_start(start.session, Err(error), Timestamp(0));
    assert!(!finished.accepted);
    let PlayScreen::Setup(view) = tab.snapshot(Timestamp(0)).screen else {
        panic!("setup expected");
    };
    let failure = view.failure.expect("engine start failure");
    assert_eq!(failure.field, SetupField::SecondPlayer);
    assert!(matches!(
        failure.reason,
        StartFailureReason::Engine {
            side: Color::Black,
            ..
        }
    ));
}

#[test]
fn start_failure_maps_every_colour_choice_and_error_kind_to_its_field() {
    use super::super::locate_failure_field::start_failure;
    let mut form = SetupForm::default();
    let setup_error = SetupError {
        field: SetupField::FirstClock,
        problem: SetupProblem::NotANumber,
    };
    assert_eq!(
        start_failure(PlayError::Setup(setup_error), &form),
        Some(StartFailure {
            field: SetupField::FirstClock,
            reason: StartFailureReason::Setup(SetupProblem::NotANumber),
        })
    );
    assert_eq!(
        start_failure(
            PlayError::Book(BookError::NotFound(PathBuf::from("book.bin"))),
            &form
        ),
        Some(StartFailure {
            field: SetupField::OpeningBook,
            reason: StartFailureReason::Book(BookFault::Missing(PathBuf::from("book.bin"))),
        })
    );
    assert_eq!(start_failure(PlayError::GameOver, &form), None);
    assert_eq!(
        start_failure(PlayError::StartFailed, &form),
        Some(StartFailure {
            field: SetupField::FirstPlayer,
            reason: StartFailureReason::StartFailed,
        })
    );
    assert_eq!(
        start_failure(
            PlayError::EngineStart {
                side: Color::White,
                source: EngineError::Silent,
            },
            &form
        )
        .unwrap()
        .field,
        SetupField::FirstPlayer
    );
    assert_eq!(
        start_failure(
            PlayError::EngineStart {
                side: Color::Black,
                source: EngineError::Silent,
            },
            &form
        )
        .unwrap()
        .field,
        SetupField::SecondPlayer
    );
    form.apply(SetupEdit::SetColours(ColourChoice::FirstBlack));
    assert_eq!(
        start_failure(
            PlayError::EngineStart {
                side: Color::White,
                source: EngineError::Silent,
            },
            &form
        )
        .unwrap()
        .field,
        SetupField::SecondPlayer
    );
    assert_eq!(
        start_failure(
            PlayError::EngineStart {
                side: Color::Black,
                source: EngineError::Silent,
            },
            &form
        )
        .unwrap()
        .field,
        SetupField::FirstPlayer
    );
    form.apply(SetupEdit::SetColours(ColourChoice::Random));
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/a")),
    });
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::Second,
        binary: Some(EngineBinary::new("/b")),
    });
    assert_eq!(
        start_failure(
            PlayError::EngineStart {
                side: Color::White,
                source: EngineError::NotFound(PathBuf::from("/a")),
            },
            &form
        )
        .unwrap()
        .field,
        SetupField::FirstPlayer
    );
    assert_eq!(
        start_failure(
            PlayError::EngineStart {
                side: Color::White,
                source: EngineError::NotExecutable(PathBuf::from("/b")),
            },
            &form
        )
        .unwrap()
        .field,
        SetupField::SecondPlayer
    );
    assert_eq!(
        start_failure(
            PlayError::EngineStart {
                side: Color::White,
                source: EngineError::NotFound(PathBuf::from("/c")),
            },
            &form
        )
        .unwrap()
        .field,
        SetupField::FirstPlayer
    );
    assert_eq!(
        start_failure(
            PlayError::EngineStart {
                side: Color::White,
                source: EngineError::Silent,
            },
            &form
        )
        .unwrap()
        .field,
        SetupField::FirstPlayer
    );
}
