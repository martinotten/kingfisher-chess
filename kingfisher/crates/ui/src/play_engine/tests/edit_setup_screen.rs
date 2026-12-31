//! Tests for setup screen.

use super::*;
use gpui::{
    AppContext as _, Context, InteractiveElement, IntoElement, ParentElement, Render, Styled,
    Window, div,
};

#[gpui::test]
async fn setup_shows_fields_explains_errors_and_keeps_start_pressable(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "Set up a game",
            "White",
            "Black",
            "Colours",
            "Random colours",
            "Swap colours",
            "Clock",
            "Different clocks",
            "Starting position",
            "Opening book",
            "Start game",
        ],
    );
    for id in [
        "play-first-name-wrap",
        "play-second-name-wrap",
        "play-first-clock-initial-wrap",
        "play-first-clock-increment-wrap",
        "play-start-game",
    ] {
        assert!(visual.debug_bounds(leak(id)).is_some(), "missing {id}");
    }
    let button = bounds(visual, "play-start-game");
    let area = bounds(visual, "play-start-area");
    assert!(button.size.width < area.size.width);
    assert!(f32::from(button.size.width) < 220.0);
    type_into(visual, "play-first-name-wrap", "");
    assert!(setup_view(&fixture).problems.is_empty());
    let tree = a11y(visual);
    assert!(!tree.contains("Enter a name."));
    type_into(visual, "play-first-clock-initial-wrap", "x");
    assert_eq!(
        view_field_problem(&fixture, SetupField::FirstClock),
        Some(SetupProblem::NotANumber)
    );
    let tree = a11y(visual);
    assert_contains(&tree, &["Enter a number."]);
    fixture.view.read_with(visual, |view, _| {
        assert!(
            view.commands(Language::English)
                .iter()
                .any(|item| item.id == CommandId::StartGame && item.enabled)
        )
    });
    click(visual, "play-start-game");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::StartGame))
    );
    assert!(visual.debug_bounds("play-start-summary").is_some());
    assert!(visual.debug_bounds("play-failure-first-clock").is_some());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &["Cannot start yet:", "First clock: Enter a number."],
    );
    type_into(visual, "play-first-clock-initial-wrap", "3");
    assert!(visual.debug_bounds("play-error-first-clock").is_none());
    click(visual, "play-start-game");
    assert!(visual.debug_bounds("play-starting").is_some());
}

#[gpui::test]
async fn setup_without_engines_says_so_and_offers_install(cx: &mut TestAppContext) {
    let mut snapshot = default_setup();
    snapshot.engines.clear();
    let (fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["No chess engine is installed.", "Install engine"]);
    click(visual, "play-install-engine");
    assert_eq!(
        fixture.events.borrow().as_slice(),
        &[PlayEvent::InstallEngine]
    );
    click(visual, "play-first-engine");
    assert_eq!(
        view_field_problem(&fixture, SetupField::FirstPlayer),
        Some(SetupProblem::EmptyEnginePath)
    );
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &["No engine selected", "Choose an installed engine."],
    );
    click(visual, "play-start-game");
    assert!(
        visual.debug_bounds("play-start-summary").is_some(),
        "{}",
        a11y(visual)
    );
    assert!(visual.debug_bounds("play-failure-first-player").is_some());
    click(visual, "play-first-person");
    click(visual, "play-start-game");
    assert!(visual.debug_bounds("play-starting").is_some());
    assert_eq!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .filter(|action| matches!(action, PlayAction::StartGame))
            .count(),
        2
    );
}

