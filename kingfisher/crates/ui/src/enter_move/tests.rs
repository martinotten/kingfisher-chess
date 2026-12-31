use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AppContext, Focusable, InteractiveElement, Modifiers as GpuiModifiers, MouseButton,
    ParentElement, Styled, TestAppContext,
};
use shakmaty::{CastlingMode, Chess, Move, Role, Square, fen::Fen, uci::UciMove};

use super::render_enter_move::EnterMoveView;
use super::resolve_intent::{
    EntryValidation, Intent, KeyInput, KeyResult, Modifiers, MoveInput, MoveMachine, PointerButton,
    Premove, ShapePreview,
};
use super::{BoardState, describe_square, square_name};
use crate::apply_theme::{ThemeSettings, apply_theme};
use crate::draw_board::{Arrow, BoardGeometry, Circle, Coordinates, Orientation, ShapeColor};
use crate::translate_text::Language;

fn sq(name: &str) -> Square {
    name.parse().expect("square")
}

fn start() -> Chess {
    Chess::new()
}

fn from_fen(fen: &str) -> Chess {
    let parsed: Fen = fen.parse().expect("fen");
    parsed
        .into_setup()
        .position(CastlingMode::Standard)
        .expect("legal position")
}

fn from_fen960(fen: &str) -> Chess {
    let parsed: Fen = fen.parse().expect("fen");
    parsed
        .into_setup()
        .position(CastlingMode::Chess960)
        .expect("legal chess960 position")
}

fn expected_uci(position: &Chess, uci: &str) -> Move {
    let parsed: UciMove = uci.parse().expect("uci");
    parsed.to_move(position).expect("legal uci")
}

fn press(machine: &mut MoveMachine, square: &str) -> Option<Intent> {
    machine.handle(MoveInput::PointerDown {
        square: Some(sq(square)),
        button: PointerButton::Left,
        modifiers: Modifiers::default(),
    })
}

fn release(machine: &mut MoveMachine, square: &str) -> Option<Intent> {
    machine.handle(MoveInput::PointerUp {
        square: Some(sq(square)),
    })
}

fn click(machine: &mut MoveMachine, square: &str) -> Option<Intent> {
    let down = press(machine, square);
    let up = release(machine, square);
    down.or(up)
}

fn right_gesture(
    machine: &mut MoveMachine,
    from: &str,
    to: &str,
    mods: Modifiers,
) -> Option<Intent> {
    let _ = machine.handle(MoveInput::PointerDown {
        square: Some(sq(from)),
        button: PointerButton::Right,
        modifiers: mods,
    });
    let _ = machine.handle(MoveInput::PointerMove {
        square: Some(sq(to)),
    });
    machine.handle(MoveInput::PointerUp {
        square: Some(sq(to)),
    })
}

fn key(machine: &mut MoveMachine, input: KeyInput) -> Option<Intent> {
    machine.handle(MoveInput::Key(input))
}

fn start_cursor(machine: &mut MoveMachine) {
    assert_eq!(key(machine, KeyInput::Space), None);
    assert!(machine.cursor_mode());
}

fn type_text(machine: &mut MoveMachine, text: &str) {
    for character in text.chars() {
        let _ = key(machine, KeyInput::Character(character));
    }
}

#[test]
fn click_click_plays_a_legal_move_and_offers_destinations() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    assert_eq!(click(&mut machine, "e2"), None);
    assert_eq!(machine.selected(), Some(sq("e2")));
    assert_eq!(machine.destinations(), vec![sq("e3"), sq("e4")]);
    let intent = press(&mut machine, "e4");
    assert_eq!(intent, Some(Intent::Move(expected_uci(&position, "e2e4"))));
    assert_eq!(release(&mut machine, "e4"), None);
    assert_eq!(machine.selected(), None);
    assert!(machine.destinations().is_empty());
}

#[test]
fn drag_and_drop_plays_a_legal_move_and_tracks_dragging() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    assert_eq!(press(&mut machine, "e2"), None);
    assert!(!machine.is_dragging());
    machine.handle(MoveInput::PointerMove {
        square: Some(sq("e2")),
    });
    assert!(!machine.is_dragging());
    machine.handle(MoveInput::PointerMove {
        square: Some(sq("e4")),
    });
    assert!(machine.is_dragging());
    assert_eq!(machine.drag_origin(), Some(sq("e2")));
    assert_eq!(
        release(&mut machine, "e4"),
        Some(Intent::Move(expected_uci(&position, "e2e4")))
    );
    assert!(!machine.is_dragging());
    assert_eq!(machine.drag_origin(), None);
    assert_eq!(machine.selected(), None);
}

#[test]
fn drag_released_off_the_move_target_clears_selection() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    let _ = press(&mut machine, "e2");
    machine.handle(MoveInput::PointerMove {
        square: Some(sq("e5")),
    });
    assert_eq!(release(&mut machine, "e5"), None);
    assert_eq!(machine.selected(), None);
    assert!(!machine.is_dragging());
    let _ = press(&mut machine, "e2");
    assert_eq!(release(&mut machine, "e2"), None);
    assert_eq!(machine.selected(), Some(sq("e2")));
}

#[test]
fn illegal_clicks_clear_the_selection() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    assert_eq!(click(&mut machine, "e4"), None);
    assert_eq!(machine.selected(), None);
    assert_eq!(click(&mut machine, "e2"), None);
    assert_eq!(click(&mut machine, "e5"), None);
    assert_eq!(machine.selected(), None);
}

#[test]
fn clicking_another_own_piece_reselects_and_same_square_toggles() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    assert_eq!(click(&mut machine, "e2"), None);
    assert_eq!(click(&mut machine, "d2"), None);
    assert_eq!(machine.selected(), Some(sq("d2")));
    assert_eq!(click(&mut machine, "d2"), None);
    assert_eq!(machine.selected(), None);
}

#[test]
fn pointer_events_outside_the_board_are_handled_safely() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    machine.handle(MoveInput::PointerDown {
        square: None,
        button: PointerButton::Left,
        modifiers: Modifiers::default(),
    });
    assert_eq!(machine.selected(), None);
    assert_eq!(machine.handle(MoveInput::PointerUp { square: None }), None);
    let _ = press(&mut machine, "e2");
    assert_eq!(machine.handle(MoveInput::PointerUp { square: None }), None);
    assert_eq!(machine.selected(), None);
    machine.handle(MoveInput::PointerMove { square: None });
    assert!(!machine.is_dragging());
}

#[test]
fn promotion_offers_all_four_roles_and_keyboard_underpromotion() {
    let position = from_fen("k7/4P3/8/8/8/8/8/4K3 w - - 0 1");
    for (character, role) in [
        ('q', Role::Queen),
        ('r', Role::Rook),
        ('b', Role::Bishop),
        ('n', Role::Knight),
        ('N', Role::Knight),
    ] {
        let mut machine = MoveMachine::new(&position);
        let _ = click(&mut machine, "e7");
        assert_eq!(click(&mut machine, "e8"), None);
        let choice = machine.promotion().expect("promotion choice");
        assert_eq!(
            choice.options,
            vec![Role::Queen, Role::Rook, Role::Bishop, Role::Knight]
        );
        assert_eq!(choice.selected, Role::Queen);
        let intent = key(&mut machine, KeyInput::Character(character));
        let expected = Intent::Move(expected_uci(
            &position,
            &format!("e7e8{}", character.to_ascii_lowercase()),
        ));
        assert_eq!(intent, Some(expected));
        assert!(machine.promotion().is_none());
        assert_eq!(
            role,
            match character {
                'q' => Role::Queen,
                'r' => Role::Rook,
                'b' => Role::Bishop,
                _ => Role::Knight,
            }
        );
    }
}

