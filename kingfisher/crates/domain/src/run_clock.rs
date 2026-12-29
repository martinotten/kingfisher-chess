//! A chess clock as a value: time controls, presses, flags and takebacks.

use shakmaty::Color;

/// A duration in whole milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Millis(pub u64);

/// An absolute time in Unix milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Timestamp(pub u64);

/// Time control for one side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeControl {
    /// The side never runs out of time.
    Unlimited,
    /// One fixed period without increment.
    SuddenDeath {
        /// Starting time.
        initial: Millis,
    },
    /// A base time plus an increment for every successful press.
    Increment {
        /// Starting time.
        initial: Millis,
        /// Time added after each successful press.
        increment: Millis,
    },
    /// A repeating period of `moves` moves with a fresh starting time.
    MovesPerPeriod {
        /// Moves per period; must be at least one.
        moves: u32,
        /// Starting time for each period.
        initial: Millis,
        /// Time added after each successful press within the period.
        increment: Millis,
    },
}

/// Remaining times of both sides; `None` means unlimited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockTimes {
    /// White's remaining time.
    pub white: Option<Millis>,
    /// Black's remaining time.
    pub black: Option<Millis>,
}

/// Why a clock operation was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ClockError {
    /// A side tried to move when the other side is to move.
    #[error("it is not {expected:?}'s turn")]
    NotThisSidesTurn {
        /// Side that is to move.
        expected: Color,
        /// Side that tried to move.
        attempted: Color,
    },
    /// A press arrived at or after the mover's flag fell.
    #[error("{loser:?} lost on time")]
    TimeExpired {
        /// Side whose flag fell.
        loser: Color,
    },
    /// A time control cannot be used.
    #[error("invalid time control")]
    InvalidControl,
    /// More presses were undone than the clock history holds.
    #[error("no move to take back")]
    NothingToTakeBack,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SideState {
    control: TimeControl,
    remaining: Millis,
    moves_in_period: u32,
}

impl SideState {
    fn new(control: TimeControl) -> Self {
        let remaining = match control {
            TimeControl::Unlimited => Millis(0),
            TimeControl::SuddenDeath { initial }
            | TimeControl::Increment { initial, .. }
            | TimeControl::MovesPerPeriod { initial, .. } => initial,
        };
        Self {
            control,
            remaining,
            moves_in_period: 0,
        }
    }

    fn is_timed(&self) -> bool {
        !matches!(self.control, TimeControl::Unlimited)
    }

