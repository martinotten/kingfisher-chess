//! Pieces sliding to their square when the board shows another position.

use super::*;
use crate::draw_board::{BoardChange, BoardDisplay, Slide, SlideSpeed};

fn under_way(fixture: &ViewFixture) -> Vec<(String, String)> {
    fixture.view.read_with(&fixture.visual, |view, _| {
        let slides = view.sliding.slides.as_ref();
        let pieces: &[Slide] = slides.map_or(&[], |slides| slides.pieces());
        let names = pieces.iter();
        names
            .map(|slide| (slide.from.to_string(), slide.to.to_string()))
            .collect()
    })
}

fn show(fixture: &mut ViewFixture, position: &Chess) {
    let state = BoardState::new(position);
    fixture.visual.update(|_, cx| {
        fixture
            .view
            .update(cx, |view, cx| view.set_state(state, cx));
    });
}

fn after_e4() -> Chess {
    black_to_move()
}

#[gpui::test]
async fn a_shown_move_slides_once_and_then_rests(cx: &mut TestAppContext) {
    let mut fixture = view_fixture(cx, start());
    show(&mut fixture, &start());
    assert!(under_way(&fixture).is_empty());
    show(&mut fixture, &after_e4());
    assert_eq!(under_way(&fixture), [("e2".to_owned(), "e4".to_owned())]);
    // Showing the same position again does not start over.
    show(&mut fixture, &after_e4());
    assert_eq!(under_way(&fixture).len(), 1);
    let time = SlideSpeed::Normal.duration().expect("time");
    fixture.visual.executor().advance_clock(time);
    fixture.visual.run_until_parked();
    assert!(under_way(&fixture).is_empty());
}

#[gpui::test]
async fn a_dropped_piece_and_switched_off_slides_jump(cx: &mut TestAppContext) {
    let mut fixture = view_fixture(cx, start());
    fixture.visual.update(|_, cx| {
        fixture
            .view
            .update(cx, |view, _| view.sliding.dropped = Some(sq("e4")));
    });
    show(&mut fixture, &after_e4());
    assert!(under_way(&fixture).is_empty());
    // Only the drop itself jumps; going back slides.
    show(&mut fixture, &start());
    assert_eq!(under_way(&fixture).len(), 1);
    fixture.visual.update(|_, cx| {
        let off = BoardChange::Slide(SlideSpeed::Off);
        BoardDisplay::current(cx).changed(off).apply(cx);
    });
    show(&mut fixture, &after_e4());
    assert!(under_way(&fixture).is_empty());
}

#[gpui::test]
async fn dragging_a_piece_remembers_where_it_was_let_go(cx: &mut TestAppContext) {
    let mut fixture = view_fixture(cx, start());
    let geometry = fixture
        .view
        .read_with(&fixture.visual, |view, _| view.geometry());
    let (from, to) = (
        center_for(&mut fixture, "e2", geometry),
        center_for(&mut fixture, "e4", geometry),
    );
    let (left, none) = (gpui::MouseButton::Left, GpuiModifiers::default());
    fixture.visual.simulate_mouse_down(from, left, none);
    fixture.visual.simulate_mouse_move(to, left, none);
    fixture.visual.simulate_mouse_up(to, left, none);
    show(&mut fixture, &after_e4());
    assert!(under_way(&fixture).is_empty());
    // Two clicks leave the piece where it was, so it slides.
    show(&mut fixture, &start());
    fixture.visual.simulate_click(from, none);
    fixture.visual.simulate_click(to, none);
    show(&mut fixture, &after_e4());
    assert_eq!(under_way(&fixture).len(), 1);
}