#[gpui::test]
async fn setup_controls_apply_edits_and_show_field_problems(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    click(visual, "play-colours-swap");
    assert_eq!(setup_form(&fixture).colours, ColourChoice::FirstBlack);
    let tree = a11y(visual);
    assert!(tree.contains("\"label\": \"White\""));
    assert!(tree.contains("\"label\": \"Black\""));
    click(visual, "play-colours-random");
    assert_eq!(setup_form(&fixture).colours, ColourChoice::Random);
    let tree = a11y(visual);
    assert_contains(&tree, &["Player 1", "Player 2"]);
    type_into(visual, "play-first-name-wrap", "One");
    click(visual, "play-colours-swap");
    assert_eq!(setup_form(&fixture).second.name, "One");
    click(visual, "play-colours-random");
    assert_eq!(setup_form(&fixture).colours, ColourChoice::FirstWhite);
    click(visual, "play-first-engine");
    {
        let form = setup_form(&fixture);
        let PlayerForm::Engine { binary, .. } = &form.first.player else {
            panic!("engine expected");
        };
        assert_eq!(
            binary.as_ref().map(|item| item.path.as_path()),
            Some(std::path::Path::new("/engines/stockfish"))
        );
    }
    click(visual, "play-first-engine-1");
    click(visual, "play-first-strength-nodes");
    type_into(visual, "play-first-strength-wrap", "500");
    click(visual, "play-first-strength-depth");
    let tree = a11y(visual);
    assert_contains(&tree, &["Depth (plies)"]);
    click(visual, "play-first-strength-time");
    let form = setup_form(&fixture);
    let PlayerForm::Engine { strength, .. } = &form.first.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::TimeControl);
    click(visual, "play-first-strength-time-per-move");
    type_into(visual, "play-first-strength-wrap", "250");
    click(visual, "play-clock-first-preset-5-0");
    let form = setup_form(&fixture);
    assert_eq!(
        form.first.clock,
        ClockForm::Timed {
            initial_minutes: "5".into(),
            increment_seconds: "0".into()
        }
    );
    assert_eq!(form.second.clock, form.first.clock);
    click(visual, "play-different-clocks");
    assert!(setup_form(&fixture).different_clocks);
    click(visual, "play-clock-second-preset-none");
    assert_eq!(setup_form(&fixture).second.clock, ClockForm::Unlimited);
    assert!(matches!(
        setup_form(&fixture).first.clock,
        ClockForm::Timed { .. }
    ));
    click(visual, "play-clock-second-preset-3-2");
    type_into(visual, "play-second-clock-initial-wrap", "x");
    assert_eq!(
        view_field_problem(&fixture, SetupField::SecondClock),
        Some(SetupProblem::NotANumber)
    );
    type_into(visual, "play-second-clock-initial-wrap", "0");
    type_into(visual, "play-second-clock-increment-wrap", "0");
    assert!(matches!(
        view_field_problem(&fixture, SetupField::SecondClock),
        Some(SetupProblem::InvalidClock(_))
    ));
    type_into(visual, "play-second-clock-initial-wrap", "60");
    assert!(visual.debug_bounds("play-error-second-clock").is_none());
    click(visual, "play-start-fen");
    assert_eq!(setup_form(&fixture).start, StartForm::Fen(String::new()));
    type_into(visual, "play-fen-wrap", "bad");
    assert_eq!(
        view_field_problem(&fixture, SetupField::StartPosition),
        Some(SetupProblem::InvalidFen)
    );
    type_into(visual, "play-fen-wrap", "8/8/8/8/8/8/8/K6k w - - 0 1");
    assert!(visual.debug_bounds("play-error-start-position").is_none());
    click(visual, "play-start-standard");
    click(visual, "play-book-enabled");
    type_into(visual, "play-book-path-wrap", "book.txt");
    assert_eq!(
        view_field_problem(&fixture, SetupField::OpeningBook),
        Some(SetupProblem::UnsupportedBookFormat)
    );
    type_into(visual, "play-book-path-wrap", "book.bin");
    type_into(visual, "play-book-max-plies-wrap", "0");
    assert_eq!(
        view_field_problem(&fixture, SetupField::OpeningBook),
        Some(SetupProblem::ZeroMaxPlies)
    );
    type_into(visual, "play-book-max-plies-wrap", "40");
    click(visual, "play-start-book");
    assert_eq!(
        view_field_problem(&fixture, SetupField::StartPosition),
        Some(SetupProblem::BookDoesNotDefineStart)
    );
    type_into(visual, "play-book-path-wrap", "book.pgn");
    assert!(visual.debug_bounds("play-error-start-position").is_none());
    click(visual, "play-start-fen");
    assert_eq!(
        view_field_problem(&fixture, SetupField::OpeningBook),
        Some(SetupProblem::BookIsStartOnly)
    );
    click(visual, "play-start-standard");
    click(visual, "play-book-enabled");
    assert_eq!(setup_form(&fixture).book, BookForm::Disabled);
    click(visual, "play-start-book");
    assert_eq!(
        view_field_problem(&fixture, SetupField::OpeningBook),
        Some(SetupProblem::MissingOpeningBook)
    );
    click(visual, "play-start-standard");
    assert_eq!(view_field_problem(&fixture, SetupField::OpeningBook), None);
}

#[gpui::test]
async fn setup_applies_clicked_book_path_limit_and_name_edits(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    click(visual, "play-book-enabled");
    type_into(visual, "play-book-path-wrap", "book.bin");
    type_into(visual, "play-book-max-plies-wrap", "12");
    type_into(visual, "play-first-name-wrap", "Garry");
    type_into(visual, "play-second-name-wrap", "Veselin");
    let form = setup_form(&fixture);
    assert_eq!(form.first.name, "Garry");
    assert_eq!(form.second.name, "Veselin");
    assert_eq!(
        form.book,
        BookForm::Enabled {
            path: "book.bin".into(),
            max_plies: "12".into()
        }
    );
    assert_eq!(
        form.settings().map(|settings| settings.start),
        Some(kingfisher_app::play_engine::StartChoice::Standard)
    );
}

#[gpui::test]
async fn setup_unsupported_engine_binary_is_a_field_problem(cx: &mut TestAppContext) {
    let mut form = SetupForm::default();
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/missing/engine")),
    });
    let (fixture, visual) = open(cx, Some(setup_snapshot(form)), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["This engine is not installed any more."]);
    assert!(visual.debug_bounds("play-start-summary").is_none());
    click(visual, "play-start-game");
    assert!(visual.debug_bounds("play-start-summary").is_some());
    assert!(visual.debug_bounds("play-failure-first-player").is_some());
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::StartGame))
    );
}

#[gpui::test]
async fn setup_tab_order_reaches_all_controls_with_roles_and_labels(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "\"role\": \"TextInput\"",
            "\"role\": \"Button\"",
            "\"role\": \"CheckBox\"",
            "\"role\": \"Heading\"",
            "Name of the first side",
            "Name of the second side",
            "Base time of the first clock in minutes",
            "Different clocks",
            "Random colours",
            "Start game",
        ],
    );
    let mut seen = BTreeSet::new();
    visual.update(|window, cx| {
        let focus = fixture.view.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        for _ in 0..40 {
            window.focus_next(cx);
            if let Some(focused) = window.focused(cx) {
                seen.insert(format!("{focused:?}"));
            }
        }
    });
    assert!(seen.len() >= 20, "visited only {} stops", seen.len());
}