#[test]
fn promotion_choice_cycles_with_arrows_and_confirms() {
    let position = from_fen("k7/4P3/8/8/8/8/8/4K3 w - - 0 1");
    let mut machine = MoveMachine::new(&position);
    let _ = click(&mut machine, "e7");
    let _ = click(&mut machine, "e8");
    assert_eq!(key(&mut machine, KeyInput::Right), None);
    assert_eq!(machine.promotion().expect("choice").selected, Role::Rook);
    assert_eq!(key(&mut machine, KeyInput::Down), None);
    assert_eq!(machine.promotion().expect("choice").selected, Role::Bishop);
    assert_eq!(key(&mut machine, KeyInput::Left), None);
    assert_eq!(machine.promotion().expect("choice").selected, Role::Rook);
    let intent = key(&mut machine, KeyInput::Enter);
    assert_eq!(intent, Some(Intent::Move(expected_uci(&position, "e7e8r"))));
    assert!(machine.promotion().is_none());
}

#[test]
fn escape_cancels_a_promotion_choice() {
    let position = from_fen("k7/4P3/8/8/8/8/8/4K3 w - - 0 1");
    let mut machine = MoveMachine::new(&position);
    let _ = click(&mut machine, "e7");
    let _ = click(&mut machine, "e8");
    assert_eq!(key(&mut machine, KeyInput::Escape), None);
    assert!(machine.promotion().is_none());
    assert_eq!(click(&mut machine, "e7"), None);
    assert!(machine.promotion().is_none());
}

#[test]
fn promotion_accepts_pointer_choice_and_ignores_invalid_roles() {
    let position = from_fen("k7/4P3/8/8/8/8/8/4K3 w - - 0 1");
    let mut machine = MoveMachine::new(&position);
    assert_eq!(machine.handle(MoveInput::PickPromotion(Role::Rook)), None);
    let _ = click(&mut machine, "e7");
    let _ = click(&mut machine, "e8");
    assert_eq!(machine.handle(MoveInput::PickPromotion(Role::Pawn)), None);
    assert!(machine.promotion().is_some());
    assert_eq!(
        machine.handle(MoveInput::PickPromotion(Role::Bishop)),
        Some(Intent::Move(expected_uci(&position, "e7e8b")))
    );
    assert!(machine.promotion().is_none());
}

#[test]
fn clicking_unknown_promotion_character_keeps_the_choice() {
    let position = from_fen("k7/4P3/8/8/8/8/8/4K3 w - - 0 1");
    let mut machine = MoveMachine::new(&position);
    let _ = click(&mut machine, "e7");
    let _ = click(&mut machine, "e8");
    assert_eq!(key(&mut machine, KeyInput::Character('z')), None);
    assert!(machine.promotion().is_some());
    assert_eq!(key(&mut machine, KeyInput::Backspace), None);
    assert!(machine.promotion().is_some());
    let _ = key(&mut machine, KeyInput::Escape);
    assert!(machine.promotion().is_none());
}

#[test]
fn castling_accepts_king_to_rook_and_king_two_squares() {
    let position = from_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1");
    for (from, target, uci) in [
        ("e1", "g1", "e1h1"),
        ("e1", "h1", "e1h1"),
        ("e1", "c1", "e1a1"),
        ("e1", "a1", "e1a1"),
    ] {
        let mut machine = MoveMachine::new(&position);
        assert_eq!(click(&mut machine, from), None);
        let destinations = machine.destinations();
        assert!(destinations.contains(&sq("g1")));
        assert!(destinations.contains(&sq("c1")));
        let intent = press(&mut machine, target);
        let expected = Intent::Move(expected_uci(&position, uci));
        assert_eq!(intent, Some(expected));
        let _ = release(&mut machine, target);
    }
}

#[test]
fn chess960_castling_accepts_rook_and_king_destination() {
    let position = from_fen960("4k3/8/8/8/8/8/8/1K5R w H - 0 1");
    for target in ["h1", "g1"] {
        let mut machine = MoveMachine::new(&position);
        let _ = click(&mut machine, "b1");
        let intent = press(&mut machine, target);
        let Some(Intent::Move(Move::Castle { king, rook })) = intent else {
            panic!("expected castle, got {intent:?}");
        };
        assert_eq!(king, sq("b1"));
        assert_eq!(rook, sq("h1"));
        let _ = release(&mut machine, target);
    }
}

#[test]
fn right_button_draws_circles_and_arrows() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    assert_eq!(
        right_gesture(&mut machine, "e4", "e4", Modifiers::default()),
        Some(Intent::DrawCircle {
            square: sq("e4"),
            color: ShapeColor::Green
        })
    );
    assert_eq!(
        right_gesture(&mut machine, "e2", "e4", Modifiers::default()),
        Some(Intent::DrawArrow {
            from: sq("e2"),
            to: sq("e4"),
            color: ShapeColor::Green
        })
    );
}

#[test]
fn right_button_ctrl_and_meta_choose_red() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    for modifiers in [
        Modifiers {
            ctrl: true,
            ..Default::default()
        },
        Modifiers {
            meta: true,
            ..Default::default()
        },
        Modifiers {
            alt: true,
            ctrl: true,
            ..Default::default()
        },
    ] {
        assert_eq!(
            right_gesture(&mut machine, "a1", "h8", modifiers),
            Some(Intent::DrawArrow {
                from: sq("a1"),
                to: sq("h8"),
                color: ShapeColor::Red
            })
        );
    }
}

#[test]
fn right_button_alt_and_shift_choose_blue_and_yellow() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    for (modifiers, color) in [
        (
            Modifiers {
                alt: true,
                ..Default::default()
            },
            ShapeColor::Blue,
        ),
        (
            Modifiers {
                shift: true,
                ..Default::default()
            },
            ShapeColor::Yellow,
        ),
        (
            Modifiers {
                shift: true,
                alt: true,
                ..Default::default()
            },
            ShapeColor::Blue,
        ),
    ] {
        assert_eq!(
            right_gesture(&mut machine, "a1", "h8", modifiers),
            Some(Intent::DrawArrow {
                from: sq("a1"),
                to: sq("h8"),
                color
            })
        );
    }
}

#[test]
fn right_button_outside_or_without_release_does_not_draw() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    machine.handle(MoveInput::PointerDown {
        square: None,
        button: PointerButton::Right,
        modifiers: Modifiers::default(),
    });
    assert_eq!(
        machine.handle(MoveInput::PointerUp {
            square: Some(sq("e4"))
        }),
        None
    );
    machine.handle(MoveInput::PointerDown {
        square: Some(sq("e4")),
        button: PointerButton::Right,
        modifiers: Modifiers::default(),
    });
    assert_eq!(machine.handle(MoveInput::PointerUp { square: None }), None);
}

#[test]
fn right_click_cancels_selection_drag_and_promotion() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    let _ = click(&mut machine, "e2");
    machine.handle(MoveInput::PointerDown {
        square: Some(sq("e4")),
        button: PointerButton::Right,
        modifiers: Modifiers::default(),
    });
    assert_eq!(machine.selected(), None);
    assert_eq!(
        machine.handle(MoveInput::PointerUp {
            square: Some(sq("e4"))
        }),
        None
    );

    let _ = press(&mut machine, "e2");
    machine.handle(MoveInput::PointerMove {
        square: Some(sq("e4")),
    });
    assert!(machine.is_dragging());
    machine.handle(MoveInput::PointerDown {
        square: Some(sq("e4")),
        button: PointerButton::Right,
        modifiers: Modifiers::default(),
    });
    assert!(!machine.is_dragging());
    assert_eq!(machine.selected(), None);

    let promotion_position = from_fen("k7/4P3/8/8/8/8/8/4K3 w - - 0 1");
    let mut promoting = MoveMachine::new(&promotion_position);
    let _ = click(&mut promoting, "e7");
    let _ = click(&mut promoting, "e8");
    promoting.handle(MoveInput::PointerDown {
        square: Some(sq("e8")),
        button: PointerButton::Right,
        modifiers: Modifiers::default(),
    });
    assert!(promoting.promotion().is_none());
}

