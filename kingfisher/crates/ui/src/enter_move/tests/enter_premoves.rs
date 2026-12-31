//! Moves entered while the other side thinks.

use super::*;

fn waiting(fen: &str) -> MoveMachine {
    MoveMachine::new(&from_fen(fen)).with_premove(true)
}

fn queued(from: &str, to: &str, promotion: Option<Role>) -> Option<Intent> {
    Some(Intent::QueuePremove(Premove::new(
        sq(from),
        sq(to),
        promotion,
    )))
}

fn targets(fen: &str, from: &str) -> Vec<String> {
    let mut machine = waiting(fen);
    let _ = click(&mut machine, from);
    let mut names: Vec<_> = machine
        .destinations()
        .into_iter()
        .map(|square| square.to_string())
        .collect();
    names.sort();
    names
}

const AFTER_E4: &str = "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 1";
const AFTER_E5: &str = "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2";

#[test]
fn only_the_waiting_side_enters_moves_in_advance() {
    let mut machine = MoveMachine::new(&from_fen(AFTER_E4));
    let _ = click(&mut machine, "d2");
    assert_eq!(machine.selected(), None);

    let mut machine = waiting(AFTER_E4);
    // The pieces of the thinking side and empty squares cannot be taken up.
    for square in ["e7", "e5"] {
        let _ = click(&mut machine, square);
        assert_eq!(machine.selected(), None);
    }
    assert_eq!(click(&mut machine, "d2"), None);
    assert_eq!(machine.selected(), Some(sq("d2")));
    assert_eq!(click(&mut machine, "d4"), queued("d2", "d4", None));
    assert_eq!(machine.selected(), None);
}

#[test]
fn a_premove_may_capture_and_recapture_on_an_own_piece() {
    // 1. e4 e5: d4 now, and exd5 in case Black takes there.
    let mut machine = waiting("rnbqkbnr/ppp1pppp/8/3p4/4P3/8/PPPP1PPP/RNBQKBNR b KQkq - 0 2");
    let _ = click(&mut machine, "e4");
    assert_eq!(click(&mut machine, "d5"), queued("e4", "d5", None));
    // The knight covers the pawn: Black may take it first.
    let _ = click(&mut machine, "b1");
    assert_eq!(click(&mut machine, "d2"), queued("b1", "d2", None));
    let _ = press(&mut machine, "f1");
    machine.handle(MoveInput::PointerMove {
        square: Some(sq("d5")),
    });
    // A bishop does not get from f1 to d5, on no board.
    assert_eq!(release(&mut machine, "d5"), None);
    assert_eq!(machine.selected(), None);
    let _ = press(&mut machine, "g1");
    machine.handle(MoveInput::PointerMove {
        square: Some(sq("f3")),
    });
    assert_eq!(release(&mut machine, "f3"), queued("g1", "f3", None));
}

#[test]
fn an_own_piece_out_of_reach_is_taken_up_instead() {
    let mut machine = waiting(AFTER_E4);
    let _ = click(&mut machine, "b1");
    assert_eq!(click(&mut machine, "g1"), None);
    assert_eq!(machine.selected(), Some(sq("g1")));
    assert_eq!(click(&mut machine, "g1"), None);
    assert_eq!(machine.selected(), None);
}

#[test]
fn a_piece_shows_every_square_it_can_reach_on_an_empty_board() {
    assert_eq!(targets(AFTER_E4, "b1"), ["a3", "c3", "d2"]);
    assert_eq!(targets(AFTER_E4, "d2"), ["c3", "d3", "d4", "e3"]);
    assert_eq!(targets(AFTER_E4, "e4"), ["d5", "e5", "f5"]);
    assert_eq!(targets(AFTER_E5, "d7"), ["c6", "d5", "d6", "e6"]);
    assert_eq!(targets(AFTER_E4, "a1").len(), 14);
    assert_eq!(targets("4k3/8/8/8/8/8/8/4K2B b - - 0 1", "h1").len(), 7);
}

#[test]
fn castling_is_offered_while_the_right_lasts() {
    let king = |rights: &str| {
        let fen = format!("r3k2r/8/8/8/8/8/8/R3K2R b {rights} - 0 1");
        targets(&fen, "e1")
    };
    let steps = ["d1", "d2", "e2", "f1", "f2"];
    assert_eq!(king("-"), steps);
    assert_eq!(king("K"), ["d1", "d2", "e2", "f1", "f2", "g1", "h1"]);
    assert_eq!(king("Qkq"), ["a1", "c1", "d1", "d2", "e2", "f1", "f2"]);
    assert_eq!(
        targets("r3k2r/8/8/8/8/8/8/R3K2R w k - 0 1", "e8"),
        ["d7", "d8", "e7", "f7", "f8", "g8", "h8"]
    );
}

#[test]
fn a_pawn_reaching_the_last_rank_becomes_a_queen() {
    let mut white = waiting("6k1/3P4/8/8/8/8/3p4/6K1 b - - 0 1");
    let _ = click(&mut white, "d7");
    assert_eq!(
        click(&mut white, "e8"),
        queued("d7", "e8", Some(Role::Queen))
    );
    let mut black = waiting("6k1/3P4/8/8/8/8/3p4/6K1 w - - 0 1");
    let _ = click(&mut black, "d2");
    assert_eq!(
        click(&mut black, "d1"),
        queued("d2", "d1", Some(Role::Queen))
    );
    // A piece of another kind keeps its kind there.
    let mut king = waiting("8/4k3/8/8/8/8/8/4K3 w - - 0 1");
    let _ = click(&mut king, "e7");
    assert_eq!(click(&mut king, "e8"), queued("e7", "e8", None));
}