#[test]
fn setup_form_edit_and_error_helpers_cover_every_branch() {
    let mut form = SetupForm::default();
    form.apply(SetupEdit::SetColours(ColourChoice::FirstBlack));
    assert_eq!(form.colours, ColourChoice::FirstBlack);
    form.apply(SetupEdit::SetSideName(SideSlot::Second, "Bob".into()));
    form.apply(SetupEdit::SetClockMode(
        SideSlot::First,
        ClockMode::Unlimited,
    ));
    form.apply(SetupEdit::SetClockInitial(
        SideSlot::First,
        "ignored".into(),
    ));
    form.apply(SetupEdit::SetClockIncrement(
        SideSlot::First,
        "ignored".into(),
    ));
    form.apply(SetupEdit::SetStrengthValue(
        SideSlot::First,
        "ignored".into(),
    ));
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::Nodes,
    ));
    form.apply(SetupEdit::UsePerson(SideSlot::First));
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::Nodes,
    ));
    form.apply(SetupEdit::SetStrengthValue(
        SideSlot::First,
        "ignored".into(),
    ));
    form.apply(SetupEdit::SetFen("ignored".into()));
    form.apply(SetupEdit::SetBookPath("ignored".into()));
    form.apply(SetupEdit::SetBookMaxPlies("ignored".into()));
    assert_eq!(form.second.name, "Bob");
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/a")),
    });
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/b")),
    });
    let PlayerForm::Engine {
        binary, strength, ..
    } = &form.first.player
    else {
        panic!("engine expected");
    };
    assert_eq!(
        binary.as_ref().map(|item| item.path.as_path()),
        Some(std::path::Path::new("/b"))
    );
    assert_eq!(strength.kind, StrengthKind::MoveTime);
    assert_eq!(strength.value, "1");
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::Nodes,
    ));
    form.apply(SetupEdit::SetStrengthValue(SideSlot::First, "0".into()));
    assert_eq!(
        field_error(&form, SetupField::FirstPlayer),
        Some(SetupProblem::ZeroStrength)
    );
    assert!(form.setup("2026.12.30".into()).is_err());
    assert!(form.settings().is_none());
    for field in [
        SetupField::FirstPlayer,
        SetupField::SecondPlayer,
        SetupField::FirstClock,
        SetupField::SecondClock,
        SetupField::StartPosition,
        SetupField::OpeningBook,
        SetupField::Date,
    ] {
        let error = SetupError {
            field,
            problem: SetupProblem::NameTooLong,
        };
        assert!(!setup_error_text(Language::English, &error).is_empty());
        assert!(!setup_error_text(Language::German, &error).is_empty());
    }
    for problem in [
        SetupProblem::EngineNotInstalled,
        SetupProblem::NameTooLong,
        SetupProblem::ControlCharacter,
        SetupProblem::EmptyEnginePath,
        SetupProblem::InvalidOption,
        SetupProblem::ZeroStrength,
        SetupProblem::NotANumber,
        SetupProblem::NumberTooLarge,
        SetupProblem::InvalidClock(kingfisher_app::play_engine::ClockError::InvalidControl),
        SetupProblem::InvalidFen,
        SetupProblem::Chess960OutOfRange,
        SetupProblem::EmptyDate,
        SetupProblem::EmptyBookPath,
        SetupProblem::UnsupportedBookFormat,
        SetupProblem::ZeroMaxPlies,
        SetupProblem::MissingOpeningBook,
        SetupProblem::BookDoesNotDefineStart,
        SetupProblem::BookIsStartOnly,
        SetupProblem::ClockRequiredForTimeControl,
    ] {
        assert!(!setup_problem_text(Language::English, &problem).is_empty());
        assert!(!setup_problem_text(Language::German, &problem).is_empty());
    }
    let mut form = SetupForm::default();
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/a")),
    });
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::Nodes,
    ));
    form.apply(SetupEdit::SetStrengthValue(SideSlot::First, "0".into()));
    assert_eq!(
        field_error(&form, SetupField::FirstPlayer),
        Some(SetupProblem::ZeroStrength)
    );
}

#[test]
fn field_input_helpers_cover_names_values_and_edits() {
    assert_eq!(
        super::super::build_inputs::edit_for(FieldInput::Fen, "fen".into()),
        SetupEdit::SetFen("fen".into())
    );
    let _ = FieldInput::FirstName;
}

#[gpui::test]
async fn empty_view_clears_and_external_form_changes_sync_inputs(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, None, OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["Game unavailable"]);
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().is_none())
    );
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    let mut form = SetupForm::default();
    form.apply(SetupEdit::SetSideName(SideSlot::First, "External".into()));
    let next = setup_snapshot(form);
    fixture.tab.borrow_mut().snapshot = Some(next);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    draw(visual);
    fixture.view.read_with(visual, |view, cx| {
        assert_eq!(view.inputs.text(FieldInput::FirstName, cx), "External");
        assert!(view.snapshot().is_some());
    });
    fixture.tab.borrow_mut().snapshot = None;
    fixture.view.update(visual, |view, cx| view.reload(cx));
    draw(visual);
    assert!(
        fixture
            .view
            .read_with(visual, |view, _| view.snapshot().is_none())
    );
    assert!(visual.debug_bounds("play-engine-empty").is_some());
}

#[gpui::test]
async fn setup_action_error_is_shown_dismissed_and_clock_errors_are_handled(
    cx: &mut TestAppContext,
) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    fixture.tab.borrow_mut().error = Some(PlayError::GameOver);
    click(visual, "play-colours-swap");
    let tree = a11y(visual);
    assert_contains(&tree, &["The game is already over.", "Dismiss"]);
    click(visual, "play-action-error-dismiss");
    assert!(visual.debug_bounds("play-action-error").is_none());
    let (fixture, visual) = open(cx, Some(running_game()), OpenOptions::default());
    fixture.tab.borrow_mut().error = Some(PlayError::GameOver);
    visual_advance(visual, Duration::from_millis(100));
    assert_eq!(tick_count(&fixture.tab), 1);
    assert!(visual.debug_bounds("play-action-error").is_none());
    fixture.tab.borrow_mut().error = Some(PlayError::IllegalMove);
    visual_advance(visual, Duration::from_millis(100));
    let tree = a11y(visual);
    assert_contains(&tree, &["That move is not legal.", "Try again."]);
    let (fixture, visual) = open(cx, Some(paused_game()), OpenOptions::default());
    visual_advance(visual, Duration::from_secs(5));
    assert_eq!(tick_count(&fixture.tab), 0);
}

