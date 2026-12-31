use super::*;

#[gpui::test]
async fn running_progress_partial_cancel_and_resume_use_keys_and_clicks(cx: &mut TestAppContext) {
    let mut initial = state(true);
    initial.snapshot.status = ReviewStatus::Running;
    initial.snapshot.progress = ReviewProgress {
        completed: 1,
        total: 3,
    };
    initial.snapshot.partial = partial_with_move();
    let (fixture, visual) = open(cx, Some(initial));
    draw(visual);
    assert!(visual.debug_bounds("review-running").is_some());
    let tree = a11y(visual);
    assert!(tree.contains("1 of 3 positions analysed"), "{tree}");
    assert!(tree.contains("Partial results"), "{tree}");
    assert!(tree.contains("1 move analysed so far"), "{tree}");
    assert!(tree.contains("91.5%"), "{tree}");

    focus_view(&fixture, visual);
    fixture.actions.borrow_mut().clear();
    fixture.view.update(visual, |view, cx| view.start(cx));
    assert!(fixture.actions.borrow().is_empty());
    visual.simulate_keystrokes("escape");
    visual.run_until_parked();
    assert_eq!(fixture.actions.borrow().as_slice(), &[ReviewAction::Cancel]);
    assert_eq!(
        fixture.state.borrow().as_ref().unwrap().snapshot.status,
        ReviewStatus::Cancelled
    );
    draw(visual);
    assert!(visual.debug_bounds("review-stopped").is_some());
    assert!(visual.debug_bounds("review-cancelled-message").is_some());
    assert!(visual.debug_bounds("review-partial-moves").is_some());
    let tree = a11y(visual);
    assert!(tree.contains("Review cancelled"), "{tree}");
    assert!(
        tree.contains("The review was cancelled. Analysed positions are kept."),
        "{tree}"
    );
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(command(&commands, CommandId::Resume).enabled);
    assert!(command(&commands, CommandId::Start).enabled);

    click_debug(visual, "review-button-Resume");
    assert_eq!(fixture.actions.borrow().last(), Some(&ReviewAction::Resume));
    assert_eq!(
        fixture.state.borrow().as_ref().unwrap().snapshot.status,
        ReviewStatus::Running
    );
    draw(visual);
    assert!(visual.debug_bounds("review-running").is_some());
}

#[gpui::test]
async fn cancelled_without_partial_results_shows_none_and_can_start_again(cx: &mut TestAppContext) {
    let mut initial = state(true);
    initial.snapshot.status = ReviewStatus::Cancelled;
    initial.snapshot.progress = ReviewProgress {
        completed: 0,
        total: 0,
    };
    initial.snapshot.partial = PartialReview::default();
    let (fixture, visual) = open(cx, Some(initial));
    draw(visual);
    let tree = a11y(visual);
    assert!(!tree.contains("Partial results"), "{tree}");
    fixture.actions.borrow_mut().clear();
    click_debug(visual, "review-button-NewReport");
    click_debug(visual, "review-button-Start");
    assert_eq!(fixture.actions.borrow().as_slice(), &[ReviewAction::Start]);
    draw(visual);
    assert!(visual.debug_bounds("review-running").is_some());
}

#[gpui::test]
async fn failed_review_shows_problem_next_step_and_resumes(cx: &mut TestAppContext) {
    let mut initial = state(true);
    initial.snapshot.status = ReviewStatus::Failed(ReviewFailure::Engine(EngineError::NotFound(
        PathBuf::from("/opt/engines/stockfish"),
    )));
    initial.snapshot.progress = ReviewProgress {
        completed: 1,
        total: 2,
    };
    let (fixture, visual) = open(cx, Some(initial));
    draw(visual);
    let tree = a11y(visual);
    assert!(tree.contains("Review failed"), "{tree}");
    assert!(tree.contains("Engine program not found"), "{tree}");
    assert!(tree.contains("/opt/engines/stockfish"), "{tree}");
    assert!(tree.contains("Install an engine"), "{tree}");
    assert!(visual.debug_bounds("review-failure-panel").is_some());
    fixture.actions.borrow_mut().clear();
    click_debug(visual, "review-button-Resume");
    assert_eq!(fixture.actions.borrow().as_slice(), &[ReviewAction::Resume]);
}

#[gpui::test]
async fn action_error_is_dismissed_with_its_button_and_failed_save_does_not_start(
    cx: &mut TestAppContext,
) {
    let (fixture, visual) = open(cx, Some(state(true)));
    *fixture.error.borrow_mut() = Some(ReviewError::InvalidOption {
        name: "Threads".to_owned(),
    });
    click_debug(visual, "review-button-Start");
    draw(visual);
    let tree = a11y(visual);
    assert!(
        tree.contains("The engine option Threads is invalid."),
        "{tree}"
    );
    assert!(
        tree.contains("Reset the engine options or choose another engine."),
        "{tree}"
    );
    assert!(visual.debug_bounds("review-action-error").is_some());
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(command(&commands, CommandId::DismissError).enabled);
    click_debug(visual, "review-action-error-dismiss");
    draw(visual);
    assert!(visual.debug_bounds("review-action-error").is_none());
}

#[gpui::test]
async fn running_with_zero_total_progress_uses_complete_bar(cx: &mut TestAppContext) {
    let mut initial = state(true);
    initial.snapshot.status = ReviewStatus::Running;
    initial.snapshot.progress = ReviewProgress::default();
    let (_fixture, visual) = open(cx, Some(initial));
    draw(visual);
    assert!(a11y(visual).contains("0 of 0 positions analysed"));
}
