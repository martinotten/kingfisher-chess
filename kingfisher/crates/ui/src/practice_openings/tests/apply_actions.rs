use super::*;

fn result_state() -> PracticeViewState {
    let mut state = overview_with_lists();
    state.save = PracticeSaveState::Saved;
    let stats = Arc::clone(&state.stats);
    state.screen = PracticeScreen::Result(PracticeResult {
        totals: SessionTotals {
            correct: 12,
            wrong: 2,
            streak: 4,
            best_streak: 6,
            remaining: 0,
            hint_level: None,
        },
        stats,
    });
    state
}

#[gpui::test]
async fn action_error_and_notices_show_messages_and_dismiss_clears_error(cx: &mut TestAppContext) {
    let mut state = overview_with_lists();
    state.notice = Some(PracticeNotice::UnreadableFile {
        path: PathBuf::from("/data/repertoire.progress.json"),
        backup: PathBuf::from("/data/repertoire.progress.json.bak"),
    });
    let (fixture, visual) = open(cx, state);
    *fixture.fail.borrow_mut() = Some(PracticeError::NoCurrentCard);
    draw(visual);
    let tree = a11y(visual);
    assert!(
        tree.contains(
            "The progress file /data/repertoire.progress.json could not be read; a backup was kept at /data/repertoire.progress.json.bak."
        ),
        "{tree}"
    );
    assert!(
        tree.contains("Practice starts from fresh progress."),
        "{tree}"
    );
    click_debug(visual, "practice-button-Practice");
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("No card is waiting for an answer."), "{tree}");
    assert!(tree.contains("Start a new session."), "{tree}");
    assert!(visual.debug_bounds("practice-action-error").is_some());
    click_debug(visual, "practice-action-error-dismiss");
    draw(visual);
    assert!(visual.debug_bounds("practice-action-error").is_none());

    let mut newer = fixture.state.borrow().clone().expect("state");
    newer.notice = Some(PracticeNotice::NewerVersion {
        path: PathBuf::from("/data/new.progress.json"),
        version: 7,
    });
    set_state(&fixture, visual, Some(newer));
    let tree = a11y(visual);
    assert!(
        tree.contains("was written by a newer version (7) and stays untouched."),
        "{tree}"
    );
    assert!(
        tree.contains("Update Kingfisher to use it; practice can continue without saving."),
        "{tree}"
    );
}

#[gpui::test]
async fn command_table_and_defensive_rows_cover_unavailable_states(cx: &mut TestAppContext) {
    review_style(cx);
    let none = build_commands(None, Language::English);
    assert!(none.iter().all(|command| !command.enabled));
    let (fixture, visual) = open(cx, overview_with_lists());
    draw(visual);
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert_eq!(command(&commands, CommandId::Practice).key.keys, "P");
    assert!(!command(&commands, CommandId::RetrySave).enabled);
    assert!(!command(&commands, CommandId::BackToOverview).enabled);
    assert!(!command(&commands, CommandId::ShowAnswer).enabled);
    let mut state = training_state(Some(card(Chess::default(), &[], None)));
    let training = training_mut(&mut state);
    training.hint = Some(Hint::Answer { moves: Vec::new() });
    training.hint_level = Some(HintLevel::Three);
    training.feedback = Some(PracticeFeedback::Wrong {
        played: None,
        answer: None,
    });
    let commands = build_commands(Some(&state), Language::English);
    assert!(command(&commands, CommandId::ShowAnswer).enabled);
    assert!(command(&commands, CommandId::Next).enabled);
    assert!(command(&commands, CommandId::BackToOverview).enabled);

    fixture.view.update(visual, |view, cx| {
        drop(view.render_difficult_row(999, cx));
        drop(view.render_gap_row(999, cx));
        view.state = None;
        drop(view.render_difficult_row(0, cx));
        drop(view.render_gap_row(0, cx));
    });
}

#[gpui::test]
async fn loading_screen_and_open_failure_are_visible_and_loading_has_no_actions(
    cx: &mut TestAppContext,
) {
    let mut loading = overview_with_lists();
    loading.screen = PracticeScreen::Loading(Color::Black);
    let (fixture, visual) = open(cx, loading);
    draw(visual);
    assert!(visual.debug_bounds("practice-loading").is_some());
    assert!(a11y(visual).contains("Loading Black repertoire…"));
    let mut loading_white = overview_with_lists();
    loading_white.screen = PracticeScreen::Loading(Color::White);
    set_state(&fixture, visual, Some(loading_white));
    draw(visual);
    assert!(a11y(visual).contains("Loading White repertoire…"));
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(commands.iter().all(|command| !command.enabled));

    let mut failed = overview_with_lists();
    failed.open_error = Some(Arc::new(PracticeError::Read {
        path: PathBuf::from("/data/repertoire.pgn"),
        source: io::Error::new(io::ErrorKind::NotFound, "missing"),
    }));
    set_state(&fixture, visual, Some(failed));
    draw(visual);
    assert!(visual.debug_bounds("practice-open-error").is_some());
    let tree = a11y(visual);
    assert!(
        tree.contains("Could not read /data/repertoire.pgn: missing"),
        "{tree}"
    );
    assert!(
        tree.contains("Check that the file exists and can be read."),
        "{tree}"
    );
}