#[test]
fn field_input_edits_cover_every_field() {
    let cases = [
        (
            FieldInput::FirstName,
            SetupEdit::SetSideName(SideSlot::First, "x".into()),
        ),
        (
            FieldInput::FirstStrength,
            SetupEdit::SetStrengthValue(SideSlot::First, "x".into()),
        ),
        (
            FieldInput::FirstClockInitial,
            SetupEdit::SetClockInitial(SideSlot::First, "x".into()),
        ),
        (
            FieldInput::FirstClockIncrement,
            SetupEdit::SetClockIncrement(SideSlot::First, "x".into()),
        ),
        (
            FieldInput::SecondName,
            SetupEdit::SetSideName(SideSlot::Second, "x".into()),
        ),
        (
            FieldInput::SecondStrength,
            SetupEdit::SetStrengthValue(SideSlot::Second, "x".into()),
        ),
        (
            FieldInput::SecondClockInitial,
            SetupEdit::SetClockInitial(SideSlot::Second, "x".into()),
        ),
        (
            FieldInput::SecondClockIncrement,
            SetupEdit::SetClockIncrement(SideSlot::Second, "x".into()),
        ),
        (FieldInput::Fen, SetupEdit::SetFen("x".into())),
        (FieldInput::BookPath, SetupEdit::SetBookPath("x".into())),
        (
            FieldInput::BookMaxPlies,
            SetupEdit::SetBookMaxPlies("x".into()),
        ),
    ];
    for (field, expected) in cases {
        assert_eq!(
            super::super::build_inputs::edit_for(field, "x".into()),
            expected
        );
    }
}

#[gpui::test]
async fn direct_view_paths_report_missing_states_and_skip_missing_moves(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, None, OpenOptions::default());
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            let _ = view.render_setup(
                &SetupView {
                    form: SetupForm::default(),
                    problems: Vec::new(),
                    failure: None,
                },
                &[],
                cx,
            );
            let _ = view.render_game(cx);
            view.sync_board(cx);
            view.focus_board(window, cx);
            let _ = view.render_move_row(0, cx);
        });
    });
    let next = active_game();
    fixture.tab.borrow_mut().snapshot = Some(next);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    draw(visual);
    visual.update(|_window, cx| {
        fixture.view.update(cx, |view, cx| {
            let _ = view.render_setup(
                &SetupView {
                    form: SetupForm::default(),
                    problems: Vec::new(),
                    failure: None,
                },
                &[],
                cx,
            );
            let _ = view.render_game(cx);
            view.sync_board(cx);
            let _ = view.render_move_row(99, cx);
        });
    });
    let setup = default_setup();
    fixture.tab.borrow_mut().snapshot = Some(setup);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    draw(visual);
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            let _ = view.render_game(cx);
            view.sync_board(cx);
            let _ = view.render_move_row(0, cx);
            view.open_dialog(ConfirmDialog::Resign, window, cx);
            view.open_dialog(ConfirmDialog::Resign, window, cx);
            view.confirm_dialog(window, cx);
            view.cancel_dialog(window, cx);
            view.cancel_dialog(window, cx);
            view.confirm_dialog(window, cx);
        });
    });
    fixture.tab.borrow_mut().snapshot = None;
    fixture.view.update(visual, |view, cx| view.reload(cx));
    draw(visual);
    visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            let _ = view.render_setup(
                &SetupView {
                    form: SetupForm::default(),
                    problems: Vec::new(),
                    failure: None,
                },
                &[],
                cx,
            );
            let _ = view.render_game(cx);
            view.sync_board(cx);
            view.focus_board(window, cx);
            let _ = view.render_move_row(0, cx);
        });
    });
    for field in [
        SetupField::FirstPlayer,
        SetupField::SecondPlayer,
        SetupField::FirstClock,
        SetupField::SecondClock,
        SetupField::StartPosition,
        SetupField::OpeningBook,
        SetupField::Date,
    ] {
        assert!(!super::super::render_field_feedback::field_slug(field).is_empty());
    }
}

#[gpui::test]
async fn missing_engine_error_is_shown_on_the_right_side(cx: &mut TestAppContext) {
    let mut form = SetupForm::default();
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::Second,
        binary: Some(EngineBinary::new("/missing")),
    });
    form.apply(SetupEdit::SetSideName(SideSlot::Second, String::new()));
    let (fixture, visual) = open(cx, Some(setup_snapshot(form)), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["This engine is not installed any more."]);
    click(visual, "play-start-game");
    assert!(visual.debug_bounds("play-start-summary").is_some());
    assert!(visual.debug_bounds("play-failure-second-player").is_some());
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::StartGame))
    );
}

#[gpui::test]
async fn starting_screen_cancels_and_start_failure_shows_at_field(cx: &mut TestAppContext) {
    let starting = PlaySnapshot {
        session: PlaySessionId::new(1),
        screen: PlayScreen::Starting,
        engines: engines(),
    };
    let (fixture, visual) = open(cx, Some(starting), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "Starting the game…",
            "Preparing the board, engines and opening book.",
            "Cancel",
        ],
    );
    click(visual, "play-cancel-start");
    assert!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .any(|action| matches!(action, PlayAction::CancelStart))
    );
    assert!(visual.debug_bounds("play-setup").is_some());

    let mut form = SetupForm::default();
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::Second,
        binary: Some(EngineBinary::new("/engines/stockfish")),
    });
    let mut snapshot = setup_snapshot(form);
    if let PlayScreen::Setup(view) = &mut snapshot.screen {
        view.failure = Some(StartFailure {
            field: SetupField::SecondPlayer,
            reason: StartFailureReason::Engine {
                side: Color::Black,
                error: EngineError::Silent,
            },
        });
    }
    let (_fixture, visual) = open(cx, Some(snapshot), OpenOptions::default());
    assert!(visual.debug_bounds("play-failure-second-player").is_some());
    let tree = a11y(visual);
    assert_contains(&tree, &["The Black engine could not start"]);
}