#[test]
fn premoves_are_queued_as_values_only_when_enabled() {
    let position = start();
    let mut normal = MoveMachine::new(&position);
    let _ = click(&mut normal, "e7");
    assert_eq!(normal.selected(), None);
    assert!(normal.premoves().is_empty());

    let mut machine = MoveMachine::new(&position).with_premove(true);
    assert!(machine.premove_allowed());
    assert_eq!(click(&mut machine, "e7"), None);
    assert_eq!(machine.selected(), Some(sq("e7")));
    let intent = click(&mut machine, "e5");
    let premove = Premove::new(sq("e7"), sq("e5"), None);
    assert_eq!(intent, Some(Intent::QueuePremove(premove)));
    assert_eq!(machine.premoves(), &[premove]);
    assert_eq!(machine.selected(), None);
}

#[test]
fn premove_promotion_defaults_to_a_queen_value() {
    let position = from_fen("4k3/8/8/8/8/8/4p3/K7 w - - 0 1");
    let mut machine = MoveMachine::new(&position).with_premove(true);
    let _ = click(&mut machine, "e2");
    let intent = click(&mut machine, "e1");
    let premove = Premove::new(sq("e2"), sq("e1"), Some(Role::Queen));
    assert_eq!(intent, Some(Intent::QueuePremove(premove)));
    assert_eq!(machine.premoves(), &[premove]);
}

#[test]
fn premove_drag_queues_value_and_own_piece_reselects() {
    let position = start();
    let mut machine = MoveMachine::new(&position).with_premove(true);
    let _ = press(&mut machine, "e2");
    machine.handle(MoveInput::PointerMove {
        square: Some(sq("e5")),
    });
    let intent = release(&mut machine, "e5");
    assert_eq!(
        intent,
        Some(Intent::QueuePremove(Premove::new(sq("e2"), sq("e5"), None)))
    );
    assert_eq!(machine.selected(), None);
    let _ = click(&mut machine, "e2");
    let _ = click(&mut machine, "d2");
    assert_eq!(machine.selected(), Some(sq("d2")));
    assert_eq!(machine.premoves().len(), 1);
}

#[test]
fn escape_cancels_selection_promotion_shapes_and_typed_text() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    let _ = click(&mut machine, "e2");
    assert_eq!(key(&mut machine, KeyInput::Escape), None);
    assert_eq!(machine.selected(), None);

    start_cursor(&mut machine);
    type_text(&mut machine, "e2");
    assert_eq!(machine.typed(), "e2");
    assert_eq!(key(&mut machine, KeyInput::Escape), None);
    assert_eq!(machine.typed(), "");

    let promotion_position = from_fen("k7/4P3/8/8/8/8/8/4K3 w - - 0 1");
    let mut promoting = MoveMachine::new(&promotion_position);
    let _ = click(&mut promoting, "e7");
    let _ = click(&mut promoting, "e8");
    assert_eq!(key(&mut promoting, KeyInput::Escape), None);
    assert!(promoting.promotion().is_none());
}

#[test]
fn keyboard_cursor_clamps_at_white_orientation_edges() {
    let position = start();
    let mut machine = MoveMachine::new(&position).with_cursor(sq("a1"));
    start_cursor(&mut machine);
    assert_eq!(key(&mut machine, KeyInput::Left), None);
    assert_eq!(machine.cursor(), sq("a1"));
    assert_eq!(key(&mut machine, KeyInput::Down), None);
    assert_eq!(machine.cursor(), sq("a1"));
}

#[test]
fn keyboard_cursor_moves_in_white_orientation() {
    let position = start();
    let mut machine = MoveMachine::new(&position).with_cursor(sq("a1"));
    start_cursor(&mut machine);
    assert_eq!(key(&mut machine, KeyInput::Right), None);
    assert_eq!(machine.cursor(), sq("b1"));
    assert_eq!(key(&mut machine, KeyInput::Up), None);
    assert_eq!(machine.cursor(), sq("b2"));
    for _ in 0..10 {
        let _ = key(&mut machine, KeyInput::Up);
        let _ = key(&mut machine, KeyInput::Right);
    }
    assert_eq!(machine.cursor(), sq("h8"));
}

#[test]
fn keyboard_cursor_follows_black_orientation() {
    let position = start();
    let mut machine = MoveMachine::new(&position)
        .with_orientation(Orientation::BlackBottom)
        .with_cursor(sq("a1"));
    start_cursor(&mut machine);
    assert_eq!(machine.orientation(), Orientation::BlackBottom);
    let _ = key(&mut machine, KeyInput::Left);
    assert_eq!(machine.cursor(), sq("b1"));
    let _ = key(&mut machine, KeyInput::Right);
    assert_eq!(machine.cursor(), sq("a1"));
    let _ = key(&mut machine, KeyInput::Up);
    assert_eq!(machine.cursor(), sq("a1"));
    let _ = key(&mut machine, KeyInput::Down);
    assert_eq!(machine.cursor(), sq("a2"));
}

#[test]
fn keyboard_enter_selects_and_plays_a_move() {
    let position = start();
    let mut machine = MoveMachine::new(&position).with_cursor(sq("e2"));
    start_cursor(&mut machine);
    assert_eq!(key(&mut machine, KeyInput::Enter), None);
    assert_eq!(machine.selected(), Some(sq("e2")));
    assert_eq!(machine.destinations(), vec![sq("e3"), sq("e4")]);
    let _ = key(&mut machine, KeyInput::Up);
    let _ = key(&mut machine, KeyInput::Up);
    assert_eq!(machine.cursor(), sq("e4"));
    let intent = key(&mut machine, KeyInput::Enter);
    assert_eq!(intent, Some(Intent::Move(expected_uci(&position, "e2e4"))));
    assert_eq!(machine.selected(), None);
}

#[test]
fn keyboard_enter_toggles_selection_and_reselects_own_piece() {
    let position = start();
    let mut machine = MoveMachine::new(&position).with_cursor(sq("e2"));
    start_cursor(&mut machine);
    let _ = key(&mut machine, KeyInput::Enter);
    assert_eq!(key(&mut machine, KeyInput::Enter), None);
    assert_eq!(machine.selected(), None);
    let _ = key(&mut machine, KeyInput::Enter);
    let _ = key(&mut machine, KeyInput::Right);
    let _ = key(&mut machine, KeyInput::Enter);
    assert_eq!(machine.selected(), Some(sq("f2")));
}

#[test]
fn keyboard_cursor_on_empty_or_opponent_square_does_not_select() {
    let position = start();
    let mut machine = MoveMachine::new(&position).with_cursor(sq("e4"));
    start_cursor(&mut machine);
    assert_eq!(key(&mut machine, KeyInput::Enter), None);
    assert_eq!(machine.selected(), None);
    let mut black = MoveMachine::new(&position).with_cursor(sq("e7"));
    assert_eq!(key(&mut black, KeyInput::Enter), None);
    assert_eq!(black.selected(), None);
}

#[test]
fn typed_uci_and_san_validate_live_and_submit() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    start_cursor(&mut machine);
    assert_eq!(machine.entry_validation(), EntryValidation::Empty);
    type_text(&mut machine, "e");
    assert_eq!(machine.entry_validation(), EntryValidation::Incomplete);
    type_text(&mut machine, "2");
    assert_eq!(machine.entry_validation(), EntryValidation::Incomplete);
    type_text(&mut machine, "e");
    assert_eq!(machine.entry_validation(), EntryValidation::Incomplete);
    type_text(&mut machine, "4");
    let expected = expected_uci(&position, "e2e4");
    assert_eq!(machine.entry_validation(), EntryValidation::Valid(expected));
    assert_eq!(
        key(&mut machine, KeyInput::Enter),
        Some(Intent::Move(expected))
    );
    assert_eq!(machine.typed(), "");
    assert_eq!(machine.entry_validation(), EntryValidation::Empty);
}

#[test]
fn typed_invalid_entry_reports_and_backspace_recovers() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    start_cursor(&mut machine);
    type_text(&mut machine, "e2e5");
    assert_eq!(machine.entry_validation(), EntryValidation::Invalid);
    assert_eq!(key(&mut machine, KeyInput::Enter), None);
    assert_eq!(machine.typed(), "e2e5");
    assert_eq!(key(&mut machine, KeyInput::Backspace), None);
    let expected = expected_uci(&position, "e2e4");
    assert_eq!(machine.typed(), "e2e");
    assert_eq!(machine.entry_validation(), EntryValidation::Incomplete);
    type_text(&mut machine, "4");
    assert_eq!(
        (machine.entry_validation()),
        EntryValidation::Valid(expected)
    );
    let _ = key(&mut machine, KeyInput::Backspace);
    assert_eq!(machine.typed(), "e2e");
}

