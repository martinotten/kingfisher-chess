//! A chess clock as a value: time controls, presses, flags and takebacks.

use std::collections::VecDeque;

use shakmaty::Color;

/// A duration in whole milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Millis(pub u64);

/// A reading of a monotonic clock that never goes backwards, in milliseconds.
///
/// It is not Unix time: a corrected wall clock must not change a chess clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Timestamp(pub u64);

/// One period of a chess time control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Period {
    /// Moves in this period; `None` means the period lasts until the game ends.
    pub moves: Option<u32>,
    /// Time added when the period starts.
    pub time: Millis,
    /// Time added after each successful move in this period.
    pub increment: Millis,
}

/// Time control for one side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimeControl {
    /// The side never runs out of time.
    Unlimited,
    /// One or more consecutive periods; the first period's time is the start
    /// time and later periods' time is added when that period begins.
    Timed(Vec<Period>),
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
enum SideTimer {
    Unlimited,
    Timed {
        current: Period,
        upcoming: VecDeque<Period>,
        moves_in_period: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SideState {
    timer: SideTimer,
    remaining: Millis,
}

impl SideState {
    fn new(control: TimeControl) -> Self {
        match control {
            TimeControl::Unlimited => Self {
                timer: SideTimer::Unlimited,
                remaining: Millis(0),
            },
            TimeControl::Timed(periods) => {
                let mut iter = periods.into_iter();
                let current = iter.next().unwrap_or(Period {
                    moves: None,
                    time: Millis(0),
                    increment: Millis(0),
                });
                Self {
                    timer: SideTimer::Timed {
                        current,
                        upcoming: iter.collect(),
                        moves_in_period: 0,
                    },
                    remaining: current.time,
                }
            }
        }
    }

    fn is_timed(&self) -> bool {
        matches!(self.timer, SideTimer::Timed { .. })
    }

    fn advance(&mut self, elapsed: Millis) {
        let SideTimer::Timed {
            current,
            upcoming,
            moves_in_period,
        } = &mut self.timer
        else {
            return;
        };
        self.remaining = Millis(self.remaining.0.saturating_sub(elapsed.0));
        self.remaining = Millis(self.remaining.0.saturating_add(current.increment.0));
        let Some(limit) = current.moves else {
            return;
        };
        *moves_in_period = moves_in_period.saturating_add(1);
        if *moves_in_period < limit {
            return;
        }
        *moves_in_period = 0;
        if let Some(next) = upcoming.pop_front() {
            self.remaining = Millis(self.remaining.0.saturating_add(next.time.0));
            *current = next;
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
    /// Returns [`ClockError::InvalidControl`] when a control has no periods,
    /// a period with more than zero moves after an open-ended period, zero
    /// moves or a period with neither time nor increment.
    pub fn start(
        white: TimeControl,
        black: TimeControl,
        turn: Color,
        now: Timestamp,
    ) -> Result<Self, ClockError> {
        validate_control(&white)?;
        validate_control(&black)?;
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

    /// Remaining times of both sides projected to `now`.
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
    /// adding increment and any next-period time.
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

fn validate_control(control: &TimeControl) -> Result<(), ClockError> {
    let TimeControl::Timed(periods) = control else {
        return Ok(());
    };
    if periods.is_empty() {
        return Err(ClockError::InvalidControl);
    }
    let last = periods.len().saturating_sub(1);
    for (index, period) in periods.iter().enumerate() {
        if period.time == Millis(0) && period.increment == Millis(0) {
            return Err(ClockError::InvalidControl);
        }
        if period.moves == Some(0) {
            return Err(ClockError::InvalidControl);
        }
        if index < last && period.moves.is_none() {
            return Err(ClockError::InvalidControl);
        }
    }
    Ok(())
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