#[gpui::test]
async fn clock_presets_shared_different_and_engine_strength_defaults(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &[
            "Minutes",
            "Increment (seconds)",
            "1+0",
            "3+2",
            "5+0",
            "10+5",
            "15+10",
        ],
    );
    click(visual, "play-second-engine");
    let PlayerForm::Engine { strength, .. } = &setup_form(&fixture).second.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::TimeControl);
    assert!(strength.value.is_empty());
    for (slug, minutes, increment) in [
        ("1-0", "1", "0"),
        ("3-2", "3", "2"),
        ("5-0", "5", "0"),
        ("10-5", "10", "5"),
        ("15-10", "15", "10"),
    ] {
        click(visual, &format!("play-clock-first-preset-{slug}"));
        let form = setup_form(&fixture);
        assert_eq!(
            form.first.clock,
            ClockForm::Timed {
                initial_minutes: minutes.into(),
                increment_seconds: increment.into()
            }
        );
        assert_eq!(form.second.clock, form.first.clock);
    }
    click(visual, "play-clock-first-preset-none");
    let form = setup_form(&fixture);
    assert_eq!(form.first.clock, ClockForm::Unlimited);
    assert_eq!(form.second.clock, ClockForm::Unlimited);
    let PlayerForm::Engine { strength, .. } = &form.second.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::MoveTime);
    assert_eq!(strength.value, "1");
    let tree = a11y(visual);
    assert_contains(&tree, &["Time per move (seconds)"]);
    click(visual, "play-second-person");
    click(visual, "play-second-engine");
    let PlayerForm::Engine { strength, .. } = &setup_form(&fixture).second.player else {
        panic!("engine expected");
    };
    assert_eq!(strength.kind, StrengthKind::MoveTime);
    assert_eq!(strength.value, "1");
    click(visual, "play-different-clocks");
    click(visual, "play-clock-first-preset-3-2");
    click(visual, "play-clock-second-preset-5-0");
    let form = setup_form(&fixture);
    assert_eq!(
        form.first.clock,
        ClockForm::Timed {
            initial_minutes: "3".into(),
            increment_seconds: "2".into()
        }
    );
    assert_eq!(
        form.second.clock,
        ClockForm::Timed {
            initial_minutes: "5".into(),
            increment_seconds: "0".into()
        }
    );
    assert!(
        visual
            .debug_bounds("play-clock-second-preset-none")
            .is_some()
    );
}

#[gpui::test]
async fn setup_choices_mark_the_selected_option_and_errors_stay_on_their_field(
    cx: &mut TestAppContext,
) {
    let (_fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    for (id, selected) in [
        ("play-first-person", true),
        ("play-first-engine", false),
        ("play-second-person", true),
        ("play-second-engine", false),
        ("play-start-standard", true),
        ("play-start-fen", false),
        ("play-start-book", false),
        ("play-clock-first-preset-3-2", true),
        ("play-clock-first-preset-1-0", false),
        ("play-clock-first-preset-none", false),
    ] {
        assert_eq!(aria_selected(visual, id), Some(selected), "{id}");
    }
    click(visual, "play-first-engine");
    assert_eq!(aria_selected(visual, "play-first-person"), Some(false));
    assert_eq!(aria_selected(visual, "play-first-engine"), Some(true));
    assert_eq!(aria_selected(visual, "play-first-engine-0"), Some(true));
    assert_eq!(aria_selected(visual, "play-first-engine-1"), Some(false));
    let tree = a11y(visual);
    assert_contains(&tree, &["Game clock", "Depth", "Nodes", "Time per move"]);
    click(visual, "play-first-engine-1");
    assert_eq!(aria_selected(visual, "play-first-engine-0"), Some(false));
    assert_eq!(aria_selected(visual, "play-first-engine-1"), Some(true));
    for (id, selected) in [
        ("play-first-strength-time", true),
        ("play-first-strength-depth", false),
        ("play-first-strength-nodes", false),
        ("play-first-strength-time-per-move", false),
    ] {
        assert_eq!(aria_selected(visual, id), Some(selected), "{id}");
    }
    click(visual, "play-first-strength-depth");
    assert_eq!(
        aria_selected(visual, "play-first-strength-depth"),
        Some(true)
    );
    assert_eq!(
        aria_selected(visual, "play-first-strength-time"),
        Some(false)
    );
    click(visual, "play-start-fen");
    assert_eq!(aria_selected(visual, "play-start-fen"), Some(true));
    assert_eq!(aria_selected(visual, "play-start-standard"), Some(false));
    click(visual, "play-start-book");
    assert_eq!(aria_selected(visual, "play-start-book"), Some(true));
    for (slug, id) in [
        ("1-0", "play-clock-first-preset-1-0"),
        ("3-2", "play-clock-first-preset-3-2"),
        ("5-0", "play-clock-first-preset-5-0"),
        ("10-5", "play-clock-first-preset-10-5"),
        ("15-10", "play-clock-first-preset-15-10"),
    ] {
        click(visual, &format!("play-clock-first-preset-{slug}"));
        assert_eq!(aria_selected(visual, id), Some(true), "{id}");
        for other in [
            "play-clock-first-preset-none",
            "play-clock-first-preset-1-0",
            "play-clock-first-preset-3-2",
            "play-clock-first-preset-5-0",
            "play-clock-first-preset-10-5",
            "play-clock-first-preset-15-10",
        ] {
            if other != id {
                assert_eq!(aria_selected(visual, other), Some(false), "{other}");
            }
        }
    }
    click(visual, "play-clock-first-preset-none");
    assert_eq!(
        aria_selected(visual, "play-clock-first-preset-none"),
        Some(true)
    );
    assert_eq!(
        aria_selected(visual, "play-clock-first-preset-15-10"),
        Some(false)
    );
    click(visual, "play-clock-first-preset-3-2");
    type_into(visual, "play-first-clock-increment-wrap", "5");
    assert_eq!(
        aria_selected(visual, "play-clock-first-preset-3-2"),
        Some(false)
    );
    click(visual, "play-clock-first-preset-3-2");
    type_into(visual, "play-first-clock-initial-wrap", "4");
    assert_eq!(
        aria_selected(visual, "play-clock-first-preset-3-2"),
        Some(false)
    );

    let mut form = SetupForm::default();
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/missing")),
    });
    let (fixture, visual) = open(cx, Some(setup_snapshot(form)), OpenOptions::default());
    assert!(visual.debug_bounds("play-error-first-player").is_some());
    assert!(visual.debug_bounds("play-error-second-player").is_none());
    let mut snapshot = fixture.tab.borrow().snapshot.clone().unwrap();
    if let PlayScreen::Setup(view) = &mut snapshot.screen {
        view.failure = Some(StartFailure {
            field: SetupField::SecondPlayer,
            reason: StartFailureReason::Setup(SetupProblem::NameTooLong),
        });
    }
    fixture.tab.borrow_mut().snapshot = Some(snapshot);
    fixture.view.update(visual, |view, cx| view.reload(cx));
    draw(visual);
    assert!(visual.debug_bounds("play-failure-second-player").is_some());
    assert!(visual.debug_bounds("play-failure-first-player").is_none());
}