#[test]
fn the_keyboard_enters_a_premove_with_the_cursor_or_by_typing() {
    let mut machine = waiting(AFTER_E4).with_cursor(sq("d2"));
    start_cursor(&mut machine);
    for step in [KeyInput::Enter, KeyInput::Up, KeyInput::Up] {
        assert_eq!(key(&mut machine, step), None);
    }
    assert_eq!(key(&mut machine, KeyInput::Enter), queued("d2", "d4", None));

    type_text(&mut machine, "Nf");
    assert_eq!(machine.entry_validation(), EntryValidation::Incomplete);
    type_text(&mut machine, "3");
    assert_eq!(key(&mut machine, KeyInput::Enter), queued("g1", "f3", None));
    assert_eq!(machine.typed(), "");
    type_text(&mut machine, "e7e5");
    assert_eq!(machine.entry_validation(), EntryValidation::Invalid);
}

#[test]
fn typed_castling_and_promotion_keep_their_meaning() {
    let mut machine = waiting("4k3/P7/8/8/8/8/8/4K2R b K - 0 1");
    start_cursor(&mut machine);
    type_text(&mut machine, "O-O");
    assert_eq!(key(&mut machine, KeyInput::Enter), queued("e1", "g1", None));
    type_text(&mut machine, "a8=N");
    assert_eq!(
        key(&mut machine, KeyInput::Enter),
        queued("a7", "a8", Some(Role::Knight))
    );
}

#[test]
fn nothing_can_be_typed_while_the_other_side_is_in_check() {
    let mut machine = waiting("4k3/8/8/8/8/8/8/K3R3 b - - 0 1");
    start_cursor(&mut machine);
    assert_eq!(machine.entry_validation(), EntryValidation::Empty);
    type_text(&mut machine, "Kb1");
    assert_eq!(machine.entry_validation(), EntryValidation::Invalid);
    assert_eq!(key(&mut machine, KeyInput::Enter), None);
}

fn state(position: &Chess, premove_allowed: bool) -> BoardState {
    BoardState {
        premove_allowed,
        ..BoardState::new(position)
    }
}

fn show(fixture: &mut ViewFixture, state: BoardState) {
    fixture.visual.update(|_, cx| {
        fixture
            .view
            .update(cx, |view, cx| view.set_state(state, cx));
    });
}

#[gpui::test]
async fn a_held_piece_stays_in_the_hand_when_the_other_side_moves(cx: &mut TestAppContext) {
    let before = from_fen(AFTER_E4);
    let mut fixture = view_fixture(cx, before.clone());
    show(&mut fixture, state(&before, true));
    let held = |fixture: &ViewFixture, visual: &gpui::VisualTestContext| {
        fixture.view.read_with(visual, |view, _| {
            let machine = view.machine();
            let hand = (machine.selected(), machine.drag_origin());
            (hand, machine.drag_target(), machine.typed().to_owned())
        })
    };
    let grab = |fixture: &mut ViewFixture, square: &str| {
        let square = sq(square);
        fixture.visual.update(|window, cx| {
            fixture.view.update(cx, |view, cx| {
                let input = MoveInput::PointerDown {
                    square: Some(square),
                    button: PointerButton::Left,
                    modifiers: Modifiers::default(),
                };
                view.dispatch(input, window, cx);
                let target = Some(sq("f3"));
                view.dispatch(MoveInput::PointerMove { square: target }, window, cx);
            });
        });
    };
    grab(&mut fixture, "g1");
    show(&mut fixture, state(&from_fen(AFTER_E5), false));
    let visual = fixture.visual.clone();
    let hand = (Some(sq("g1")), Some(sq("g1")));
    assert_eq!(
        held(&fixture, &visual),
        (hand, Some(sq("f3")), String::new())
    );
    // Let go, it is an ordinary move now.
    fixture.visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| {
            let square = Some(sq("f3"));
            view.dispatch(MoveInput::PointerUp { square }, window, cx);
        });
    });
    let last = fixture.intents.borrow().last().copied();
    assert!(matches!(last, Some(Intent::Move(chosen)) if chosen.to() == sq("f3")));

    // A captured piece is gone from the hand.
    show(&mut fixture, state(&before, true));
    grab(&mut fixture, "g1");
    let captured = from_fen("rnbqkb1r/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBnR w KQkq - 0 2");
    show(&mut fixture, state(&captured, false));
    assert_eq!(held(&fixture, &visual), ((None, None), None, String::new()));
}

#[gpui::test]
async fn a_half_typed_premove_goes_on_as_a_move(cx: &mut TestAppContext) {
    let before = from_fen(AFTER_E4);
    let mut fixture = view_fixture(cx, before.clone());
    show(&mut fixture, state(&before, true));
    fixture.visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| view.focus(window, cx));
    });
    fixture.visual.simulate_keystrokes("enter");
    fixture.visual.simulate_input("Nf");
    show(&mut fixture, state(&from_fen(AFTER_E5), false));
    fixture.visual.simulate_input("3");
    fixture.visual.simulate_keystrokes("enter");
    let last = fixture.intents.borrow().last().copied();
    assert!(matches!(last, Some(Intent::Move(chosen)) if chosen.to() == sq("f3")));
}
