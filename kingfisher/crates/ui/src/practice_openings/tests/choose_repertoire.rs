use std::time::Duration;

use super::*;
use crate::practice_openings::render_overview::wait_text;
use crate::practice_openings::{
    ChooseRepertoireEvent, ChooseRepertoireState, ChooseRepertoireView,
};
use crate::report_problem::Problem;

#[gpui::test]
async fn the_choice_offers_a_file_and_repertoires_practised_before(cx: &mut TestAppContext) {
    review_style(cx);
    let events = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&events);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        ChooseRepertoireView::new(move |event, _| log.borrow_mut().push(event), cx)
    });
    visual.simulate_accessibility_activation();
    assert!(!a11y(visual).contains("Practised before"));
    click_debug(visual, "practice-choose-file");
    let mine = PathBuf::from("/rep/mine.pgn");
    let state = ChooseRepertoireState {
        recent: vec![
            (mine.clone(), Color::Black),
            (PathBuf::from("/rep/other.pgn"), Color::White),
        ],
        opening: Some(PathBuf::from("/rep/new.pgn")),
        problem: Some(Problem::new("It broke.", "Mend it.")),
    };
    view.update(visual, |view, cx| view.set_state(state, cx));
    let tree = a11y(visual);
    for expected in [
        "Practised before",
        "/rep/mine.pgn · Black",
        "/rep/other.pgn · White",
        "Remove /rep/mine.pgn from the list",
        "Opening /rep/new.pgn…",
        "It broke.",
    ] {
        assert!(tree.contains(expected), "missing {expected} in {tree}");
    }
    click_debug(visual, "practice-recent-0");
    click_debug(visual, "practice-forget-1");
    assert_eq!(
        events.borrow().as_slice(),
        [
            ChooseRepertoireEvent::ChooseFile,
            ChooseRepertoireEvent::Open(mine),
            ChooseRepertoireEvent::Forget(PathBuf::from("/rep/other.pgn")),
        ]
    );
}

#[gpui::test]
async fn letters_are_commands_until_a_move_is_typed(cx: &mut TestAppContext) {
    let state = training_state(Some(card(Chess::default(), &[], None)));
    let (fixture, visual) = open(cx, state);
    focus_view(&fixture, visual);
    for (key, action) in [
        ("h", PracticeAction::RevealHint),
        ("s", PracticeAction::ShowAnswer),
        ("escape", PracticeAction::BackToOverview),
    ] {
        visual.simulate_keystrokes(key);
        assert_eq!(last_action(&fixture), Some(action), "{key}");
    }
    fixture.actions.borrow_mut().clear();
    visual.simulate_keystrokes("n");
    visual.simulate_keystrokes("ctrl-h");
    assert!(actions(&fixture).is_empty(), "nothing to go on from yet");

    let mut state = fixture.state.borrow().clone().expect("state");
    training_mut(&mut state).feedback = Some(PracticeFeedback::Correct {
        played: Some("e4".to_owned()),
        opponent: None,
    });
    set_state(&fixture, visual, Some(state));
    visual.simulate_keystrokes("n");
    assert_eq!(last_action(&fixture), Some(PracticeAction::Next));
    let sounds = fixture.events.borrow().len();
    refresh(&fixture, visual);
    assert_eq!(fixture.events.borrow().len(), sounds, "one sound per move");
}

#[gpui::test]
async fn a_finished_day_says_when_to_come_back(cx: &mut TestAppContext) {
    let mut state = overview_with_lists();
    let stats = Arc::make_mut(&mut state.stats);
    stats.due_today = 0;
    stats.new_available = 0;
    state.next_due_in = Some(Duration::from_secs(600));
    let (fixture, visual) = open(cx, state);
    let tree = a11y(visual);
    assert!(tree.contains("The next card is due in 10 min."), "{tree}");
    let commands = fixture
        .view
        .read_with(visual, |view, _| view.commands(Language::English));
    assert!(!command(&commands, CommandId::Practice).enabled);

    set_state(&fixture, visual, Some(overview_without_lists()));
    assert!(a11y(visual).contains("This file has no moves to practise"));
    set_state(&fixture, visual, Some(overview_with_lists()));
    assert!(visual.debug_bounds("practice-nothing-due").is_none());
}

#[test]
fn waiting_times_use_the_largest_fitting_unit() {
    let text = |seconds| wait_text(Language::English, Duration::from_secs(seconds));
    assert_eq!(text(0), "1 min");
    assert_eq!(text(61), "2 min");
    assert_eq!(text(59 * 60), "59 min");
    assert_eq!(text(60 * 60), "1 h");
    assert_eq!(text(61 * 60), "2 h");
    assert_eq!(text(24 * 3600 - 60), "24 h");
    assert_eq!(text(24 * 3600), "1 d");
    assert_eq!(text(49 * 3600), "3 d");
}

#[gpui::test]
async fn another_repertoire_and_going_on_alone_are_chosen_in_the_overview(cx: &mut TestAppContext) {
    let (fixture, visual) = open(cx, overview_with_lists());
    click_debug(visual, "practice-auto-next");
    assert_eq!(
        last_action(&fixture),
        Some(PracticeAction::SetAutoNext(false))
    );
    click_debug(visual, "practice-button-ChooseRepertoire");
    assert_eq!(
        fixture.events.borrow().last(),
        Some(&PracticeOpeningsEvent::ChooseRepertoire)
    );
    let mut state = overview_with_lists();
    for (save, enabled) in [
        (PracticeSaveState::Saved, true),
        (PracticeSaveState::Saving, false),
        (
            PracticeSaveState::Failed(Arc::new(PracticeError::Stopped)),
            false,
        ),
    ] {
        state.save = save;
        let commands = build_commands(Some(&state), Language::English);
        let choose = command(&commands, CommandId::ChooseRepertoire);
        assert_eq!(choose.enabled, enabled, "{:?}", state.save);
    }
}
