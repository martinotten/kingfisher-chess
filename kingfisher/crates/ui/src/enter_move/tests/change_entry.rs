//! The settings for entering moves, and the wheel over a board.

use gpui::{ScrollDelta, ScrollEvent, px};
use kingfisher_app::remember_choice::{ChoiceStore, MemoryStore};

use super::*;
use crate::describe_settings::Control;
use crate::enter_move::turn_wheel::WheelTravel;
use crate::enter_move::{
    EntryChange, EntryMethod, METHOD_KEY, MoveEntry, QUEEN_KEY, SNAP_KEY, WHEEL_KEY, WheelStep,
};

fn entry(method: EntryMethod) -> MoveEntry {
    MoveEntry {
        method,
        ..MoveEntry::default()
    }
}

fn drag(machine: &mut MoveMachine, from: &str, to: &str) -> Option<Intent> {
    let _ = press(machine, from);
    machine.handle(MoveInput::PointerMove {
        square: Some(sq(to)),
    });
    release(machine, to)
}

#[test]
fn each_way_of_moving_works_only_when_it_is_chosen() {
    let position = start();
    let e4 = Some(Intent::Move(expected_uci(&position, "e2e4")));
    for (method, by_drag, by_click) in [
        (EntryMethod::Both, e4, e4),
        (EntryMethod::Drag, e4, None),
        (EntryMethod::Click, None, e4),
    ] {
        let mut machine = MoveMachine::new(&position).with_entry(entry(method));
        assert_eq!(drag(&mut machine, "e2", "e4"), by_drag, "{method:?}");
        let mut machine = MoveMachine::new(&position).with_entry(entry(method));
        let _ = click(&mut machine, "e2");
        assert_eq!(machine.selected().is_some(), by_click.is_some());
        assert_eq!(click(&mut machine, "e4"), by_click, "{method:?}");
    }
}

#[test]
fn with_clicks_only_a_piece_does_not_follow_the_pointer() {
    let mut machine = MoveMachine::new(&start()).with_entry(entry(EntryMethod::Click));
    let _ = press(&mut machine, "e2");
    machine.handle(MoveInput::PointerMove {
        square: Some(sq("e4")),
    });
    assert!(!machine.is_dragging());
    assert_eq!(machine.selected(), Some(sq("e2")));
    // Another own piece is taken up the same way.
    let _ = click(&mut machine, "d2");
    assert_eq!(machine.selected(), Some(sq("d2")));
    assert!(!machine.is_tracking_pointer());
}

#[test]
fn a_queen_comes_without_a_question_when_that_is_chosen() {
    let position = from_fen("3n3k/4P3/8/8/8/8/8/4K3 w - - 0 1");
    let queen = MoveEntry {
        promote_to_queen: true,
        ..MoveEntry::default()
    };
    for (to, uci) in [("e8", "e7e8q"), ("d8", "e7d8q")] {
        let mut machine = MoveMachine::new(&position).with_entry(queen);
        let _ = click(&mut machine, "e7");
        let expected = Intent::Move(expected_uci(&position, uci));
        assert_eq!(click(&mut machine, to), Some(expected));
        assert!(machine.promotion().is_none());
        assert_eq!(machine.selected(), None);
    }
    // Typing still reaches every piece.
    let mut machine = MoveMachine::new(&position).with_entry(queen);
    start_cursor(&mut machine);
    type_text(&mut machine, "e8=N");
    let knight = Intent::Move(expected_uci(&position, "e7e8n"));
    assert_eq!(key(&mut machine, KeyInput::Enter), Some(knight));
}

#[test]
fn a_drawn_arrow_is_straightened_unless_that_is_turned_off() {
    let position = start();
    for (snap_arrows, end) in [(true, "e4"), (false, "f4")] {
        let entry = MoveEntry {
            snap_arrows,
            ..MoveEntry::default()
        };
        let mut machine = MoveMachine::new(&position).with_entry(entry);
        let (from, to, color) = (sq("e1"), sq(end), ShapeColor::Green);
        machine.handle(MoveInput::PointerDown {
            square: Some(from),
            button: PointerButton::Right,
            modifiers: Modifiers::default(),
        });
        let drawn = Some(sq("f4"));
        machine.handle(MoveInput::PointerMove { square: drawn });
        let preview = Some(ShapePreview::Arrow { from, to, color });
        assert_eq!(machine.shape_preview(), preview);
        let arrow = Some(Intent::DrawArrow { from, to, color });
        assert_eq!(
            machine.handle(MoveInput::PointerUp { square: drawn }),
            arrow
        );
    }
}

