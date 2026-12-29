//! Keyboard cursor, typed move entry and cancellation for [`MoveMachine`].

use shakmaty::{Role, Square};

use super::read_entry::validate;
use super::resolve_intent::{EntryValidation, Intent, KeyInput, MoveMachine};
use super::resolve_pointer::PlayOutcome;
use crate::draw_board::Orientation;

impl MoveMachine {
    pub(super) fn handle_key(&mut self, key: KeyInput) -> Option<Intent> {
        match key {
            KeyInput::Character(character) => self.handle_character(character),
            KeyInput::Enter => self.handle_enter(),
            KeyInput::Escape => {
                self.cancel();
                None
            }
            KeyInput::Backspace => {
                self.typed.pop();
                None
            }
            KeyInput::Left => {
                self.handle_direction(Direction::Left);
                None
            }
            KeyInput::Right => {
                self.handle_direction(Direction::Right);
                None
            }
            KeyInput::Up => {
                self.handle_direction(Direction::Up);
                None
            }
            KeyInput::Down => {
                self.handle_direction(Direction::Down);
                None
            }
        }
    }

    fn handle_character(&mut self, character: char) -> Option<Intent> {
        if self.promotion.is_some() {
            if let Some(role) = promotion_role(character) {
                return self.pick_promotion(role);
            }
            return None;
        }
        if character.is_ascii_graphic() && self.typed.len() < 12 {
            self.typed.push(character);
        }
        None
    }

    fn handle_enter(&mut self) -> Option<Intent> {
        if self.promotion.is_some() {
            let role = self.promotion.as_ref().map(|choice| choice.selected)?;
            return self.pick_promotion(role);
        }
        if !self.typed.is_empty() {
            return self.submit_typed();
        }
        self.keyboard_confirm()
    }

    fn submit_typed(&mut self) -> Option<Intent> {
        match validate(&self.position, &self.legal_moves, &self.typed) {
            EntryValidation::Valid(chosen) => {
                self.typed.clear();
                self.clear_selection();
                Some(Intent::Move(chosen))
            }
            _ => None,
        }
    }

    fn keyboard_confirm(&mut self) -> Option<Intent> {
        let cursor = self.cursor;
        if let Some(selected) = self.selected {
            if selected == cursor {
                self.clear_selection();
                return None;
            }
            return self.keyboard_play(selected, cursor);
        }
        if self.can_select(cursor) {
            self.selected = Some(cursor);
            self.pressed = None;
            self.dragging = false;
        }
        None
    }

    fn keyboard_play(&mut self, selected: Square, cursor: Square) -> Option<Intent> {
        match self.attempt_play(selected, cursor) {
            PlayOutcome::Intent(intent) => {
                self.clear_selection();
                Some(intent)
            }
            PlayOutcome::Promotion => None,
            PlayOutcome::Unmatched => {
                if self.can_select(cursor) {
                    self.selected = Some(cursor);
                    self.pressed = None;
                    self.dragging = false;
                    None
                } else if self.allow_premove && self.has_piece(selected) {
                    self.queue_premove(selected, cursor)
                } else {
                    self.clear_selection();
                    None
                }
            }
        }
    }

    fn handle_direction(&mut self, direction: Direction) {
        if let Some(choice) = self.promotion.as_mut() {
            cycle_promotion(
                choice,
                matches!(direction, Direction::Right | Direction::Down),
            );
            return;
        }
        self.cursor = step_cursor(self.cursor, direction, self.orientation);
    }

    fn cancel(&mut self) {
        if self.has_active_move_state() || self.shape_from.is_some() {
            self.clear_move_state();
        } else {
            self.typed.clear();
        }
    }
}

fn promotion_role(character: char) -> Option<Role> {
    match character.to_ascii_lowercase() {
        'q' => Some(Role::Queen),
        'r' => Some(Role::Rook),
        'b' => Some(Role::Bishop),
        'n' => Some(Role::Knight),
        _ => None,
    }
}

fn cycle_promotion(choice: &mut super::resolve_intent::PromotionChoice, forward: bool) {
    let len = choice.options.len();
    let current = choice
        .options
        .iter()
        .position(|role| *role == choice.selected)
        .unwrap_or(0);
    let next = if forward {
        (current + 1) % len
    } else {
        (current + len - 1) % len
    };
    if let Some(role) = choice.options.get(next) {
        choice.selected = *role;
    }
}

#[derive(Clone, Copy)]
enum Direction {
    Left,
    Right,
    Up,
    Down,
}

fn direction_delta(direction: Direction, orientation: Orientation) -> (i16, i16) {
    match (direction, orientation) {
        (Direction::Left, Orientation::WhiteBottom) => (-1, 0),
        (Direction::Right, Orientation::WhiteBottom) => (1, 0),
        (Direction::Up, Orientation::WhiteBottom) => (0, 1),
        (Direction::Down, Orientation::WhiteBottom) => (0, -1),
        (Direction::Left, Orientation::BlackBottom) => (1, 0),
        (Direction::Right, Orientation::BlackBottom) => (-1, 0),
        (Direction::Up, Orientation::BlackBottom) => (0, -1),
        (Direction::Down, Orientation::BlackBottom) => (0, 1),
    }
}

fn step_cursor(square: Square, direction: Direction, orientation: Orientation) -> Square {
    let raw = u8::from(square);
    let file = i16::from(raw % 8);
    let rank = i16::from(raw / 8);
    let (df, dr) = direction_delta(direction, orientation);
    let new_file = (file + df).clamp(0, 7) as u8;
    let new_rank = (rank + dr).clamp(0, 7) as u8;
    Square::try_from(new_rank * 8 + new_file).unwrap_or(square)
}