#[test]
fn typed_san_moves_and_castling_validate() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    start_cursor(&mut machine);
    type_text(&mut machine, "Nf");
    assert_eq!(machine.entry_validation(), EntryValidation::Incomplete);
    type_text(&mut machine, "3");
    let expected = expected_uci(&position, "g1f3");
    assert_eq!(machine.entry_validation(), EntryValidation::Valid(expected));
    assert_eq!(
        key(&mut machine, KeyInput::Enter),
        Some(Intent::Move(expected))
    );

    let castle_position = from_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1");
    for text in ["O-O", "e1g1"] {
        let mut castling = MoveMachine::new(&castle_position);
        start_cursor(&mut castling);
        type_text(&mut castling, text);
        assert_eq!(
            castling.entry_validation(),
            EntryValidation::Valid(expected_uci(&castle_position, "e1h1"))
        );
    }
    let mut invalid = MoveMachine::new(&position);
    start_cursor(&mut invalid);
    type_text(&mut invalid, "e1g2");
    assert_eq!(invalid.entry_validation(), EntryValidation::Invalid);
}

#[test]
fn typed_input_ignores_control_characters_and_long_text() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    start_cursor(&mut machine);
    type_text(&mut machine, "e\n4\t");
    assert_eq!(machine.typed(), "e4");
    type_text(&mut machine, "abcdefghijklmnop");
    assert_eq!(machine.typed().len(), 12);
    assert_eq!(machine.entry_validation(), EntryValidation::Invalid);
}

#[test]
fn premove_is_not_created_when_clicking_own_piece_or_no_piece() {
    let position = start();
    let mut machine = MoveMachine::new(&position).with_premove(true);
    let _ = click(&mut machine, "e4");
    assert_eq!(machine.selected(), None);
    let _ = click(&mut machine, "e2");
    let _ = click(&mut machine, "e2");
    assert_eq!(machine.selected(), None);
    assert!(machine.premoves().is_empty());
}

#[test]
fn set_position_clears_transient_state_and_updates_moves() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    let _ = click(&mut machine, "e2");
    type_text(&mut machine, "e");
    let next = from_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1");
    machine.set_position(&next);
    assert_eq!(machine.selected(), None);
    assert_eq!(machine.typed(), "");
    assert_eq!(machine.entry_validation(), EntryValidation::Empty);
    assert_eq!(machine.position(), &next);
    assert!(!machine.legal_moves().is_empty());
    assert!(
        machine
            .legal_moves()
            .iter()
            .all(|moves| moves.from() == Some(sq("e1")))
    );
    machine.set_allow_premove(true);
    assert!(machine.premove_allowed());
}

#[test]
fn describe_square_names_white_pieces_in_both_languages() {
    let position = start();
    let pawn_position = from_fen("4k3/8/8/8/4P3/8/8/4K3 w - - 0 1");
    assert_eq!(
        describe_square(&pawn_position, sq("e4"), Language::English),
        "e4, white pawn"
    );
    assert_eq!(
        describe_square(&pawn_position, sq("e4"), Language::German),
        "e4, weißer Bauer"
    );
    assert_eq!(
        describe_square(&position, sq("e2"), Language::English),
        "e2, white pawn"
    );
    assert_eq!(
        describe_square(&position, sq("a1"), Language::English),
        "a1, white rook"
    );
    assert_eq!(
        describe_square(&position, sq("d1"), Language::German),
        "d1, weiße Dame"
    );
}

#[test]
fn describe_square_names_black_pieces_and_empty_squares() {
    let position = start();
    assert_eq!(
        describe_square(&position, sq("e7"), Language::English),
        "e7, black pawn"
    );
    assert_eq!(
        describe_square(&position, sq("e7"), Language::German),
        "e7, schwarzer Bauer"
    );
    assert_eq!(
        describe_square(&position, sq("g8"), Language::English),
        "g8, black knight"
    );
    let empty = from_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1");
    assert_eq!(
        describe_square(&empty, sq("e5"), Language::English),
        "e5, empty square"
    );
    assert_eq!(
        describe_square(&empty, sq("e5"), Language::German),
        "e5, leeres Feld"
    );
}

#[test]
fn describe_square_announces_check_in_both_languages() {
    let check = from_fen("4k3/8/8/8/8/8/4R3/4K3 b - - 0 1");
    assert_eq!(
        describe_square(&check, sq("e8"), Language::English),
        "e8, black king, check"
    );
    assert_eq!(
        describe_square(&check, sq("e8"), Language::German),
        "e8, schwarzer König, Schach"
    );
}

#[test]
fn all_piece_announcements_are_translated() {
    let position = start();
    for square in ["a1", "b1", "c1", "d1", "e1", "a2"] {
        let english = describe_square(&position, sq(square), Language::English);
        let german = describe_square(&position, sq(square), Language::German);
        assert!(!english.contains("board."), "{english}");
        assert!(!german.contains("board."), "{german}");
        assert_ne!(english, german);
    }
    for square in ["a8", "b8", "c8", "d8", "e8", "a7"] {
        let english = describe_square(&position, sq(square), Language::English);
        let german = describe_square(&position, sq(square), Language::German);
        assert!(!english.contains("board."), "{english}");
        assert!(!german.contains("board."), "{german}");
        assert_ne!(english, german);
    }
}

#[test]
fn cursor_announcement_follows_cursor_and_square_names() {
    let position = from_fen("4k3/8/8/8/4P3/8/8/4K3 w - - 0 1");
    let mut machine = MoveMachine::new(&position).with_cursor(sq("e4"));
    start_cursor(&mut machine);
    assert_eq!(square_name(sq("e4")), "e4");
    assert_eq!(
        machine.cursor_announcement(Language::English),
        "e4, white pawn"
    );
    let _ = key(&mut machine, KeyInput::Down);
    assert_eq!(
        machine.cursor_announcement(Language::English),
        "e3, empty square"
    );
    let _ = key(&mut machine, KeyInput::Up);
    assert_eq!(
        machine.cursor_announcement(Language::English),
        "e4, white pawn"
    );
}

struct ViewFixture {
    view: gpui::Entity<EnterMoveView>,
    intents: Rc<RefCell<Vec<Intent>>>,
    visual: gpui::VisualTestContext,
}

fn view_fixture(cx: &mut TestAppContext, position: Chess) -> ViewFixture {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let intents = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&intents);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        EnterMoveView::new(cx, &position)
            .side(400.0)
            .on_intent(move |intent, _, _| log.borrow_mut().push(*intent))
    });
    ViewFixture {
        view,
        intents,
        visual: visual.clone(),
    }
}

fn center_of(fixture: &mut ViewFixture, square: &str) -> gpui::Point<gpui::Pixels> {
    let hit = fixture
        .visual
        .debug_bounds("enter-move-hit")
        .expect("board hit bounds");
    let geometry = BoardGeometry::for_board(400.0, Orientation::WhiteBottom, Coordinates::Inside);
    let rect = geometry.square_rect(sq(square)).expect("square rect");
    gpui::point(
        hit.origin.x + gpui::px(rect.x + rect.width / 2.0),
        hit.origin.y + gpui::px(rect.y + rect.height / 2.0),
    )
}

fn click_gpui(fixture: &mut ViewFixture, square: &str) {
    let point = center_of(fixture, square);
    fixture
        .visual
        .simulate_click(point, GpuiModifiers::default());
}

#[gpui::test]
async fn gpui_board_forwards_click_click_move(cx: &mut TestAppContext) {
    let fixture = view_fixture(cx, start());
    let mut fixture = fixture;
    click_gpui(&mut fixture, "e2");
    assert_eq!(
        fixture
            .visual
            .read(|cx| fixture.view.read(cx).machine().selected()),
        Some(sq("e2"))
    );
    click_gpui(&mut fixture, "e4");
    assert_eq!(
        *fixture.intents.borrow(),
        vec![Intent::Move(expected_uci(&start(), "e2e4"))]
    );
}

