use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Entity, Focusable as _, Modifiers, TestAppContext, VisualTestContext, px, size};
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Move};

use super::*;
use crate::apply_theme::{ThemeSettings, apply_theme, selected_labels};
use crate::translate_text::Language;

type Chosen = Rc<RefCell<Vec<Move>>>;

fn played(uci: &str) -> PlayedMove {
    let parsed: UciMove = uci.parse().unwrap();
    PlayedMove {
        chess_move: parsed.to_move(&Chess::new()).unwrap(),
        san: uci.to_owned(),
        games: 4,
        white: 2,
        draws: 1,
        black: 1,
        average_rating: None,
    }
}

fn content(moves: &[&str]) -> PlayedMoves {
    PlayedMoves {
        total: 4,
        last_year: None,
        moves: moves.iter().map(|uci| played(uci)).collect(),
    }
}

fn open(cx: &mut TestAppContext) -> (Entity<PlayedMovesView>, Chosen, &mut VisualTestContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let chosen = Chosen::default();
    let sink = Rc::clone(&chosen);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        PlayedMovesView::new(move |mv, _| sink.borrow_mut().push(mv), cx)
    });
    visual.simulate_resize(size(px(400.0), px(600.0)));
    (view, chosen, visual)
}

fn show(
    view: &Entity<PlayedMovesView>,
    visual: &mut VisualTestContext,
    content: PlayedMoves,
    stale: bool,
) {
    view.update(visual, |view, cx| view.show(content, stale, cx));
    visual.run_until_parked();
}

#[gpui::test]
async fn keys_choose_a_move_and_stop_at_both_ends(cx: &mut TestAppContext) {
    let (view, chosen, visual) = open(cx);
    show(&view, visual, content(&["e2e4", "d2d4", "g1f3"]), false);
    visual.update(|window, cx| window.focus(&view.focus_handle(cx), cx));
    visual.simulate_keystrokes("up enter down enter end down enter home enter");
    let selected = selected_labels(visual);
    assert_eq!(selected.len(), 1, "{selected:?}");
    assert!(selected[0].contains("e2e4"), "{selected:?}");
    let names: Vec<_> = chosen.borrow().iter().map(ToString::to_string).collect();
    assert_eq!(names, ["e2-e4", "d2-d4", "Ng1-f3", "e2-e4"]);
}

#[gpui::test]
async fn a_shorter_list_keeps_a_move_active(cx: &mut TestAppContext) {
    let (view, chosen, visual) = open(cx);
    show(&view, visual, content(&["e2e4", "d2d4", "g1f3"]), false);
    visual.update(|window, cx| window.focus(&view.focus_handle(cx), cx));
    visual.simulate_keystrokes("end");
    show(&view, visual, content(&["e2e4", "d2d4"]), false);
    visual.simulate_keystrokes("enter");
    assert_eq!(*chosen.borrow(), [played("d2d4").chess_move]);
    show(&view, visual, content(&[]), false);
    visual.simulate_keystrokes("down enter");
    assert_eq!(chosen.borrow().len(), 1);
    assert!(visual.debug_bounds("explore-move-0").is_none());
}

#[gpui::test]
async fn moves_of_an_earlier_position_cannot_be_chosen(cx: &mut TestAppContext) {
    let (view, chosen, visual) = open(cx);
    show(&view, visual, content(&["e2e4", "d2d4"]), true);
    let row = visual.debug_bounds("explore-move-1").unwrap().center();
    visual.simulate_click(row, Modifiers::none());
    assert_eq!(chosen.borrow().len(), 0);
    show(&view, visual, content(&["e2e4", "d2d4"]), false);
    visual.simulate_click(row, Modifiers::none());
    assert_eq!(*chosen.borrow(), [played("d2d4").chess_move]);
}

#[gpui::test]
async fn an_empty_list_tells_whether_games_were_played_here(cx: &mut TestAppContext) {
    let (view, _, visual) = open(cx);
    visual.simulate_accessibility_activation();
    for (total, text) in [
        (0, "No games reached this position."),
        (4, "The games end here."),
    ] {
        let mut content = content(&[]);
        content.total = total;
        show(&view, visual, content, false);
        let tree = visual.update(|window, _| window.debug_a11y_tree_json());
        assert!(tree.expect("accessibility").contains(text), "{text}");
    }
}