#[test]
fn the_settings_survive_a_restart_and_broken_ones_fall_back() {
    let store = MemoryStore::new();
    assert_eq!(MoveEntry::load(&store), (MoveEntry::default(), false));
    let mut chosen = MoveEntry::default();
    for change in [
        EntryChange::Method(EntryMethod::Drag),
        EntryChange::PromoteToQueen(true),
        EntryChange::SnapArrows(false),
        EntryChange::Wheel(false),
    ] {
        chosen = chosen.changed(change);
    }
    chosen.save(&store).expect("saved");
    assert_eq!(MoveEntry::load(&store), (chosen, false));
    let stored = [METHOD_KEY, QUEEN_KEY, SNAP_KEY, WHEEL_KEY].map(|key| store.read(key));
    let expected = ["\"drag\"", "true", "false", "false"].map(|value| Some(value.to_owned()));
    assert_eq!(stored, expected);
    assert_eq!(chosen.changed(EntryChange::Reset), MoveEntry::default());
    for key in [METHOD_KEY, QUEEN_KEY, SNAP_KEY, WHEEL_KEY] {
        let store = MemoryStore::new();
        store.write(key, "\"other\"").expect("written");
        assert_eq!(MoveEntry::load(&store), (MoveEntry::default(), true));
    }
}

#[test]
fn the_rows_offer_the_other_state_and_mark_the_current_one() {
    let rows = entry(EntryMethod::Click).rows(Language::English);
    let ids: Vec<_> = rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(
        ids,
        ["entry-method", "promote-to-queen", "snap-arrows", "wheel"]
    );
    let Control::Choices(choices) = &rows[0].control else {
        panic!("choices expected");
    };
    for choice in choices {
        assert_eq!(choice.selected, choice.id == "click");
        let after = MoveEntry::default()
            .changed(choice.change)
            .rows(Language::English);
        let Control::Choices(after) = &after[0].control else {
            panic!("choices expected");
        };
        let selected = after.iter().find(|choice| choice.selected);
        assert_eq!(selected.map(|choice| choice.id), Some(choice.id));
    }
    let toggles = [
        EntryChange::PromoteToQueen(true),
        EntryChange::SnapArrows(false),
        EntryChange::Wheel(false),
    ];
    for (row, change) in rows[1..].iter().zip(toggles) {
        assert!(matches!(&row.control, Control::Toggle { change: asked, .. } if *asked == change));
    }
}

#[test]
fn a_wheel_steps_at_each_notch_and_a_touchpad_after_some_way() {
    let lines = |y| ScrollDelta::Lines(gpui::point(0.0, y));
    let pixels = |y| ScrollDelta::Pixels(gpui::point(px(0.0), px(y)));
    let (back, forward) = (Some(WheelStep::Back), Some(WheelStep::Forward));
    let mut wheel = WheelTravel::default();
    for (index, (delta, expected)) in [
        (lines(1.0), back),
        (lines(-3.0), forward),
        (lines(0.0), None),
        (pixels(-25.0), None),
        (pixels(-15.0), forward),
        (pixels(-39.0), None),
        // Turning round forgets the way so far.
        (pixels(30.0), None),
        (pixels(10.0), back),
        (pixels(20.0), None),
        (lines(0.0), None),
        (pixels(20.0), None),
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(wheel.step(delta), expected, "step {index}");
    }
}

#[gpui::test]
async fn the_wheel_is_reported_only_when_it_is_wanted_and_switched_on(cx: &mut TestAppContext) {
    cx.update(|cx| apply_theme(cx, ThemeSettings::default(), false));
    let steps = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&steps);
    let (_, visual) = cx.add_window_view(move |_, cx| {
        EnterMoveView::new(cx, &start())
            .side(320.0)
            .on_wheel(move |step, _, _| log.borrow_mut().push(step))
    });
    draw(visual);
    let position = visual
        .debug_bounds("enter-move-hit")
        .expect("board")
        .center();
    let turn = |visual: &mut gpui::VisualTestContext, y: f32| {
        visual.simulate_event(ScrollEvent {
            position,
            delta: ScrollDelta::Lines(gpui::point(0.0, y)),
            ..ScrollEvent::default()
        });
        draw(visual);
    };
    turn(visual, 1.0);
    turn(visual, -1.0);
    assert_eq!(*steps.borrow(), [WheelStep::Back, WheelStep::Forward]);
    visual.update(|_, cx| {
        MoveEntry::default()
            .changed(EntryChange::Wheel(false))
            .apply(cx)
    });
    turn(visual, 1.0);
    assert_eq!(steps.borrow().len(), 2);
}