#[gpui::test]
async fn gpui_board_forwards_drag_and_right_click_cancel(cx: &mut TestAppContext) {
    let mut fixture = view_fixture(cx, start());
    let from = center_of(&mut fixture, "e2");
    let to = center_of(&mut fixture, "e4");
    fixture
        .visual
        .simulate_mouse_down(from, MouseButton::Left, GpuiModifiers::default());
    fixture
        .visual
        .simulate_mouse_move(to, Some(MouseButton::Left), GpuiModifiers::default());
    fixture
        .visual
        .simulate_mouse_up(to, MouseButton::Left, GpuiModifiers::default());
    assert_eq!(
        *fixture.intents.borrow(),
        vec![Intent::Move(expected_uci(&start(), "e2e4"))]
    );
    fixture.intents.borrow_mut().clear();
    click_gpui(&mut fixture, "e2");
    let cancel_at = center_of(&mut fixture, "e4");
    fixture
        .visual
        .simulate_mouse_down(cancel_at, MouseButton::Right, GpuiModifiers::default());
    fixture
        .visual
        .simulate_mouse_up(cancel_at, MouseButton::Right, GpuiModifiers::default());
    assert!(fixture.intents.borrow().is_empty());
    assert_eq!(
        fixture
            .visual
            .read(|cx| fixture.view.read(cx).machine().selected()),
        None
    );
}

#[gpui::test]
async fn gpui_board_forwards_right_drag_arrow_and_modifier_circle(cx: &mut TestAppContext) {
    let mut fixture = view_fixture(cx, start());
    let from = center_of(&mut fixture, "e2");
    let to = center_of(&mut fixture, "e4");
    fixture
        .visual
        .simulate_mouse_down(from, MouseButton::Right, GpuiModifiers::default());
    fixture
        .visual
        .simulate_mouse_move(to, Some(MouseButton::Right), GpuiModifiers::default());
    fixture
        .visual
        .simulate_mouse_up(to, MouseButton::Right, GpuiModifiers::default());
    let ctrl = GpuiModifiers {
        control: true,
        ..Default::default()
    };
    fixture
        .visual
        .simulate_mouse_down(to, MouseButton::Right, ctrl);
    fixture
        .visual
        .simulate_mouse_up(to, MouseButton::Right, ctrl);
    assert_eq!(
        *fixture.intents.borrow(),
        vec![
            Intent::DrawArrow {
                from: sq("e2"),
                to: sq("e4"),
                color: ShapeColor::Green
            },
            Intent::DrawCircle {
                square: sq("e4"),
                color: ShapeColor::Red
            }
        ]
    );
}

#[gpui::test]
async fn gpui_board_keyboard_announces_square_and_plays_move(cx: &mut TestAppContext) {
    let mut fixture = view_fixture(cx, start());
    fixture.visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| view.focus(window, cx));
    });
    fixture
        .visual
        .simulate_keystrokes("enter right right right right up");
    assert_eq!(
        fixture
            .visual
            .read(|cx| fixture.view.read(cx).machine().cursor()),
        sq("e2")
    );
    fixture.visual.simulate_accessibility_activation();
    fixture.visual.update(|window, _| window.refresh());
    let tree = fixture
        .visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    assert!(tree.contains("e2, white pawn"), "{tree}");
    fixture.visual.simulate_keystrokes("enter up up enter");
    assert_eq!(
        *fixture.intents.borrow(),
        vec![Intent::Move(expected_uci(&start(), "e2e4"))]
    );
}

#[gpui::test]
async fn gpui_board_typed_move_validates_live_and_submits(cx: &mut TestAppContext) {
    let mut fixture = view_fixture(cx, start());
    fixture.visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| view.focus(window, cx));
    });
    fixture.visual.simulate_keystrokes("enter");
    fixture.visual.simulate_input("e2e4");
    assert_eq!(
        fixture
            .visual
            .read(|cx| fixture.view.read(cx).machine().typed().to_owned()),
        "e2e4"
    );
    fixture.visual.simulate_keystrokes("enter");
    assert_eq!(
        *fixture.intents.borrow(),
        vec![Intent::Move(expected_uci(&start(), "e2e4"))]
    );
    fixture.intents.borrow_mut().clear();
    fixture.visual.simulate_input("e5");
    fixture.visual.simulate_accessibility_activation();
    fixture.visual.update(|window, _| window.refresh());
    let tree = fixture
        .visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    assert!(tree.contains("Not a legal move"), "{tree}");
    fixture.visual.simulate_keystrokes("enter");
    assert!(fixture.intents.borrow().is_empty());
}

#[gpui::test]
async fn gpui_board_promotion_panel_chooses_by_keyboard_and_click(cx: &mut TestAppContext) {
    let position = from_fen("k7/4P3/8/8/8/8/8/4K3 w - - 0 1");
    let mut fixture = view_fixture(cx, position.clone());
    click_gpui(&mut fixture, "e7");
    click_gpui(&mut fixture, "e8");
    assert!(fixture.intents.borrow().is_empty());
    fixture.visual.simulate_accessibility_activation();
    fixture.visual.update(|window, _| window.refresh());
    let tree = fixture
        .visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    assert!(tree.contains("Choose promotion"), "{tree}");
    assert!(tree.contains("Knight"), "{tree}");
    fixture.visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| view.focus(window, cx));
    });
    fixture.visual.simulate_keystrokes("n");
    assert_eq!(
        *fixture.intents.borrow(),
        vec![Intent::Move(expected_uci(&position, "e7e8n"))]
    );
    fixture.intents.borrow_mut().clear();
    fixture.visual.update(|_, cx| {
        fixture
            .view
            .update(cx, |view, cx| view.set_position(&position, cx));
    });
    click_gpui(&mut fixture, "e7");
    click_gpui(&mut fixture, "e8");
    let rook = fixture
        .visual
        .debug_bounds("promotion-rook")
        .expect("rook button");
    fixture
        .visual
        .simulate_click(rook.center(), GpuiModifiers::default());
    assert_eq!(
        *fixture.intents.borrow(),
        vec![Intent::Move(expected_uci(&position, "e7e8r"))]
    );
}

#[test]
fn keyboard_enter_on_promotion_pawn_opens_and_confirms_promotion() {
    let position = from_fen("k7/4P3/8/8/8/8/8/4K3 w - - 0 1");
    let mut machine = MoveMachine::new(&position).with_cursor(sq("e7"));
    start_cursor(&mut machine);
    assert_eq!(key(&mut machine, KeyInput::Enter), None);
    assert_eq!(key(&mut machine, KeyInput::Up), None);
    assert_eq!(key(&mut machine, KeyInput::Enter), None);
    assert_eq!(
        machine.promotion().expect("promotion").selected,
        Role::Queen
    );
    assert_eq!(
        key(&mut machine, KeyInput::Enter),
        Some(Intent::Move(expected_uci(&position, "e7e8q")))
    );
}

#[test]
fn keyboard_premove_queues_when_enabled() {
    let position = start();
    let mut machine = MoveMachine::new(&position)
        .with_premove(true)
        .with_cursor(sq("e2"));
    start_cursor(&mut machine);
    assert_eq!(key(&mut machine, KeyInput::Enter), None);
    assert_eq!(key(&mut machine, KeyInput::Up), None);
    assert_eq!(key(&mut machine, KeyInput::Up), None);
    assert_eq!(key(&mut machine, KeyInput::Up), None);
    assert_eq!(
        key(&mut machine, KeyInput::Enter),
        Some(Intent::QueuePremove(Premove::new(sq("e2"), sq("e5"), None)))
    );
}

#[test]
fn drag_release_promotion_opens_the_choice_and_ignores_clicks_while_pending() {
    let position = from_fen("k7/4P3/8/8/8/8/8/4K3 w - - 0 1");
    let mut machine = MoveMachine::new(&position);
    assert_eq!(press(&mut machine, "e7"), None);
    machine.handle(MoveInput::PointerMove {
        square: Some(sq("e8")),
    });
    assert_eq!(release(&mut machine, "e8"), None);
    assert!(machine.promotion().is_some());
    assert_eq!(click(&mut machine, "e8"), None);
    assert!(machine.promotion().is_some());
}