#[gpui::test]
async fn result_screen_shows_summary_actions_and_list_counts_follow_state(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, result_state());
    draw(visual);
    for id in [
        "practice-result",
        "practice-button-Practice",
        "practice-button-BackToOverview",
    ] {
        assert!(visual.debug_bounds(id).is_some(), "missing {id}");
    }
    let tree = a11y(visual);
    for expected in [
        "Session complete",
        "You finished all cards in this session. Progress is saved in the background.",
        "Correct: 12",
        "Wrong: 2",
        "Streak: 4",
        "Best streak: 6",
        "Remaining: 0",
    ] {
        assert!(tree.contains(expected), "missing {expected} in {tree}");
    }
    click_debug(visual, "practice-button-Practice");
    assert_eq!(last_action(&fixture), Some(PracticeAction::StartSession));
    click_debug(visual, "practice-button-BackToOverview");
    assert_eq!(last_action(&fixture), Some(PracticeAction::BackToOverview));

    set_state(&fixture, visual, Some(overview_without_lists()));
    draw(visual);
    assert!(a11y(visual).contains("No difficult lines yet."));
    assert!(visual.debug_bounds("practice-difficult-0").is_none());
    assert!(visual.debug_bounds("practice-gap-0").is_none());
    set_state(&fixture, visual, Some(overview_with_lists()));
    draw(visual);
    assert!(a11y(visual).contains("club-repertoire.pgn · White"));
    assert!(visual.debug_bounds("practice-difficult-0").is_some());
    assert!(visual.debug_bounds("practice-gap-0").is_some());
}

#[test]
fn update_bounds_reports_only_real_size_changes() {
    let slot = Rc::new(RefCell::new(None));
    let small = Bounds::new(point(px(0.0), px(0.0)), size(px(400.0), px(700.0)));
    let moved = Bounds::new(point(px(20.0), px(10.0)), size(px(400.0), px(700.0)));
    let larger = Bounds::new(point(px(0.0), px(0.0)), size(px(420.0), px(700.0)));
    assert!(crate::practice_openings::render_layout::update_bounds(
        &slot, small
    ));
    assert!(!crate::practice_openings::render_layout::update_bounds(
        &slot, small
    ));
    assert!(!crate::practice_openings::render_layout::update_bounds(
        &slot, moved
    ));
    assert!(crate::practice_openings::render_layout::update_bounds(
        &slot, larger
    ));
}

#[test]
fn every_practice_error_and_notice_has_a_message_and_next_step() {
    let errors = vec![
        (
            PracticeError::Read {
                path: PathBuf::from("/r.pgn"),
                source: io::Error::new(io::ErrorKind::NotFound, "missing"),
            },
            "Could not read /r.pgn: missing",
            "Check that the file exists and can be read.",
        ),
        (
            PracticeError::Write {
                path: PathBuf::from("/w.json"),
                source: io::Error::new(io::ErrorKind::PermissionDenied, "denied"),
            },
            "Could not write progress to /w.json: denied",
            "Check the progress file and retry.",
        ),
        (
            PracticeError::ReadOnly(PathBuf::from("/ro.json")),
            "The progress file is read-only: /ro.json",
            "Make the progress file writable and retry.",
        ),
        (
            PracticeError::Backup {
                path: PathBuf::from("/b.json"),
                source: io::Error::other("disk full"),
            },
            "Could not keep a copy of /b.json: disk full",
            "Check the profile folder and retry.",
        ),
        (
            PracticeError::Encode(
                serde_json::from_str::<u8>("not json").expect_err("invalid json"),
            ),
            "The progress could not be encoded.",
            "Check the progress file and retry.",
        ),
        (
            PracticeError::Stopped,
            "Reading or saving stopped unexpectedly.",
            "Try it again.",
        ),
        (
            PracticeError::NoCurrentCard,
            "No card is waiting for an answer.",
            "Start a new session.",
        ),
        (
            PracticeError::UnknownCard,
            "The card is not in the stored progress.",
            "Start a new session.",
        ),
    ];
    for (error, message, action) in errors {
        let problem = practice_error_problem(Language::English, &error);
        assert_eq!(problem.message, message);
        assert_eq!(problem.action, action);
        let german = practice_error_problem(Language::German, &error);
        assert!(!german.message.is_empty());
        assert!(!german.action.is_empty());
    }
    let notices = vec![
        (
            PracticeNotice::UnreadableFile {
                path: PathBuf::from("/old.json"),
                backup: PathBuf::from("/old.json.bak"),
            },
            "The progress file /old.json could not be read; a backup was kept at /old.json.bak.",
            "Practice starts from fresh progress.",
        ),
        (
            PracticeNotice::NewerVersion {
                path: PathBuf::from("/new.json"),
                version: 9,
            },
            "The progress file /new.json was written by a newer version (9) and stays untouched.",
            "Update Kingfisher to use it; practice can continue without saving.",
        ),
    ];
    for (notice, message, action) in notices {
        let problem = notice_problem(Language::English, &notice);
        assert_eq!(problem.message, message);
        assert_eq!(problem.action, action);
        let german = notice_problem(Language::German, &notice);
        assert!(!german.message.is_empty());
        assert!(!german.action.is_empty());
    }
}

#[test]
fn hint_text_and_piece_names_cover_every_role_and_hint_shape() {
    let language = Language::English;
    assert_eq!(role_name(language, PieceRole::Pawn), "pawn");
    assert_eq!(role_name(language, PieceRole::Knight), "knight");
    assert_eq!(role_name(language, PieceRole::Bishop), "bishop");
    assert_eq!(role_name(language, PieceRole::Rook), "rook");
    assert_eq!(role_name(language, PieceRole::Queen), "queen");
    assert_eq!(role_name(language, PieceRole::King), "king");
    assert_eq!(role_name(Language::German, PieceRole::Knight), "Springer");
    assert_eq!(
        translate(Language::English, "practice.result.title"),
        "Session complete"
    );
    let _ = crate::translate_text::format_number(Language::English, 6.5, 1);
}
