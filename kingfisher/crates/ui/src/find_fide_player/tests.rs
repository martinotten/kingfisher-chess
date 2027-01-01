use std::cell::RefCell;

use gpui::{Modifiers, TestAppContext};

use super::*;
use crate::apply_theme::{ThemeSettings, apply_theme};

fn listed(title: Option<&str>, federation: Option<&str>, inactive: bool) -> FidePlayer {
    FidePlayer {
        id: 1_503_014,
        name: "Carlsen, Magnus".into(),
        title: title.map(Into::into),
        federation: federation.map(Into::into),
        year: federation.map(|_| 1990),
        standard: federation.map(|_| 2804),
        rapid: None,
        blitz: federation.map(|_| 2867),
        inactive,
    }
}

#[gpui::test]
fn every_answer_is_shown_and_read_out(cx: &mut TestAppContext) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&events);
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::German.apply(cx);
    });
    let (view, visual) = cx.add_window_view(move |_, _| {
        FindFidePlayerView::new(move |event, _| seen.borrow_mut().push(event))
    });
    visual.simulate_accessibility_activation();
    let mut show = |state| {
        view.update(visual, |view, cx| view.set_state(state, cx));
        visual.run_until_parked();
        visual.update(|window, _| window.refresh());
        visual.run_until_parked();
        let tree = visual.update(|window, _| window.debug_a11y_tree_json());
        tree.expect("a tree")
    };
    assert!(show(FideState::NotAsked).contains("Bei der FIDE nachschlagen"));
    assert!(show(FideState::Asking).contains("Ratingliste wird gefragt"));
    assert!(show(FideState::Found(vec![])).contains("Die FIDE führt niemanden"));
    let unreadable = FideError::InvalidResponse {
        message: "why".into(),
    };
    assert!(show(FideState::Failed(unreadable)).contains("Erneut versuchen"));
    let players = vec![
        listed(Some("GM"), Some("NOR"), false),
        listed(None, None, true),
    ];
    let tree = show(FideState::Found(players));
    for text in [
        "\"GM Carlsen, Magnus, NOR · Jahrgang 1990 · Klassisch 2804 · Blitz 2867\"",
        "\"Carlsen, Magnus, inaktiv\"",
        "FIDE-Seite von GM Carlsen, Magnus öffnen",
    ] {
        assert!(tree.contains(text), "{text} is missing in {tree}");
    }

    let open = visual.debug_bounds("player-fide-open-1").expect("a button");
    visual.simulate_click(open.center(), Modifiers::none());
    let page = "https://ratings.fide.com/profile/1503014".to_owned();
    assert_eq!(*events.borrow(), [FindFidePlayerEvent::OpenPage(page)]);
}