#[gpui::test]
async fn setup_start_summary_appears_only_after_attempt_with_problems(cx: &mut TestAppContext) {
    let mut form = SetupForm::default();
    form.apply(SetupEdit::SetClockInitial(SideSlot::First, "x".into()));
    let (fixture, visual) = open(cx, Some(setup_snapshot(form)), OpenOptions::default());
    assert!(visual.debug_bounds("play-start-summary").is_none());
    assert!(visual.debug_bounds("play-error-first-clock").is_some());
    click(visual, "play-start-game");
    assert!(visual.debug_bounds("play-start-summary").is_some());
    let tree = a11y(visual);
    assert_contains(
        &tree,
        &["Cannot start yet:", "First clock: Enter a number."],
    );
    let (fixture2, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    visual.update(|_, cx| {
        fixture2.view.update(cx, |view, cx| {
            view.show_start_summary = true;
            cx.notify();
        });
    });
    draw(visual);
    assert!(visual.debug_bounds("play-start-summary").is_none());
    let _ = fixture;
}

#[gpui::test]
async fn external_form_sync_fills_strength_and_clock_text_fields(cx: &mut TestAppContext) {
    let mut form = SetupForm::default();
    form.apply(SetupEdit::UseEngine {
        side: SideSlot::First,
        binary: Some(EngineBinary::new("/engines/stockfish")),
    });
    form.apply(SetupEdit::SetStrengthKind(
        SideSlot::First,
        StrengthKind::Nodes,
    ));
    form.apply(SetupEdit::SetStrengthValue(SideSlot::First, "42".into()));
    form.apply(SetupEdit::SetClockInitial(SideSlot::First, "7".into()));
    form.apply(SetupEdit::SetClockIncrement(SideSlot::First, "9".into()));
    let (fixture, visual) = open(cx, Some(setup_snapshot(form)), OpenOptions::default());
    fixture.view.read_with(visual, |view, cx| {
        assert_eq!(view.inputs.text(FieldInput::FirstStrength, cx), "42");
        assert_eq!(view.inputs.text(FieldInput::FirstClockInitial, cx), "7");
        assert_eq!(view.inputs.text(FieldInput::FirstClockIncrement, cx), "9");
    });
    let mut changed = setup_form(&fixture);
    changed.apply(SetupEdit::SetStrengthValue(SideSlot::First, "77".into()));
    changed.apply(SetupEdit::SetClockIncrement(SideSlot::First, "11".into()));
    fixture.tab.borrow_mut().snapshot = Some(setup_snapshot(changed));
    fixture.view.update(visual, |view, cx| view.reload(cx));
    draw(visual);
    fixture.view.read_with(visual, |view, cx| {
        assert_eq!(view.inputs.text(FieldInput::FirstStrength, cx), "77");
        assert_eq!(view.inputs.text(FieldInput::FirstClockIncrement, cx), "11");
    });
}

#[gpui::test]
async fn opening_search_suggests_caps_results_and_sets_fen_start_proposal(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    let tree = a11y(visual);
    assert_contains(&tree, &["Opening", "Starting position"]);
    type_into(visual, "play-opening-wrap", "sicilian");
    let count = fixture
        .view
        .read_with(visual, |view, _| view.opening.results.len());
    assert_eq!(count, 8);
    let tree = a11y(visual);
    assert_contains(&tree, &["Sicilian Defense"]);
    type_into(visual, "play-opening-wrap", "bongcloud");
    fixture.view.read_with(visual, |view, cx| {
        assert_eq!(view.opening.input.read(cx).text(), "bongcloud");
    });
    let tree = a11y(visual);
    assert_contains(&tree, &["C20 Bongcloud Attack"]);
    type_into(visual, "play-opening-wrap", "");
    draw(visual);
    assert!(visual.debug_bounds("play-opening-options").is_none());
    type_into(visual, "play-opening-wrap", "bongcloud");
    visual.simulate_keystrokes("down");
    draw(visual);
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, _| view.opening.selected),
        Some(0)
    );
    visual.simulate_keystrokes("up");
    draw(visual);
    let last = fixture
        .view
        .read_with(visual, |view, _| view.opening.results.len() - 1);
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, _| view.opening.selected),
        Some(last)
    );
    visual.simulate_keystrokes("down");
    draw(visual);
    visual.simulate_keystrokes("enter");
    draw(visual);
    assert!(visual.debug_bounds("play-opening-options").is_none());
    let form = setup_form(&fixture);
    let StartForm::Fen(fen) = &form.start else {
        panic!("opening must set a FEN start");
    };
    assert!(form.problems().is_empty());
    let parsed: shakmaty::fen::Fen = fen.parse().expect("valid FEN");
    let position = parsed
        .into_position::<Chess>(shakmaty::CastlingMode::Standard)
        .expect("legal position");
    assert_eq!(
        kingfisher_domain::name_opening::find_opening(&position).map(|opening| opening.name),
        Some("Bongcloud Attack")
    );
    fixture.view.read_with(visual, |view, cx| {
        assert_eq!(view.opening.input.read(cx).text(), "Bongcloud Attack");
        assert_eq!(view.inputs.text(FieldInput::Fen, cx), *fen);
    });
    assert_eq!(
        fixture
            .tab
            .borrow()
            .actions
            .iter()
            .filter(|action| matches!(action, PlayAction::EditSetup(SetupEdit::UseOpening(_))))
            .count(),
        1
    );
    assert!(setup_view(&fixture).problems.is_empty());
}

