//! The game core: state machine enum, clocks, tree and transition helpers.

use std::collections::HashMap;

use kingfisher_domain::edit_tree::{Edit, Editor, PlayPlace};
use kingfisher_domain::game_tree::{GameTree, NodeId, StartPosition, Step};
use kingfisher_domain::run_clock::{ChessClock, ClockTimes, Timestamp};
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Color, Move, Position};

use crate::run_engine::SearchRequest;

use super::describe_game::{
    BookFault, DrawReason, EngineFailure, GameEvent, GameResult, GameState, SearchToken,
};
use super::describe_setup::{BookFormat, BookSetup, GameSetup, SidePlayer};
use super::edit_move_tree::format_time_control_tag;
use super::error::{PlayError, SetupError};
use super::resolve_setup::{ResolvedSetup, StartContent};

/// The full game state machine with all data one game owns.
pub(super) struct GameCore {
    pub(super) setup: ResolvedSetup,
    pub(super) start: StartPosition,
    pub(super) position: Chess,
    pub(super) editor: Editor,
    pub(super) clock: ChessClock,
    pub(super) state: GameState,
    pub(super) moves: Vec<MoveRecord>,
    pub(super) prefix_plies: usize,
    pub(super) counts: HashMap<String, u32>,
    pub(super) premove: Option<Premove>,
    pub(super) draw_offer: Option<Color>,
    pub(super) token_counter: u64,
    pub(super) active_token: Option<SearchToken>,
    pub(super) paused_at: Option<Timestamp>,
    pub(super) clock_offset: u64,
    pub(super) book: Option<BookSetup>,
}

/// One played move and its node in the editable tree.
#[derive(Clone, Copy, Debug)]
pub(super) struct MoveRecord {
    pub(super) mv: Move,
    pub(super) node: NodeId,
}

/// A move queued for the side not to move.
#[derive(Clone, Copy, Debug)]
pub(super) struct Premove {
    pub(super) color: Color,
    pub(super) mv: UciMove,
}

/// The result of one core input: visible events and engine work to run.
#[derive(Debug, Default)]
pub(super) struct CoreResult {
    pub(super) events: Vec<GameEvent>,
    pub(super) effects: Vec<Effect>,
}

impl CoreResult {
    pub(super) fn new() -> Self {
        Self::default()
    }
}

/// Work the async facade must start or cancel.
#[derive(Debug)]
pub(super) enum Effect {
    StartSearch {
        token: SearchToken,
        side: Color,
        request: SearchRequest,
        book: Option<BookQuery>,
    },
    CancelSearch {
        token: SearchToken,
    },
}

/// The Polyglot lookup needed before an engine search.
#[derive(Debug)]
pub(super) struct BookQuery {
    pub(super) book: BookSetup,
    pub(super) position: Chess,
}

impl GameCore {
    /// Creates a game in [`GameState::SettingUp`] with its tree and clocks.
    pub(super) fn new(
        setup: ResolvedSetup,
        content: StartContent,
    ) -> Result<Self, PlayError> {
        let book = setup
            .book
            .clone()
            .filter(|item| item.format() == Some(BookFormat::Polyglot));
        let start = content.start;
        let position = start.position().clone();
        let clock = ChessClock::start(
            setup.white.clock.clone(),
            setup.black.clock.clone(),
            position.turn(),
            Timestamp(0),
        )
        .map_err(|error| {
            SetupError::new(
                super::error::SetupField::FirstClock,
                super::error::SetupProblem::InvalidClock(error),
            )
        })?;
        let editor = Editor::new(GameTree::new(start.clone()));
        let mut core = Self {
            setup,
            start,
            position,
            editor,
            clock,
            state: GameState::SettingUp,
            moves: Vec::new(),
            prefix_plies: 0,
            counts: HashMap::new(),
            premove: None,
            draw_offer: None,
            token_counter: 0,
            active_token: None,
            paused_at: None,
            clock_offset: 0,
            book,
        };
        core.set_initial_tags()?;
        core.counts.insert(key_of(&core.position), 1);
        for mv in content.moves {
            core.apply_prefix_move(mv)?;
        }
        core.prefix_plies = core.moves.len();
        Ok(core)
    }

