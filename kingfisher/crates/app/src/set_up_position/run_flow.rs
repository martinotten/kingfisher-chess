//! The state, constructors and action dispatch of one setup session.

use kingfisher_domain::set_up_position::SetupPosition;
use shakmaty::Chess;

use super::describe_actions::{AppliedSetup, SetupAction, SetupEffects};
use super::describe_snapshot::{FenError, SetupMode};
use super::edit_position::edit_position;

/// One position editor session for a new game or an open game.
pub struct SetupPositionFlow {
    pub(super) mode: SetupMode,
    pub(super) position: SetupPosition,
    pub(super) brush: Option<shakmaty::Piece>,
    pub(super) flipped: bool,
    pub(super) fen_text: String,
    pub(super) fen_error: Option<FenError>,
    pub(super) halfmove_text: String,
    pub(super) fullmove_text: String,
    pub(super) confirm_apply: bool,
    pub(super) finished: bool,
}

impl SetupPositionFlow {
    /// Creates a session for starting a new game from the standard position.
    pub fn new_game() -> Self {
        Self::from_position(SetupMode::NewGame, SetupPosition::new(), false)
    }

    /// Creates a session editing the position shown in a game.
    pub fn edit_game(position: &Chess, has_moves: bool, flipped: bool) -> Self {
        Self::from_position(
            SetupMode::EditGame { has_moves },
            SetupPosition::from_position(position),
            flipped,
        )
    }

    fn from_position(mode: SetupMode, position: SetupPosition, flipped: bool) -> Self {
        let fen_text = position.fen();
        Self {
            mode,
            halfmove_text: position.halfmoves().to_string(),
            fullmove_text: position.fullmoves().to_string(),
            position,
            brush: Some(shakmaty::Piece {
                color: shakmaty::Color::White,
                role: shakmaty::Role::Pawn,
            }),
            flipped,
            fen_text,
            fen_error: None,
            confirm_apply: false,
            finished: false,
        }
    }

    /// The kind of session this is.
    pub const fn mode(&self) -> SetupMode {
        self.mode
    }

    /// Applies one action and reports what the composer must do.
    pub fn apply(&mut self, action: SetupAction) -> SetupEffects {
        let mut effects = SetupEffects::default();
        if self.finished {
            return effects;
        }
        match action {
            SetupAction::Cancel => {
                self.finished = true;
                effects.cancelled = true;
            }
            SetupAction::Apply => self.request_apply(&mut effects),
            SetupAction::ConfirmApply => self.confirm_apply(&mut effects),
            SetupAction::DismissConfirm => self.confirm_apply = false,
            other => {
                self.confirm_apply = false;
                edit_position(self, &other);
            }
        }
        effects
    }

    fn request_apply(&mut self, effects: &mut SetupEffects) {
        if !self.can_apply() {
            return;
        }
        if matches!(self.mode, SetupMode::EditGame { has_moves: true }) && !self.confirm_apply {
            self.confirm_apply = true;
            return;
        }
        self.emit_apply(effects);
    }

    fn confirm_apply(&mut self, effects: &mut SetupEffects) {
        if !self.confirm_apply || !self.can_apply() {
            return;
        }
        self.confirm_apply = false;
        self.emit_apply(effects);
    }

    fn emit_apply(&mut self, effects: &mut SetupEffects) {
        if let Ok(start) = self.position.validate() {
            self.finished = true;
            effects.applied = Some(AppliedSetup {
                start,
                flipped: self.flipped,
            });
        }
    }
}

impl Default for SetupPositionFlow {
    fn default() -> Self {
        Self::new_game()
    }
}