#[test]
fn premove_from_a_non_pawn_has_no_promotion_and_set_orientation_works() {
    let position = start();
    let mut machine = MoveMachine::new(&position).with_premove(true);
    let _ = click(&mut machine, "b1");
    let intent = click(&mut machine, "b3");
    assert_eq!(
        intent,
        Some(Intent::QueuePremove(Premove::new(sq("b1"), sq("b3"), None)))
    );
    machine.set_orientation(Orientation::BlackBottom);
    assert_eq!(machine.orientation(), Orientation::BlackBottom);
}

fn center_for(
    fixture: &mut ViewFixture,
    square: &str,
    geometry: BoardGeometry,
) -> gpui::Point<gpui::Pixels> {
    let hit = fixture
        .visual
        .debug_bounds("enter-move-hit")
        .expect("board hit bounds");
    let rect = geometry.square_rect(sq(square)).expect("square rect");
    gpui::point(
        hit.origin.x + gpui::px(rect.x + rect.width / 2.0),
        hit.origin.y + gpui::px(rect.y + rect.height / 2.0),
    )
}

#[gpui::test]
async fn gpui_board_builder_options_queue_premove_and_show_status(cx: &mut TestAppContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let position = start();
    let intents = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&intents);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        EnterMoveView::new(cx, &position)
            .side(320.0)
            .orientation(Orientation::BlackBottom)
            .allow_premove(true)
            .last_move(Some((sq("e2"), sq("e4"))))
            .on_intent(move |intent, _, _| log.borrow_mut().push(*intent))
    });
    let mut fixture = ViewFixture {
        view,
        intents,
        visual: visual.clone(),
    };
    let geometry = BoardGeometry::for_board(320.0, Orientation::BlackBottom, Coordinates::Inside);
    let e2 = center_for(&mut fixture, "e2", geometry);
    let e5 = center_for(&mut fixture, "e5", geometry);
    fixture.visual.simulate_click(e2, GpuiModifiers::default());
    fixture.visual.simulate_click(e5, GpuiModifiers::default());
    assert_eq!(
        *fixture.intents.borrow(),
        vec![Intent::QueuePremove(Premove::new(sq("e2"), sq("e5"), None))]
    );
    fixture.visual.simulate_accessibility_activation();
    fixture.visual.update(|window, _| window.refresh());
    let tree = fixture
        .visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    assert!(tree.contains("Premove queued"), "{tree}");
}

#[gpui::test]
async fn gpui_board_ignores_other_buttons_and_forwards_navigation_keys(cx: &mut TestAppContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let position = start();
    let intents = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&intents);
    let (view, visual) = cx.add_window_view(move |_, cx| {
        EnterMoveView::new(cx, &position)
            .on_intent(move |intent, _, _| log.borrow_mut().push(*intent))
    });
    let mut fixture = ViewFixture {
        view,
        intents,
        visual: visual.clone(),
    };
    let e2 = center_of(&mut fixture, "e2");
    fixture
        .visual
        .simulate_mouse_down(e2, MouseButton::Middle, GpuiModifiers::default());
    fixture.visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| view.focus(window, cx));
    });
    fixture
        .visual
        .simulate_keystrokes("left down escape backspace");
    let handle = fixture
        .visual
        .read(|cx| fixture.view.read(cx).focus_handle(cx));
    assert!(
        fixture
            .visual
            .update(|window, _| handle.is_rendered(window))
    );
}

#[test]
fn keyboard_confirm_on_illegal_target_clears_selection() {
    let position = start();
    let mut machine = MoveMachine::new(&position).with_cursor(sq("e2"));
    start_cursor(&mut machine);
    assert_eq!(key(&mut machine, KeyInput::Enter), None);
    assert_eq!(key(&mut machine, KeyInput::Up), None);
    assert_eq!(key(&mut machine, KeyInput::Up), None);
    assert_eq!(key(&mut machine, KeyInput::Up), None);
    assert_eq!(key(&mut machine, KeyInput::Enter), None);
    assert_eq!(machine.selected(), None);
    assert!(machine.premoves().is_empty());
}

#[test]
fn keyboard_select_then_press_another_piece_reselects() {
    let position = start();
    let mut machine = MoveMachine::new(&position).with_cursor(sq("e2"));
    start_cursor(&mut machine);
    let _ = key(&mut machine, KeyInput::Enter);
    let _ = key(&mut machine, KeyInput::Right);
    let _ = key(&mut machine, KeyInput::Enter);
    assert_eq!(machine.selected(), Some(sq("f2")));
}

#[test]
fn arrow_home_and_end_propagate_outside_cursor_mode() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    for key in [
        KeyInput::Left,
        KeyInput::Right,
        KeyInput::Up,
        KeyInput::Down,
        KeyInput::Home,
        KeyInput::End,
    ] {
        assert_eq!(machine.press_key(key), KeyResult::Propagated);
    }
    assert_eq!(machine.cursor(), sq("a1"));
}

#[test]
fn enter_starts_cursor_mode_and_escape_leaves_it() {
    let position = start();
    let mut machine = MoveMachine::new(&position).with_cursor(sq("e4"));
    assert_eq!(
        machine.press_key(KeyInput::Enter),
        KeyResult::Consumed(None)
    );
    assert!(machine.cursor_mode());
    assert_eq!(machine.press_key(KeyInput::Up), KeyResult::Consumed(None));
    assert_eq!(machine.cursor(), sq("e5"));
    assert_eq!(
        machine.press_key(KeyInput::Escape),
        KeyResult::Consumed(None)
    );
    assert!(!machine.cursor_mode());
    assert_eq!(machine.press_key(KeyInput::Up), KeyResult::Propagated);
}

#[test]
fn space_starts_cursor_mode_and_selects_inside_it() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    assert_eq!(
        machine.press_key(KeyInput::Space),
        KeyResult::Consumed(None)
    );
    assert!(machine.cursor_mode());
    assert_eq!(
        machine.press_key(KeyInput::Space),
        KeyResult::Consumed(None)
    );
    assert_eq!(machine.selected(), Some(sq("a1")));
    assert_eq!(
        machine.press_key(KeyInput::Enter),
        KeyResult::Consumed(None)
    );
    assert_eq!(machine.selected(), None);
}

#[test]
fn read_only_board_rejects_pointer_shape_and_typed_input() {
    let position = start();
    let mut machine = MoveMachine::new(&position).with_read_only(true);
    assert!(machine.read_only());
    let _ = click(&mut machine, "e2");
    assert_eq!(machine.selected(), None);
    assert_eq!(
        right_gesture(&mut machine, "e2", "e4", Modifiers::default()),
        None
    );
    assert!(machine.shape_preview().is_none());
    type_text(&mut machine, "e4");
    assert_eq!(machine.typed(), "");
}

#[test]
fn read_only_board_allows_cursor_mode_navigation() {
    let position = start();
    let mut machine = MoveMachine::new(&position).with_read_only(true);
    assert_eq!(
        machine.press_key(KeyInput::Enter),
        KeyResult::Consumed(None)
    );
    assert!(machine.cursor_mode());
    assert_eq!(
        machine.press_key(KeyInput::Right),
        KeyResult::Consumed(None)
    );
    assert_eq!(machine.cursor(), sq("b1"));
    assert_eq!(
        machine.press_key(KeyInput::Escape),
        KeyResult::Consumed(None)
    );
    assert!(!machine.cursor_mode());
    assert_eq!(machine.press_key(KeyInput::Left), KeyResult::Propagated);
}

#[test]
fn read_only_cursor_mode_ignores_home_text_and_other_keys() {
    let position = start();
    let mut machine = MoveMachine::new(&position).with_read_only(true);
    assert_eq!(
        machine.press_key(KeyInput::Space),
        KeyResult::Consumed(None)
    );
    assert_eq!(machine.press_key(KeyInput::Home), KeyResult::Consumed(None));
    assert_eq!(
        machine.press_key(KeyInput::Character('x')),
        KeyResult::Propagated
    );
}