#[gpui::test]
async fn opening_search_escape_closes_and_click_sets_position(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    type_into(visual, "play-opening-wrap", "bongcloud");
    visual.simulate_keystrokes("up");
    draw(visual);
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, _| view.opening.selected),
        Some(0)
    );
    visual.simulate_keystrokes("escape");
    draw(visual);
    assert!(visual.debug_bounds("play-opening-options").is_none());
    assert_eq!(setup_form(&fixture).start, StartForm::Standard);
    fixture.view.read_with(visual, |view, cx| {
        assert_eq!(view.opening.input.read(cx).text(), "bongcloud");
    });
    for key in ["down", "up", "enter"] {
        visual.simulate_keystrokes(key);
        draw(visual);
    }
    assert!(visual.debug_bounds("play-opening-options").is_none());
    assert_eq!(setup_form(&fixture).start, StartForm::Standard);
    type_into(visual, "play-opening-wrap", "bongcloud");
    visual.simulate_keystrokes("enter");
    draw(visual);
    assert!(visual.debug_bounds("play-opening-options").is_some());
    assert_eq!(setup_form(&fixture).start, StartForm::Standard);
    fixture
        .view
        .update(visual, |view, cx| view.choose_opening(999, cx));
    assert!(visual.debug_bounds("play-opening-options").is_some());
    let option = bounds(visual, "play-opening-option-0");
    click_point(visual, option.center());
    assert!(visual.debug_bounds("play-opening-options").is_none());
    assert!(matches!(setup_form(&fixture).start, StartForm::Fen(_)));
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, cx| view.opening.input.read(cx).text()),
        "Bongcloud Attack"
    );
}

#[gpui::test]
async fn opening_search_labels_are_translated(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    visual.update(|_, cx| Language::German.apply(cx));
    fixture.view.update(visual, |_, cx| cx.notify());
    draw(visual);
    let tree = a11y(visual);
    assert_contains(&tree, &["Eröffnung"]);
}

#[gpui::test]
async fn opening_option_shows_eco_and_name(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    fixture.view.update(visual, |view, cx| {
        view.opening.results = vec![kingfisher_domain::name_opening::OpeningSuggestion {
            eco: Some("X00"),
            name: "Custom Opening",
            position: shakmaty::Setup::default(),
        }];
        view.opening.open = true;
        view.opening.selected = None;
        cx.notify();
    });
    draw(visual);
    assert_contains(&a11y(visual), &["X00 Custom Opening"]);
}

#[gpui::test]
async fn setup_layout_switches_at_960_width_exactly(cx: &mut TestAppContext) {
    for (width, wide) in [(959.0, false), (960.0, true), (961.0, true)] {
        let (_fixture, visual) = open(
            cx,
            Some(default_setup()),
            OpenOptions {
                dark: false,
                width,
                height: 1200.0,
            },
        );
        draw(visual);
        let body = bounds(visual, "play-setup-body");
        let sides = bounds(visual, "play-sides");
        let start = bounds(visual, "play-section-play-start-position");
        if wide {
            assert!(
                f32::from(start.origin.x - sides.origin.x) > 1.0,
                "width {width} should place the right column beside the left"
            );
            assert!(
                (f32::from(start.origin.y) - f32::from(sides.origin.y)).abs() < 1.0,
                "width {width} should align the columns at the top"
            );
            assert!(
                f32::from(start.size.width) < f32::from(body.size.width),
                "width {width} should share the row with the left column"
            );
        } else {
            assert!(
                (f32::from(start.origin.x) - f32::from(sides.origin.x)).abs() < 1.0,
                "width {width} should stack the right column below"
            );
            assert!(
                f32::from(start.origin.y - sides.origin.y) > 1.0,
                "width {width} should move the right column below the left"
            );
            assert!(
                (f32::from(start.size.width) - f32::from(body.size.width)).abs() < 1.0,
                "width {width} should make the right column full width"
            );
        }
    }
}

