//! Everything the game view draws, computed from the game state.

use kingfisher_domain::count_material::MaterialPoints;
use kingfisher_domain::game_tree::Step;
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Color, Position, Square};

use super::describe_clock::{ClockFace, clock_face, next_clock_change as delay_until_change};
use super::describe_form::SetupForm;
use super::describe_game::GameState;
use super::describe_setup::{ColourChoice, GameSetup, SidePlayer, SideSetup};
use super::play_game::PlayGame;
use super::run_clock::{ClockTimes, Millis, Timestamp};
use crate::run_engine::EngineBinary;

/// Identifies one game of a play tab so late events of an older game are ignored.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct PlaySessionId(u64);

impl PlaySessionId {
    /// Creates a session identifier from its number.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    /// The number behind the identifier.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// One installed engine the setup form can choose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineChoice {
    /// Display name reported by the engine.
    pub name: String,
    /// Binary and arguments started for the engine.
    pub binary: EngineBinary,
}

/// What the play view currently shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlayScreen {
    /// The setup form before a game starts.
    Setup(SetupForm),
    /// A running or finished game.
    Game(GameSnapshot),
}

/// The complete visible state of a play tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlaySnapshot {
    /// Identifies the game of this tab.
    pub session: PlaySessionId,
    /// Setup form or game.
    pub screen: PlayScreen,
    /// Installed engines currently available.
    pub engines: Vec<EngineChoice>,
}

/// One side as shown around the board.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayerSnapshot {
    /// Name shown for the side.
    pub name: String,
    /// Whether an engine plays this side.
    pub engine: bool,
}

/// One played move in the move list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MoveSnapshot {
    /// Side that played the move.
    pub side: Color,
    /// Full move number before the move.
    pub number: u32,
    /// Standard algebraic notation.
    pub san: String,
}

/// The visible state of one game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameSnapshot {
    /// Phase the state machine is in.
    pub state: GameState,
    /// White side.
    pub white: PlayerSnapshot,
    /// Black side.
    pub black: PlayerSnapshot,
    /// Current position on the board.
    pub position: Chess,
    /// Squares of the last move.
    pub last_move: Option<(Square, Square)>,
    /// Moves of the main line.
    pub moves: Vec<MoveSnapshot>,
    /// Material advantage in pawn units from White's point of view.
    pub material: MaterialPoints,
    /// White's clock, if timed.
    pub white_clock: Option<ClockFace>,
    /// Black's clock, if timed.
    pub black_clock: Option<ClockFace>,
    /// Time until the next visible clock digit changes.
    pub next_clock_change: Option<Millis>,
    /// Queued premove, if any.
    pub premove: Option<UciMove>,
    /// Whether the board currently accepts premoves.
    pub premove_allowed: bool,
    /// Colour shown at the bottom of the board.
    pub bottom: Color,
    /// Whether a takeback is available.
    pub can_take_back: bool,
    /// Side that resigns when the player resigns, if the game is active.
    pub resign_side: Option<Color>,
}

impl GameSnapshot {
    /// The colour at the top of the board.
    pub fn top(&self) -> Color {
        !self.bottom
    }
}

impl PlayGame {
    /// Describes the current game for the view at `now`.
    pub fn snapshot(&self, now: Timestamp, flipped: bool) -> GameSnapshot {
        let state = self.core.state.clone();
        let (moves, last_move) = self.describe_moves();
        let times = self.clock_times(now);
        let active = active_clock(&state);
        let white_clock = times
            .white
            .map(|millis| clock_face(millis, active == Some(Color::White)));
        let black_clock = times
            .black
            .map(|millis| clock_face(millis, active == Some(Color::Black)));
        let next_clock_change = active
            .and_then(|side| remaining_for(times, side))
            .map(delay_until_change);
        GameSnapshot {
            state: state.clone(),
            white: player_of(&self.core.setup.white),
            black: player_of(&self.core.setup.black),
            position: self.core.position.clone(),
            last_move,
            moves,
            material: kingfisher_domain::count_material::count_material(&self.core.position)
                .advantage,
            white_clock,
            black_clock,
            next_clock_change,
            premove: self.core.premove(),
            premove_allowed: premove_allowed(&state, &self.core.setup, self.core.position.turn()),
            bottom: bottom_color(&self.core.setup, flipped),
            can_take_back: self.core.can_take_back(),
            resign_side: resign_side(&state, &self.core.setup),
        }
    }