    fn advance(&mut self, elapsed: Millis) {
        match self.control {
            TimeControl::Unlimited => {}
            TimeControl::SuddenDeath { .. } => {
                self.remaining = Millis(self.remaining.0.saturating_sub(elapsed.0));
            }
            TimeControl::Increment { increment, .. } => {
                let base = self.remaining.0.saturating_sub(elapsed.0);
                self.remaining = Millis(base.saturating_add(increment.0));
            }
            TimeControl::MovesPerPeriod {
                moves,
                initial,
                increment,
            } => {
                let base = self.remaining.0.saturating_sub(elapsed.0);
                self.moves_in_period = self.moves_in_period.saturating_add(1);
                if self.moves_in_period >= moves {
                    self.moves_in_period = 0;
                    self.remaining = initial;
                } else {
                    self.remaining = Millis(base.saturating_add(increment.0));
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Snapshot {
    white: SideState,
    black: SideState,
    turn: Color,
}

/// Chess clock state with per-side controls and takeback history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChessClock {
    white: SideState,
    black: SideState,
    turn: Color,
    last_tick: Timestamp,
    history: Vec<Snapshot>,
}

impl ChessClock {
    /// Starts a clock at `now` with `turn` to move.
    ///
    /// # Errors
    ///
    /// Returns [`ClockError::InvalidControl`] when a time control has zero
    /// moves per period.
    pub fn start(
        white: TimeControl,
        black: TimeControl,
        turn: Color,
        now: Timestamp,
    ) -> Result<Self, ClockError> {
        validate_control(white)?;
        validate_control(black)?;
        Ok(Self {
            white: SideState::new(white),
            black: SideState::new(black),
            turn,
            last_tick: now,
            history: Vec::new(),
        })
    }

    /// Side whose clock is running now.
    pub fn turn(&self) -> Color {
        self.turn
    }

    /// Time of the side to move, if any, projected to `now`.
    pub fn remaining(&self, now: Timestamp) -> ClockTimes {
        let elapsed = elapsed_since(self.last_tick, now).0;
        ClockTimes {
            white: self.remaining_side(Color::White, elapsed),
            black: self.remaining_side(Color::Black, elapsed),
        }
    }

    /// Remaining time of one side at `now`, or `None` when unlimited.
    pub fn remaining_for(&self, side: Color, now: Timestamp) -> Option<Millis> {
        match side {
            Color::White => self.remaining(now).white,
            Color::Black => self.remaining(now).black,
        }
    }

    /// Timestamp when the side to move would run out of time.
    pub fn flag_at(&self) -> Option<Timestamp> {
        let side = self.side(self.turn);
        side.is_timed()
            .then(|| Timestamp(self.last_tick.0.saturating_add(side.remaining.0)))
    }

    /// Side whose flag has fallen by `now`, if any.
    pub fn flagged(&self, now: Timestamp) -> Option<Color> {
        let deadline = self.flag_at()?;
        (now.0 >= deadline.0).then_some(self.turn)
    }

    /// Records a successful move by `mover` at `at`, charging elapsed time and
    /// adding the increment.
    ///
    /// # Errors
    ///
    /// Returns [`ClockError::NotThisSidesTurn`] when `mover` is not to move.
    /// Returns [`ClockError::TimeExpired`] when `at` is at or after the
    /// mover's flag; the clock is left unchanged in that case.
    pub fn press(&mut self, mover: Color, at: Timestamp) -> Result<(), ClockError> {
        if mover != self.turn {
            return Err(ClockError::NotThisSidesTurn {
                expected: self.turn,
                attempted: mover,
            });
        }
        let elapsed = elapsed_since(self.last_tick, at);
        if expired(self.side(mover), elapsed) {
            return Err(ClockError::TimeExpired { loser: mover });
        }
        let snapshot = Snapshot {
            white: self.white.clone(),
            black: self.black.clone(),
            turn: self.turn,
        };
        self.side_mut(mover).advance(elapsed);
        self.last_tick = at;
        self.turn = opposite(mover);
        self.history.push(snapshot);
        Ok(())
    }

    /// Undoes the last `plies` successful presses and restarts the running
    /// clock at `now` from the restored times.
    ///
    /// # Errors
    ///
    /// Returns [`ClockError::NothingToTakeBack`] when fewer presses exist.
    pub fn take_back(&mut self, plies: usize, now: Timestamp) -> Result<(), ClockError> {
        if plies == 0 {
            return Ok(());
        }
        if plies > self.history.len() {
            return Err(ClockError::NothingToTakeBack);
        }
        let keep = self.history.len() - plies;
        for snapshot in self.history.split_off(keep).into_iter().rev() {
            self.white = snapshot.white;
            self.black = snapshot.black;
            self.turn = snapshot.turn;
            self.last_tick = now;
        }
        Ok(())
    }

    fn remaining_side(&self, side: Color, elapsed: u64) -> Option<Millis> {
        let state = self.side(side);
        state.is_timed().then(|| {
            let deduction = if self.turn == side { elapsed } else { 0 };
            Millis(state.remaining.0.saturating_sub(deduction))
        })
    }

    fn side(&self, side: Color) -> &SideState {
        match side {
            Color::White => &self.white,
            Color::Black => &self.black,
        }
    }

    fn side_mut(&mut self, side: Color) -> &mut SideState {
        match side {
            Color::White => &mut self.white,
            Color::Black => &mut self.black,
        }
    }
}

fn validate_control(control: TimeControl) -> Result<(), ClockError> {
    let invalid = matches!(control, TimeControl::MovesPerPeriod { moves: 0, .. });
    if invalid {
        Err(ClockError::InvalidControl)
    } else {
        Ok(())
    }
}

fn elapsed_since(last: Timestamp, now: Timestamp) -> Millis {
    Millis(now.0.saturating_sub(last.0))
}

fn expired(state: &SideState, elapsed: Millis) -> bool {
    state.is_timed() && elapsed.0 >= state.remaining.0
}

fn opposite(side: Color) -> Color {
    match side {
        Color::White => Color::Black,
        Color::Black => Color::White,
    }
}