#[gpui::test]
async fn opening_search_arrows_start_from_nothing_and_wrap_at_both_ends(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    type_into(visual, "play-opening-wrap", "sicilian");
    let last = fixture.view.read_with(visual, |view, _| {
        assert!(view.opening.results.len() > 1);
        assert_eq!(view.opening.selected, None);
        view.opening.results.len() - 1
    });
    assert_eq!(aria_selected(visual, "play-opening-option-0"), Some(false));
    visual.simulate_keystrokes("up");
    draw(visual);
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, _| view.opening.selected),
        Some(last)
    );
    assert_eq!(
        aria_selected(visual, &format!("play-opening-option-{last}")),
        Some(true)
    );
    assert_eq!(aria_selected(visual, "play-opening-option-0"), Some(false));
    visual.simulate_keystrokes("down");
    draw(visual);
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, _| view.opening.selected),
        Some(0)
    );
    assert_eq!(aria_selected(visual, "play-opening-option-0"), Some(true));
    for (key, expected) in [("down", 1), ("down", 2), ("up", 1), ("up", 0)] {
        visual.simulate_keystrokes(key);
        draw(visual);
        assert_eq!(
            fixture
                .view
                .read_with(visual, |view, _| view.opening.selected),
            Some(expected),
            "{key}"
        );
    }
    visual.simulate_keystrokes("up");
    draw(visual);
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, _| view.opening.selected),
        Some(last)
    );
    visual.simulate_keystrokes("down");
    draw(visual);
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, _| view.opening.selected),
        Some(0)
    );
    type_into(visual, "play-opening-wrap", "sicilian");
    fixture
        .view
        .read_with(visual, |view, _| assert_eq!(view.opening.selected, None));
    visual.simulate_keystrokes("down");
    draw(visual);
    assert_eq!(
        fixture
            .view
            .read_with(visual, |view, _| view.opening.selected),
        Some(0)
    );
}

#[gpui::test]
async fn opening_search_typing_after_escape_reopens_suggestions(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    type_into(visual, "play-opening-wrap", "sicilian");
    assert!(visual.debug_bounds("play-opening-options").is_some());
    visual.simulate_keystrokes("escape");
    draw(visual);
    assert!(visual.debug_bounds("play-opening-options").is_none());
    visual.simulate_input(" defense");
    draw(visual);
    fixture.view.read_with(visual, |view, cx| {
        assert_eq!(view.opening.input.read(cx).text(), "sicilian defense");
        assert!(view.opening.open);
        assert_eq!(view.opening.selected, None);
    });
    assert!(visual.debug_bounds("play-opening-options").is_some());
}

struct PlayParent {
    view: Entity<PlayEngineView>,
    log: Rc<RefCell<Vec<String>>>,
}

impl Render for PlayParent {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let log = Rc::clone(&self.log);
        div()
            .id("play-parent")
            .size_full()
            .on_key_down(cx.listener(move |_, event: &gpui::KeyDownEvent, _, _| {
                log.borrow_mut().push(event.keystroke.key.clone());
            }))
            .child(self.view.clone())
    }
}

#[gpui::test]
async fn escape_with_closed_opening_list_reaches_the_parent(cx: &mut TestAppContext) {
    install(cx, false);
    let tab = Rc::new(RefCell::new(TabState::new(Some(default_setup()))));
    let log = Rc::new(RefCell::new(Vec::new()));
    let log_handle = Rc::clone(&log);
    let access = access(Rc::clone(&tab));
    let (_parent, visual) = cx.add_window_view(move |_, cx| {
        let view = cx.new(|cx| PlayEngineView::new(access, cx));
        PlayParent {
            view,
            log: log_handle,
        }
    });
    visual.simulate_accessibility_activation();
    visual.update(|window, _| {
        window.refresh();
        window.activate_window();
    });
    visual.run_until_parked();
    draw(visual);
    visual.simulate_resize(size(px(1280.0), px(820.0)));
    for _ in 0..4 {
        draw(visual);
    }
    type_into(visual, "play-opening-wrap", "sicilian");
    log.borrow_mut().clear();
    visual.simulate_keystrokes("escape");
    draw(visual);
    assert!(visual.debug_bounds("play-opening-options").is_none());
    assert!(
        log.borrow().is_empty(),
        "open list must consume escape: {:?}",
        log.borrow()
    );
    visual.simulate_keystrokes("escape");
    draw(visual);
    assert_eq!(log.borrow().as_slice(), ["escape"]);
}

#[gpui::test]
async fn opening_keys_are_ignored_while_another_field_has_focus(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    type_into(visual, "play-opening-wrap", "sicilian");
    type_into(visual, "play-first-name-wrap", "Alice");
    for key in ["down", "up", "escape", "enter"] {
        visual.simulate_keystrokes(key);
        draw(visual);
        fixture.view.read_with(visual, |view, _| {
            assert!(view.opening.open, "{key} closed the opening list");
            assert_eq!(view.opening.selected, None, "{key} moved the selection");
        });
    }
    assert_eq!(setup_form(&fixture).start, StartForm::Standard);
}

#[gpui::test]
async fn opening_option_without_eco_shows_only_the_name(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, Some(default_setup()), OpenOptions::default());
    fixture.view.update(visual, |view, cx| {
        view.opening.results = vec![kingfisher_domain::name_opening::OpeningSuggestion {
            eco: None,
            name: "Starting Position",
            position: shakmaty::Setup::default(),
        }];
        view.opening.open = true;
        view.opening.selected = None;
        cx.notify();
    });
    draw(visual);
    let tree = a11y(visual);
    assert_contains(&tree, &["Starting Position"]);
    assert!(!tree.contains("Extra"), "{tree}");
}