#[test]
fn space_after_typed_text_keeps_editing_mode() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    start_cursor(&mut machine);
    type_text(&mut machine, "e");
    assert_eq!(
        machine.press_key(KeyInput::Space),
        KeyResult::Consumed(None)
    );
    assert!(machine.cursor_mode());
    assert_eq!(machine.typed(), "e");
}

#[test]
fn home_and_end_are_consumed_inside_cursor_mode() {
    let position = start();
    let mut machine = MoveMachine::new(&position).with_cursor(sq("e4"));
    start_cursor(&mut machine);
    assert_eq!(machine.press_key(KeyInput::Home), KeyResult::Consumed(None));
    assert_eq!(machine.press_key(KeyInput::End), KeyResult::Consumed(None));
    assert_eq!(machine.cursor(), sq("e4"));
}

#[test]
fn right_button_preview_tracks_the_drawn_shape() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    let _ = machine.handle(MoveInput::PointerDown {
        square: Some(sq("e2")),
        button: PointerButton::Right,
        modifiers: Modifiers::default(),
    });
    assert_eq!(
        machine.shape_preview(),
        Some(ShapePreview::Circle {
            square: sq("e2"),
            color: ShapeColor::Green
        })
    );
    machine.handle(MoveInput::PointerMove {
        square: Some(sq("e4")),
    });
    assert_eq!(
        machine.shape_preview(),
        Some(ShapePreview::Arrow {
            from: sq("e2"),
            to: sq("e4"),
            color: ShapeColor::Green
        })
    );
    machine.handle(MoveInput::PointerMove { square: None });
    assert_eq!(machine.shape_preview(), None);
    machine.handle(MoveInput::PointerMove {
        square: Some(sq("e4")),
    });
    assert_eq!(
        machine.handle(MoveInput::PointerUp {
            square: Some(sq("e4"))
        }),
        Some(Intent::DrawArrow {
            from: sq("e2"),
            to: sq("e4"),
            color: ShapeColor::Green
        })
    );
    assert_eq!(machine.shape_preview(), None);
}

#[test]
fn drag_tracks_the_hovered_target_inside_and_outside_the_board() {
    let position = start();
    let mut machine = MoveMachine::new(&position);
    let _ = press(&mut machine, "e2");
    machine.handle(MoveInput::PointerMove {
        square: Some(sq("e4")),
    });
    assert!(machine.is_dragging());
    assert_eq!(machine.drag_target(), Some(sq("e4")));
    machine.handle(MoveInput::PointerMove { square: None });
    assert_eq!(machine.drag_target(), None);
    assert!(machine.is_dragging());
    assert_eq!(machine.handle(MoveInput::PointerUp { square: None }), None);
    assert!(!machine.is_dragging());
    assert_eq!(machine.selected(), None);
}

fn draw(visual: &mut gpui::VisualTestContext) {
    visual.update(|window, cx| {
        window.draw(cx).clear(cx);
    });
}

fn rich_state(position: &Chess) -> BoardState {
    let mut state = BoardState::new(position);
    state.last_move = Some((sq("e1"), sq("g1")));
    state.orientation = Orientation::BlackBottom;
    state.side = 320.0;
    state.premove_allowed = true;
    state.circles = vec![Circle::new(sq("e5"), ShapeColor::Yellow)];
    state.arrows = vec![
        Arrow::new(sq("g1"), sq("f3"), ShapeColor::Green)
            .opacity(0.5)
            .width(0.2),
        Arrow::new(sq("h4"), sq("e1"), ShapeColor::Engine)
            .opacity(0.3)
            .width(0.12),
    ];
    state
}

#[gpui::test]
async fn gpui_board_state_sets_everything_in_one_call(cx: &mut TestAppContext) {
    let position = from_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1");
    let mut fixture = view_fixture(cx, position.clone());
    let state = rich_state(&position);
    fixture.visual.update(|_, cx| {
        fixture
            .view
            .update(cx, |view, cx| view.set_state(state.clone(), cx));
    });
    assert_eq!(
        fixture.visual.read(|cx| fixture.view.read(cx).state()),
        state
    );
    draw(&mut fixture.visual);
    let hit = fixture.visual.debug_bounds("enter-move-hit").expect("hit");
    let geometry = BoardGeometry::for_board(320.0, Orientation::BlackBottom, Coordinates::Inside);
    assert!((f32::from(hit.size.width) - geometry.outer_side()).abs() < 0.5);
}

#[gpui::test]
async fn gpui_board_read_only_blocks_input(cx: &mut TestAppContext) {
    let position = from_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1");
    let mut fixture = view_fixture(cx, position.clone());
    let mut state = rich_state(&position);
    state.read_only = true;
    fixture.visual.update(|_, cx| {
        fixture
            .view
            .update(cx, |view, cx| view.set_state(state, cx));
    });
    draw(&mut fixture.visual);
    let geometry = BoardGeometry::for_board(320.0, Orientation::BlackBottom, Coordinates::Inside);
    let e2 = center_for(&mut fixture, "e2", geometry);
    fixture.visual.simulate_click(e2, GpuiModifiers::default());
    assert_eq!(
        fixture
            .visual
            .read(|cx| fixture.view.read(cx).machine().selected()),
        None
    );
    fixture.visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| view.focus(window, cx));
    });
    fixture.visual.simulate_input("e4");
    assert_eq!(
        fixture
            .visual
            .read(|cx| fixture.view.read(cx).machine().typed().to_owned()),
        ""
    );
}

struct ParentKeyView {
    board: gpui::Entity<EnterMoveView>,
    log: Rc<RefCell<Vec<String>>>,
}

impl gpui::Render for ParentKeyView {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let log = Rc::clone(&self.log);
        gpui::div()
            .id("parent-key-root")
            .size_full()
            .on_key_down(cx.listener(move |_, event: &gpui::KeyDownEvent, _, _| {
                log.borrow_mut().push(event.keystroke.key.clone());
            }))
            .child(self.board.clone())
    }
}

#[gpui::test]
async fn gpui_board_propagates_navigation_keys_outside_cursor_mode(cx: &mut TestAppContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let position = start();
    let log = Rc::new(RefCell::new(Vec::new()));
    let (view, visual) = cx.add_window_view({
        let log = Rc::clone(&log);
        move |_, cx| ParentKeyView {
            board: cx.new(|cx| EnterMoveView::new(cx, &position).side(400.0)),
            log: Rc::clone(&log),
        }
    });
    visual.update(|window, cx| {
        view.update(cx, |view, cx| {
            view.board.update(cx, |board, cx| board.focus(window, cx));
        });
    });
    visual.simulate_keystrokes("left home end");
    assert_eq!(*log.borrow(), vec!["left", "home", "end"]);
    log.borrow_mut().clear();
    visual.simulate_keystrokes("enter left");
    assert!(log.borrow().is_empty());
    assert!(visual.read(|cx| view.read(cx).board.read(cx).machine().cursor_mode()));
    visual.simulate_keystrokes("escape right");
    assert_eq!(*log.borrow(), vec!["right"]);
    assert!(!visual.read(|cx| view.read(cx).board.read(cx).machine().cursor_mode()));
}

