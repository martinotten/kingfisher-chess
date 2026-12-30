//! Pointer handling, promotions and premove values for [`MoveMachine`].

use shakmaty::{Move, Position, Role, Square};

use super::read_legal_moves::{matches_squares, promotion_roles};
use super::resolve_intent::{
    Intent, Modifiers, MoveMachine, PointerButton, Premove, PromotionChoice,
};
use crate::draw_board::ShapeColor;

pub(super) enum PlayOutcome {
    Intent(Intent),
    Promotion,
    Unmatched,
}

impl MoveMachine {
    pub(super) fn pointer_down(
        &mut self,
        square: Option<Square>,
        button: PointerButton,
        modifiers: Modifiers,
    ) -> Option<Intent> {
        match button {
            PointerButton::Right => {
                self.right_down(square, modifiers);
                None
            }
            PointerButton::Left => self.left_down(square),
        }
    }

    fn right_down(&mut self, square: Option<Square>, modifiers: Modifiers) {
        if self.has_active_move_state() {
            self.clear_move_state();
            return;
        }
        self.shape_from = square.map(|square| (square, shape_colour(modifiers)));
        self.shape_to = square;
    }

    fn left_down(&mut self, square: Option<Square>) -> Option<Intent> {
        let Some(square) = square else {
            self.clear_selection();
            return None;
        };
        self.cursor = square;
        if self.promotion.is_some() {
            return None;
        }
        if let Some(selected) = self.selected {
            if selected == square {
                self.clear_selection();
                return None;
            }
            return self.left_on_second_square(selected, square);
        }
        if self.can_select(square) {
            self.selected = Some(square);
            self.pressed = Some(square);
            self.dragging = false;
        }
        None
    }

    fn left_on_second_square(&mut self, selected: Square, square: Square) -> Option<Intent> {
        match self.attempt_play(selected, square) {
            PlayOutcome::Intent(intent) => {
                self.clear_selection();
                Some(intent)
            }
            PlayOutcome::Promotion => None,
            PlayOutcome::Unmatched => {
                if self.can_select(square) {
                    self.selected = Some(square);
                    self.pressed = Some(square);
                    self.dragging = false;
                    None
                } else if self.allow_premove && self.has_piece(selected) {
                    self.queue_premove(selected, square)
                } else {
                    self.clear_selection();
                    None
                }
            }
        }
    }

    pub(super) fn pointer_move(&mut self, square: Option<Square>) {
        if self.shape_from.is_some() {
            self.shape_to = square;
            return;
        }
        if let Some(from) = self.pressed {
            self.drag_target = square;
            if square != Some(from) {
                self.dragging = true;
            }
        }
    }

    pub(super) fn pointer_up(&mut self, square: Option<Square>) -> Option<Intent> {
        if let Some((from, colour)) = self.shape_from.take() {
            self.shape_to = None;
            return shape_intent(from, square, colour);
        }
        let from = self.pressed.take()?;
        self.dragging = false;
        self.drag_target = None;
        let Some(to) = square else {
            self.clear_selection();
            return None;
        };
        if to == from {
            return None;
        }
        match self.attempt_play(from, to) {
            PlayOutcome::Intent(intent) => {
                self.clear_selection();
                Some(intent)
            }
            PlayOutcome::Promotion => {
                self.clear_selection();
                None
            }
            PlayOutcome::Unmatched => {
                if self.allow_premove && self.has_piece(from) && !self.can_select(to) {
                    self.queue_premove(from, to)
                } else {
                    self.clear_selection();
                    None
                }
            }
        }
    }

    pub(super) fn attempt_play(&mut self, from: Square, to: Square) -> PlayOutcome {
        let matches: Vec<Move> = self
            .legal_moves
            .iter()
            .copied()
            .filter(|moves| matches_squares(*moves, from, to))
            .collect();
        if matches.is_empty() {
            return PlayOutcome::Unmatched;
        }
        let roles = promotion_roles(&matches);
        if roles.is_empty()
            && let Some(chosen) = matches.first().copied()
        {
            self.clear_selection();
            return PlayOutcome::Intent(Intent::Move(chosen));
        }
        let selected = roles.first().copied().unwrap_or(Role::Queen);
        self.promotion = Some(PromotionChoice {
            from,
            to,
            options: roles,
            selected,
        });
        self.clear_selection();
        PlayOutcome::Promotion
    }

    pub(super) fn pick_promotion(&mut self, role: Role) -> Option<Intent> {
        let choice = self.promotion.as_ref()?;
        let (from, to) = (choice.from, choice.to);
        let found = self.legal_moves.iter().copied().find(|moves| {
            matches_squares(*moves, from, to) && promotion_role(*moves) == Some(role)
        });
        let chosen = found?;
        self.promotion = None;
        self.clear_selection();
        Some(Intent::Move(chosen))
    }

    pub(super) fn can_select(&self, square: Square) -> bool {
        let Some(piece) = self.position.board().piece_at(square) else {
            return false;
        };
        self.allow_premove || piece.color == self.position.turn()
    }

    pub(super) fn has_piece(&self, square: Square) -> bool {
        self.position.board().piece_at(square).is_some()
    }

    pub(super) fn queue_premove(&mut self, from: Square, to: Square) -> Option<Intent> {
        let promotion = promotion_if_pawn_reaches_back_rank(self.position.board(), from, to);
        let premove = Premove::new(from, to, promotion);
        self.premoves.push(premove);
        self.clear_selection();
        Some(Intent::QueuePremove(premove))
    }
}

fn promotion_role(moves: Move) -> Option<Role> {
    match moves {
        Move::Normal { promotion, .. } => promotion,
        _ => None,
    }
}

fn promotion_if_pawn_reaches_back_rank(
    board: &shakmaty::Board,
    from: Square,
    to: Square,
) -> Option<Role> {
    let piece = board.piece_at(from)?;
    if piece.role != Role::Pawn {
        return None;
    }
    let rank = u8::from(to) / 8;
    if rank == 0 || rank == 7 {
        Some(Role::Queen)
    } else {
        None
    }
}

fn shape_intent(from: Square, to: Option<Square>, colour: ShapeColor) -> Option<Intent> {
    let to = to?;
    if to == from {
        Some(Intent::DrawCircle {
            square: from,
            color: colour,
        })
    } else {
        Some(Intent::DrawArrow {
            from,
            to,
            color: colour,
        })
    }
}

fn shape_colour(modifiers: Modifiers) -> ShapeColor {
    if modifiers.ctrl || modifiers.meta {
        ShapeColor::Red
    } else if modifiers.alt {
        ShapeColor::Blue
    } else if modifiers.shift {
        ShapeColor::Yellow
    } else {
        ShapeColor::Green
    }
}
