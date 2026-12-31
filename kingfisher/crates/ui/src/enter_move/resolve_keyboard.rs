//! Keyboard cursor mode, typed move entry and key event consumption.

use shakmaty::{Role, Square};

use super::read_entry::validate;
use super::resolve_intent::{
    EntryValidation, Intent, KeyInput, KeyResult, MoveMachine, PromotionChoice,
};
use super::resolve_pointer::PlayOutcome;
use crate::draw_board::Orientation;

#[derive(Clone, Copy)]
enum Direction {
    Left,
    Right,
    Up,
    Down,
}

fn direction_of(key: KeyInput) -> Option<Direction> {
    match key {
        KeyInput::Left => Some(Direction::Left),
        KeyInput::Right => Some(Direction::Right),
        KeyInput::Up => Some(Direction::Up),
        KeyInput::Down => Some(Direction::Down),
        _ => None,
    }
}

impl MoveMachine {
    pub(super) fn press_read_only_key(&mut self, key: KeyInput) -> KeyResult {
        if (key == KeyInput::Space || key == KeyInput::Enter) && !self.cursor_mode {
            self.cursor_mode = true;
            return KeyResult::Consumed(None);
        }
        if key == KeyInput::Escape && self.cursor_mode {
            self.cursor_mode = false;
            return KeyResult::Consumed(None);
        }
        if !self.cursor_mode {
            return KeyResult::Propagated;
        }
        if let Some(direction) = direction_of(key) {
            self.move_cursor(direction);
        }
        match key {
            KeyInput::Left
            | KeyInput::Right
            | KeyInput::Up
            | KeyInput::Down
            | KeyInput::Home
            | KeyInput::End
            | KeyInput::Space
            | KeyInput::Enter => KeyResult::Consumed(None),
            _ => KeyResult::Propagated,
        }
    }

    pub(super) fn press_editable_key(&mut self, key: KeyInput) -> KeyResult {
        match key {
            KeyInput::Left => self.press_direction_key(Direction::Left),
            KeyInput::Right => self.press_direction_key(Direction::Right),
            KeyInput::Up => self.press_direction_key(Direction::Up),
            KeyInput::Down => self.press_direction_key(Direction::Down),
            KeyInput::Home | KeyInput::End => {
                if self.cursor_mode {
                    KeyResult::Consumed(None)
                } else {
                    KeyResult::Propagated
                }
            }
            KeyInput::Space => self.press_space_key(),
            KeyInput::Enter => self.press_enter_key(),
            KeyInput::Escape => self.press_escape_key(),
            KeyInput::Backspace => self.press_backspace_key(),
            KeyInput::Character(character) => self.press_character_key(character),
        }
    }

    fn press_direction_key(&mut self, direction: Direction) -> KeyResult {
        if !self.cursor_mode && self.promotion.is_none() {
            return KeyResult::Propagated;
        }
        self.handle_direction(direction);
        KeyResult::Consumed(None)
    }

    fn press_space_key(&mut self) -> KeyResult {
        if self.cursor_mode {
            return KeyResult::Consumed(self.handle_enter());
        }
        if self.typed.is_empty() {
            self.cursor_mode = true;
        }
        KeyResult::Consumed(None)
    }

    fn press_enter_key(&mut self) -> KeyResult {
        if !self.cursor_mode && self.promotion.is_none() && self.typed.is_empty() {
            self.cursor_mode = true;
            return KeyResult::Consumed(None);
        }
        KeyResult::Consumed(self.handle_enter())
    }

    fn press_escape_key(&mut self) -> KeyResult {
        if self.cursor_mode {
            self.cursor_mode = false;
            self.cancel();
            return KeyResult::Consumed(None);
        }
        if self.has_active_move_state() || self.shape_from.is_some() || !self.typed.is_empty() {
            self.cancel();
            return KeyResult::Consumed(None);
        }
        KeyResult::Propagated
    }

    fn press_backspace_key(&mut self) -> KeyResult {
        if self.typed.is_empty() && !self.cursor_mode {
            return KeyResult::Propagated;
        }
        self.typed.pop();
        KeyResult::Consumed(None)
    }

    fn press_character_key(&mut self, character: char) -> KeyResult {
        if self.promotion.is_some() {
            if let Some(role) = promotion_role(character) {
                return KeyResult::Consumed(self.pick_promotion(role));
            }
            return KeyResult::Consumed(None);
        }
        if !self.cursor_mode {
            return KeyResult::Propagated;
        }
        if character.is_ascii_graphic() {
            if self.typed.len() < 12 {
                self.typed.push(character);
            }
            return KeyResult::Consumed(None);
        }
        KeyResult::Propagated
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
        self.move_cursor(direction);
    }

    fn move_cursor(&mut self, direction: Direction) {
        self.cursor = step_cursor(self.cursor, direction, self.orientation);
    }

    fn cancel(&mut self) {
        self.clear_move_state();
        self.typed.clear();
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

fn cycle_promotion(choice: &mut PromotionChoice, forward: bool) {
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
    choice.selected = choice.options.get(next).copied().unwrap_or(choice.selected);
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