#[gpui::test]
async fn gpui_board_drag_ghost_follows_pointer_and_release_outside_ends_drag(
    cx: &mut TestAppContext,
) {
    let mut fixture = view_fixture(cx, start());
    let e2 = center_of(&mut fixture, "e2");
    let hit = fixture.visual.debug_bounds("enter-move-hit").expect("hit");
    fixture
        .visual
        .simulate_mouse_down(e2, MouseButton::Left, GpuiModifiers::default());
    draw(&mut fixture.visual);
    let outside = gpui::point(
        hit.origin.x + gpui::px(450.0),
        hit.origin.y + gpui::px(100.0),
    );
    fixture
        .visual
        .simulate_mouse_move(outside, Some(MouseButton::Left), GpuiModifiers::default());
    draw(&mut fixture.visual);
    assert!(
        fixture
            .visual
            .read(|cx| fixture.view.read(cx).machine().is_dragging())
    );
    assert_eq!(
        fixture
            .visual
            .read(|cx| fixture.view.read(cx).machine().drag_target()),
        None
    );
    let marker = fixture
        .visual
        .debug_bounds("enter-move-ghost-center")
        .expect("ghost marker");
    assert!((marker.origin.x - outside.x).abs() < gpui::px(1.0));
    assert!((marker.origin.y - outside.y).abs() < gpui::px(1.0));
    fixture
        .visual
        .simulate_mouse_up(outside, MouseButton::Left, GpuiModifiers::default());
    draw(&mut fixture.visual);
    assert!(
        !fixture
            .visual
            .read(|cx| fixture.view.read(cx).machine().is_dragging())
    );
    assert_eq!(
        fixture
            .visual
            .read(|cx| fixture.view.read(cx).machine().selected()),
        None
    );
    assert!(fixture.intents.borrow().is_empty());
}

#[gpui::test]
async fn gpui_board_space_starts_cursor_mode_and_idle_mouse_move_is_ignored(
    cx: &mut TestAppContext,
) {
    let mut fixture = view_fixture(cx, start());
    let e2 = center_of(&mut fixture, "e2");
    fixture
        .visual
        .simulate_mouse_move(e2, None, GpuiModifiers::default());
    assert_eq!(
        fixture
            .visual
            .read(|cx| fixture.view.read(cx).machine().selected()),
        None
    );
    fixture.visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| view.focus(window, cx));
    });
    fixture.visual.simulate_keystrokes("space");
    assert!(
        fixture
            .visual
            .read(|cx| fixture.view.read(cx).machine().cursor_mode())
    );
}

#[gpui::test]
async fn gpui_board_without_intent_handler_consumes_moves(cx: &mut TestAppContext) {
    cx.update(|cx| {
        apply_theme(cx, ThemeSettings::default(), false);
        Language::English.apply(cx);
    });
    let position = start();
    let (view, visual) =
        cx.add_window_view(move |_, cx| EnterMoveView::new(cx, &position).side(400.0));
    visual.update(|window, cx| {
        view.update(cx, |view, cx| view.focus(window, cx));
    });
    visual.simulate_keystrokes("enter right enter");
    assert!(visual.read(|cx| view.read(cx).machine().cursor_mode()));
}

#[gpui::test]
async fn gpui_board_status_is_a_zero_size_live_region(cx: &mut TestAppContext) {
    let mut fixture = view_fixture(cx, start());
    let board_before = fixture
        .visual
        .debug_bounds("enter-move-hit")
        .expect("hit")
        .size;
    click_gpui(&mut fixture, "e2");
    let board_after = fixture
        .visual
        .debug_bounds("enter-move-hit")
        .expect("hit")
        .size;
    assert_eq!(board_before, board_after);
    let status = fixture
        .visual
        .debug_bounds("enter-move-status")
        .expect("status");
    assert_eq!(f32::from(status.size.height), 0.0);
    fixture.visual.simulate_accessibility_activation();
    fixture.visual.update(|window, _| window.refresh());
    let tree = fixture
        .visual
        .update(|window, _| window.debug_a11y_tree_json())
        .expect("tree");
    assert!(tree.contains("2 legal destinations"), "{tree}");
}

#[gpui::test]
async fn gpui_board_entry_overlay_appears_only_when_shown_without_moving_board(
    cx: &mut TestAppContext,
) {
    let mut fixture = view_fixture(cx, start());
    let board_before = fixture
        .visual
        .debug_bounds("enter-move-hit")
        .expect("hit")
        .size;
    assert!(
        fixture
            .visual
            .debug_bounds("enter-move-field-space")
            .is_none()
    );
    assert!(fixture.visual.debug_bounds("enter-move-entry").is_none());
    fixture.visual.update(|window, cx| {
        fixture.view.update(cx, |view, cx| view.focus(window, cx));
    });
    fixture.visual.simulate_keystrokes("enter");
    fixture.visual.simulate_input("e");
    assert!(
        fixture
            .visual
            .debug_bounds("enter-move-field-space")
            .is_some()
    );
    assert!(fixture.visual.debug_bounds("enter-move-entry").is_some());
    assert_eq!(
        board_before,
        fixture
            .visual
            .debug_bounds("enter-move-hit")
            .expect("hit")
            .size
    );
    fixture.visual.simulate_keystrokes("escape");
    assert!(fixture.visual.debug_bounds("enter-move-entry").is_none());
    fixture.visual.simulate_keystrokes("enter");
    assert!(fixture.visual.debug_bounds("enter-move-entry").is_some());
    assert_eq!(
        board_before,
        fixture
            .visual
            .debug_bounds("enter-move-hit")
            .expect("hit")
            .size
    );
}

#[gpui::test]
async fn entering_state_covers_cursor_and_promotion_modes(cx: &mut TestAppContext) {
    let mut plain = view_fixture(cx, start());
    assert!(!plain.visual.read(|cx| plain.view.read(cx).is_entering()));
    plain.visual.update(|window, cx| {
        plain.view.update(cx, |view, cx| view.focus(window, cx));
    });
    plain.visual.simulate_keystrokes("enter");
    assert!(plain.visual.read(|cx| plain.view.read(cx).is_entering()));

    let promotion_position = from_fen("k7/4P3/8/8/8/8/8/4K3 w - - 0 1");
    let mut promoting = view_fixture(cx, promotion_position);
    click_gpui(&mut promoting, "e7");
    click_gpui(&mut promoting, "e8");
    assert!(
        promoting
            .visual
            .read(|cx| promoting.view.read(cx).machine().promotion().is_some())
    );
    assert!(
        promoting
            .visual
            .read(|cx| promoting.view.read(cx).is_entering())
    );
}

#[gpui::test]
async fn an_update_without_a_new_position_keeps_a_half_entered_move(cx: &mut TestAppContext) {
    let mut fixture = view_fixture(cx, start());
    let update = |fixture: &mut ViewFixture, change: &dyn Fn(&mut BoardState)| {
        fixture.view.update(&mut fixture.visual, |view, cx| {
            let mut state = view.state();
            state.circles = vec![Circle::new(sq("a1"), ShapeColor::Green)];
            change(&mut state);
            view.set_state(state, cx);
        });
    };
    let e4 = Intent::Move(expected_uci(&start(), "e2e4"));
    click_gpui(&mut fixture, "e2");
    update(&mut fixture, &|_| {});
    click_gpui(&mut fixture, "e4");
    assert_eq!(fixture.intents.take(), std::slice::from_ref(&e4), "clicked");

    let from = center_of(&mut fixture, "e2");
    let to = center_of(&mut fixture, "e4");
    let (left, none) = (MouseButton::Left, GpuiModifiers::default());
    fixture.visual.simulate_mouse_down(from, left, none);
    fixture.visual.simulate_mouse_move(to, Some(left), none);
    update(&mut fixture, &|_| {});
    fixture.visual.simulate_mouse_up(to, left, none);
    assert_eq!(fixture.intents.take(), [e4], "dragged");

    let changes: [&dyn Fn(&mut BoardState); 2] = [&|state| state.position = after_e4(), &|state| {
        state.read_only = true
    }];
    for change in changes {
        fixture.view.update(&mut fixture.visual, |view, cx| {
            let mut state = view.state();
            state.position = start();
            state.read_only = false;
            view.set_state(state, cx);
        });
        click_gpui(&mut fixture, "e2");
        let view = fixture.view.clone();
        let selected = fixture.visual.read(|cx| view.read(cx).machine().selected());
        assert_eq!(selected, Some(sq("e2")));
        update(&mut fixture, change);
        let selected = fixture.visual.read(|cx| view.read(cx).machine().selected());
        assert_eq!(selected, None, "the move cannot be finished any more");
    }
}

fn after_e4() -> Chess {
    let e4 = expected_uci(&start(), "e2e4");
    shakmaty::Position::play(start(), e4).expect("legal")
}