    fn apply_prefix_move(&mut self, mv: Move) -> Result<(), PlayError> {
        let next = self
            .position
            .clone()
            .play(mv)
            .map_err(|_| PlayError::History)?;
        let node = self.play_tree_node(mv)?;
        self.position = next;
        let key = key_of(&self.position);
        let count = self.counts.entry(key).or_insert(0);
        *count = count.saturating_add(1);
        self.moves.push(MoveRecord { mv, node });
        Ok(())
    }

    /// Starts the clock and moves from setup to the first turn.
    pub(super) fn begin(&mut self, now: Timestamp) -> Result<CoreResult, PlayError> {
        if self.state != GameState::SettingUp {
            return Err(PlayError::AlreadyStarted);
        }
        self.clock = ChessClock::start(
            self.setup.white.clock.clone(),
            self.setup.black.clock.clone(),
            self.position.turn(),
            now,
        )
        .map_err(|error| {
            SetupError::new(
                super::error::SetupField::FirstClock,
                super::error::SetupProblem::InvalidClock(error),
            )
        })?;
        self.clock_offset = 0;
        self.paused_at = None;
        let mut out = CoreResult::new();
        if !self.check_automatic_end(&mut out)? {
            self.enter_turn(now, &mut out);
        }
        Ok(out)
    }

    pub(super) fn state(&self) -> &GameState {
        &self.state
    }

    pub(super) fn tree(&self) -> GameTree {
        self.editor.tree().clone()
    }

    pub(super) fn effective_now(&self, now: Timestamp) -> Timestamp {
        let base = self.paused_at.unwrap_or(now);
        Timestamp(base.0.saturating_sub(self.clock_offset))
    }

    pub(super) fn clock_times(&self, now: Timestamp) -> ClockTimes {
        let at = if self.state == GameState::SettingUp {
            Timestamp(0)
        } else {
            self.effective_now(now)
        };
        self.clock.remaining(at)
    }

    pub(super) fn side_player(&self, side: Color) -> &SidePlayer {
        match side {
            Color::White => &self.setup.white.player,
            Color::Black => &self.setup.black.player,
        }
    }

    pub(super) fn is_engine(&self, side: Color) -> bool {
        matches!(self.side_player(side), SidePlayer::Engine(_))
    }

    pub(super) fn premove(&self) -> Option<UciMove> {
        self.premove.map(|premove| premove.mv)
    }

    pub(super) fn claimable_draw(&self) -> Option<DrawReason> {
        if matches!(self.state, GameState::SettingUp | GameState::Over(_)) {
            return None;
        }
        if current_count(&self.position, &self.counts) >= 3 {
            return Some(DrawReason::ThreefoldRepetition);
        }
        if self.position.halfmoves() >= 100 {
            return Some(DrawReason::FiftyMoveRule);
        }
        None
    }

    pub(super) fn next_token(&mut self) -> SearchToken {
        self.token_counter = self.token_counter.saturating_add(1);
        SearchToken::new(self.token_counter)
    }

    pub(super) fn enter_turn(&mut self, now: Timestamp, out: &mut CoreResult) {
        let side = self.position.turn();
        if self.is_engine(side) {
            self.start_engine_search(side, now, out);
        } else {
            self.state = GameState::WhoseTurn(side);
        }
    }

    pub(super) fn start_engine_search(
        &mut self,
        side: Color,
        now: Timestamp,
        out: &mut CoreResult,
    ) {
        let token = self.next_token();
        self.active_token = Some(token);
        self.state = GameState::EngineThinking { side, paused: None };
        let request = self.build_search_request(side, now);
        let book = self.book_query();
        out.effects.push(Effect::StartSearch {
            token,
            side,
            request,
            book,
        });
    }

    fn book_query(&self) -> Option<BookQuery> {
        let book = self.book.clone()?;
        if self.moves.len() >= usize::try_from(book.max_plies).ok()? {
            return None;
        }
        Some(BookQuery {
            book,
            position: self.position.clone(),
        })
    }