    fn describe_moves(&self) -> (Vec<MoveSnapshot>, Option<(Square, Square)>) {
        let tree = self.tree();
        let mut moves = Vec::new();
        let mut last_move = None;
        for id in tree.main_line() {
            let Some(node) = tree.node(id) else {
                continue;
            };
            let Some(parent) = node.parent().and_then(|parent| tree.node(parent)) else {
                continue;
            };
            let Some(Step::Move(mv)) = node.step() else {
                continue;
            };
            let position = parent.position();
            moves.push(MoveSnapshot {
                side: position.turn(),
                number: position.fullmoves().get(),
                san: SanPlus::from_move(position.clone(), mv).to_string(),
            });
            last_move = mv.from().map(|from| (from, mv.to()));
        }
        (moves, last_move)
    }

    /// The setup for a rematch: same settings, colours swapped for random colours.
    pub fn rematch_setup(&self, date: String) -> GameSetup {
        let setup = &self.core.setup;
        let first_was_white = setup.first_was_white;
        let (first, second) = if first_was_white {
            (setup.white.clone(), setup.black.clone())
        } else {
            (setup.black.clone(), setup.white.clone())
        };
        let colours = match setup.colours {
            ColourChoice::FirstWhite => ColourChoice::FirstWhite,
            ColourChoice::FirstBlack => ColourChoice::FirstBlack,
            ColourChoice::Random if first_was_white => ColourChoice::FirstBlack,
            ColourChoice::Random => ColourChoice::FirstWhite,
        };
        GameSetup {
            first,
            second,
            colours,
            start: setup.start.clone(),
            book: setup.book.clone(),
            date,
        }
    }
}

fn player_of(side: &SideSetup) -> PlayerSnapshot {
    PlayerSnapshot {
        name: side.name.clone(),
        engine: matches!(side.player, SidePlayer::Engine(_)),
    }
}

fn active_clock(state: &GameState) -> Option<Color> {
    match state {
        GameState::WhoseTurn(side) => Some(*side),
        GameState::EngineThinking { side, paused: None } => Some(*side),
        GameState::SettingUp
        | GameState::EngineThinking {
            paused: Some(_), ..
        }
        | GameState::Over(_) => None,
    }
}

fn remaining_for(times: ClockTimes, side: Color) -> Option<Millis> {
    match side {
        Color::White => times.white,
        Color::Black => times.black,
    }
}

fn premove_allowed(
    state: &GameState,
    setup: &super::resolve_setup::ResolvedSetup,
    turn: Color,
) -> bool {
    match state {
        GameState::SettingUp | GameState::Over(_) => return false,
        GameState::EngineThinking {
            paused: Some(_), ..
        } => return false,
        GameState::WhoseTurn(_) | GameState::EngineThinking { paused: None, .. } => {}
    }
    let white_engine = matches!(setup.white.player, SidePlayer::Engine(_));
    let black_engine = matches!(setup.black.player, SidePlayer::Engine(_));
    let engine_to_move = match turn {
        Color::White => white_engine,
        Color::Black => black_engine,
    };
    white_engine != black_engine && engine_to_move
}

fn resign_side(state: &GameState, setup: &super::resolve_setup::ResolvedSetup) -> Option<Color> {
    match state {
        GameState::SettingUp | GameState::Over(_) => None,
        GameState::WhoseTurn(side) | GameState::EngineThinking { side, .. } => {
            Some(match (&setup.white.player, &setup.black.player) {
                (SidePlayer::Person, SidePlayer::Engine(_)) => Color::White,
                (SidePlayer::Engine(_), SidePlayer::Person) => Color::Black,
                _ => *side,
            })
        }
    }
}

fn bottom_color(setup: &super::resolve_setup::ResolvedSetup, flipped: bool) -> Color {
    let white_engine = matches!(setup.white.player, SidePlayer::Engine(_));
    let black_engine = matches!(setup.black.player, SidePlayer::Engine(_));
    let base = match (white_engine, black_engine) {
        (false, true) => Color::White,
        (true, false) => Color::Black,
        _ => Color::White,
    };
    if flipped { !base } else { base }
}