    pub(super) fn fail_engine(
        &mut self,
        side: Color,
        failure: EngineFailure,
        now: Timestamp,
        out: &mut CoreResult,
    ) {
        self.active_token = None;
        self.state = GameState::EngineThinking {
            side,
            paused: Some(failure.clone()),
        };
        self.paused_at = Some(now);
        out.events.push(GameEvent::EngineFailed { side, failure });
    }

    pub(super) fn fail_engine_book(
        &mut self,
        token: SearchToken,
        fault: BookFault,
        now: Timestamp,
    ) -> Result<CoreResult, PlayError> {
        let side = self.expect_engine_token(token)?;
        let mut out = CoreResult::new();
        if self.flag_fallen(now) {
            self.active_token = None;
            self.end_on_timeout(&mut out)?;
            return Ok(out);
        }
        self.fail_engine(side, EngineFailure::Book(fault), now, &mut out);
        Ok(out)
    }

    pub(super) fn expect_engine_token(
        &self,
        token: SearchToken,
    ) -> Result<Color, PlayError> {
        match &self.state {
            GameState::SettingUp => Err(PlayError::NotStarted),
            GameState::Over(_) => Err(PlayError::GameOver),
            GameState::WhoseTurn(_) => Err(PlayError::NotEngineTurn),
            GameState::EngineThinking { paused: Some(_), .. } => {
                Err(PlayError::EnginePaused)
            }
            GameState::EngineThinking { side, paused: None } => {
                if self.active_token == Some(token) {
                    Ok(*side)
                } else {
                    Err(PlayError::StaleBackground { token })
                }
            }
        }
    }

    pub(super) fn flag_fallen(&self, now: Timestamp) -> bool {
        self.clock.flagged(self.effective_now(now)).is_some()
    }

    pub(super) fn edit(&mut self, edit: Edit) -> Result<(), PlayError> {
        self.editor.apply(edit)?;
        Ok(())
    }

    pub(super) fn play_tree_node(&mut self, mv: Move) -> Result<NodeId, PlayError> {
        let applied = self.editor.apply(Edit::Play {
            step: Step::Move(mv),
            place: PlayPlace::MainLine,
        })?;
        Ok(applied.created.unwrap_or_else(|| self.editor.selected()))
    }

    pub(super) fn set_initial_tags(&mut self) -> Result<(), PlayError> {
        let time_control = format_time_control_tag(
            &self.setup.white.clock,
            &self.setup.black.clock,
        );
        let white = self.setup.white.name.clone();
        let black = self.setup.black.name.clone();
        let date = self.setup.date.clone();
        self.edit(Edit::SetTag {
            name: "White".into(),
            value: white,
        })?;
        self.edit(Edit::SetTag {
            name: "Black".into(),
            value: black,
        })?;
        self.edit(Edit::SetTag {
            name: "Date".into(),
            value: date,
        })?;
        self.edit(Edit::SetOutcome(kingfisher_domain::game_tree::Outcome::Unknown))?;
        self.edit(Edit::SetTag {
            name: "TimeControl".into(),
            value: time_control,
        })?;
        Ok(())
    }

    pub(super) fn finish_game(
        &mut self,
        result: GameResult,
        out: &mut CoreResult,
    ) -> Result<(), PlayError> {
        self.state = GameState::Over(result);
        self.premove = None;
        self.draw_offer = None;
        self.paused_at = None;
        self.clock_offset = 0;
        if let Some(token) = self.active_token.take() {
            out.effects.push(Effect::CancelSearch { token });
        }
        self.set_result_tags(result)?;
        out.events.push(GameEvent::GameOver { result });
        Ok(())
    }
}

/// Canonical key of a position for repetition detection.
pub(super) fn key_of(position: &Chess) -> String {
    let fen = shakmaty::fen::Fen::from_position(position, shakmaty::EnPassantMode::Legal)
        .to_string();
    fen.split_whitespace()
        .take(4)
        .collect::<Vec<_>>()
        .join(" ")
}

pub(super) fn current_count(position: &Chess, counts: &HashMap<String, u32>) -> u32 {
    counts.get(&key_of(position)).copied().unwrap_or(0)
}

/// Checks a setup through the same validator as [`GameSetup::validate`].
pub fn validate(setup: &GameSetup) -> Result<(), SetupError> {
    super::validate_setup::validate_setup(setup)
}
