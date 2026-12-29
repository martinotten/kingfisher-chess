//! Chess clock behaviour, late moves and takebacks.

use kingfisher_domain::run_clock::{
    ChessClock, ClockError, ClockTimes, Millis, TimeControl, Timestamp,
};
use proptest::prelude::*;
use shakmaty::Color;

fn at(value: u64) -> Timestamp {
    Timestamp(value)
}

fn ms(value: u64) -> Millis {
    Millis(value)
}

fn increment(initial: u64, increment: u64) -> TimeControl {
    TimeControl::Increment {
        initial: ms(initial),
        increment: ms(increment),
    }
}

#[test]
fn unlimited_clock_has_no_remaining_time_or_flag() {
    let mut clock = ChessClock::start(
        TimeControl::Unlimited,
        TimeControl::Unlimited,
        Color::White,
        at(0),
    )
    .unwrap();
    assert_eq!(
        clock.remaining(at(5_000)),
        ClockTimes {
            white: None,
            black: None,
        }
    );
    assert_eq!(clock.flag_at(), None);
    assert_eq!(clock.flagged(at(5_000)), None);
    clock.press(Color::White, at(5_000)).unwrap();
    assert_eq!(clock.turn(), Color::Black);
    assert_eq!(clock.remaining_for(Color::White, at(9_000)), None);
    assert_eq!(clock.remaining_for(Color::Black, at(9_000)), None);
    clock.take_back(1, at(6_000)).unwrap();
    assert_eq!(clock.turn(), Color::White);
}

#[test]
fn sudden_death_charges_the_mover_without_increment() {
    let mut clock = ChessClock::start(
        TimeControl::SuddenDeath { initial: ms(5_000) },
        TimeControl::SuddenDeath { initial: ms(5_000) },
        Color::White,
        at(0),
    )
    .unwrap();
    assert_eq!(clock.flag_at(), Some(at(5_000)));
    clock.press(Color::White, at(1_500)).unwrap();
    assert_eq!(clock.turn(), Color::Black);
    assert_eq!(
        clock.remaining_for(Color::White, at(2_000)),
        Some(ms(3_500))
    );
    assert_eq!(
        clock.remaining_for(Color::Black, at(2_000)),
        Some(ms(4_500))
    );
    assert_eq!(clock.flag_at(), Some(at(6_500)));
}

#[test]
fn increment_is_added_after_a_press_and_sides_can_differ() {
    let mut clock = ChessClock::start(
        increment(60_000, 100),
        increment(30_000, 50),
        Color::White,
        at(0),
    )
    .unwrap();
    assert_eq!(
        clock.remaining(at(1_000)),
        ClockTimes {
            white: Some(ms(59_000)),
            black: Some(ms(30_000)),
        }
    );
    clock.press(Color::White, at(1_000)).unwrap();
    assert_eq!(
        clock.remaining_for(Color::White, at(1_000)),
        Some(ms(59_100))
    );
    assert_eq!(clock.flag_at(), Some(at(31_000)));
    clock.press(Color::Black, at(2_000)).unwrap();
    assert_eq!(
        clock.remaining_for(Color::White, at(2_000)),
        Some(ms(59_100))
    );
    assert_eq!(
        clock.remaining_for(Color::Black, at(2_000)),
        Some(ms(29_050))
    );
}

#[test]
fn flag_falls_at_the_exact_deadline_and_late_presses_lose() {
    let mut clock = ChessClock::start(
        TimeControl::SuddenDeath { initial: ms(1_000) },
        TimeControl::SuddenDeath { initial: ms(1_000) },
        Color::White,
        at(0),
    )
    .unwrap();
    assert_eq!(clock.flagged(at(999)), None);
    assert_eq!(clock.flagged(at(1_000)), Some(Color::White));
    assert_eq!(
        clock.press(Color::White, at(1_000)),
        Err(ClockError::TimeExpired {
            loser: Color::White
        })
    );
    assert_eq!(clock.turn(), Color::White);
    assert_eq!(clock.remaining_for(Color::White, at(1_000)), Some(ms(0)));
    assert_eq!(
        clock.press(Color::White, at(1_001)),
        Err(ClockError::TimeExpired {
            loser: Color::White
        })
    );
    assert_eq!(
        clock.take_back(1, at(2_000)),
        Err(ClockError::NothingToTakeBack)
    );
    clock.press(Color::White, at(999)).unwrap();
    assert_eq!(
        clock.press(Color::Black, at(1_999)),
        Err(ClockError::TimeExpired {
            loser: Color::Black
        })
    );
}

#[test]
fn a_move_exactly_at_the_end_loses_on_time_even_with_increment() {
    let mut clock = ChessClock::start(
        increment(500, 10_000),
        increment(500, 10_000),
        Color::White,
        at(0),
    )
    .unwrap();
    assert_eq!(
        clock.press(Color::White, at(500)),
        Err(ClockError::TimeExpired {
            loser: Color::White
        })
    );
    assert_eq!(clock.remaining_for(Color::White, at(500)), Some(ms(0)));
    assert_eq!(
        clock.press(Color::White, at(499)).map(|()| {
            assert_eq!(clock.remaining_for(Color::White, at(499)), Some(ms(10_001)));
        }),
        Ok(())
    );
}

#[test]
fn wrong_side_is_rejected_without_changing_the_clock() {
    let mut clock = ChessClock::start(
        increment(5_000, 100),
        increment(5_000, 100),
        Color::White,
        at(0),
    )
    .unwrap();
    assert_eq!(
        clock.press(Color::Black, at(100)),
        Err(ClockError::NotThisSidesTurn {
            expected: Color::White,
            attempted: Color::Black,
        })
    );
    assert_eq!(clock.turn(), Color::White);
    assert_eq!(clock.remaining_for(Color::White, at(100)), Some(ms(4_900)));
    assert_eq!(
        ClockError::NotThisSidesTurn {
            expected: Color::White,
            attempted: Color::Black,
        }
        .to_string(),
        "it is not White's turn"
    );
    assert_eq!(
        ClockError::TimeExpired {
            loser: Color::White
        }
        .to_string(),
        "White lost on time"
    );
    assert_eq!(
        ClockError::InvalidControl.to_string(),
        "invalid time control"
    );
    assert_eq!(
        ClockError::NothingToTakeBack.to_string(),
        "no move to take back"
    );
}

#[test]
fn moves_per_period_resets_after_each_players_period() {
    let control = TimeControl::MovesPerPeriod {
        moves: 2,
        initial: ms(10_000),
        increment: ms(1_000),
    };
    let mut clock = ChessClock::start(
        control,
        TimeControl::SuddenDeath {
            initial: ms(60_000),
        },
        Color::White,
        at(0),
    )
    .unwrap();
    clock.press(Color::White, at(0)).unwrap();
    assert_eq!(clock.remaining_for(Color::White, at(0)), Some(ms(11_000)));
    clock.press(Color::Black, at(1_000)).unwrap();
    clock.press(Color::White, at(2_000)).unwrap();
    assert_eq!(
        clock.remaining_for(Color::White, at(2_000)),
        Some(ms(10_000))
    );
    clock.press(Color::Black, at(2_000)).unwrap();
    clock.press(Color::White, at(4_000)).unwrap();
    assert_eq!(
        clock.remaining_for(Color::White, at(4_000)),
        Some(ms(9_000))
    );
}

#[test]
fn one_move_period_resets_on_every_press_and_zero_moves_is_invalid() {
    let control = TimeControl::MovesPerPeriod {
        moves: 1,
        initial: ms(10_000),
        increment: ms(1_000),
    };
    let mut clock = ChessClock::start(control, control, Color::White, at(0)).unwrap();
    clock.press(Color::White, at(2_000)).unwrap();
    assert_eq!(
        clock.remaining_for(Color::White, at(2_000)),
        Some(ms(10_000))
    );
    assert_eq!(
        ChessClock::start(
            TimeControl::MovesPerPeriod {
                moves: 0,
                initial: ms(10),
                increment: ms(0),
            },
            TimeControl::Unlimited,
            Color::White,
            at(0),
        ),
        Err(ClockError::InvalidControl)
    );
    assert_eq!(
        ChessClock::start(
            TimeControl::Unlimited,
            TimeControl::MovesPerPeriod {
                moves: 0,
                initial: ms(10),
                increment: ms(0),
            },
            Color::White,
            at(0),
        ),
        Err(ClockError::InvalidControl)
    );
}

#[test]
fn mixed_unlimited_and_timed_sides_track_only_the_timed_clock() {
    let mut clock = ChessClock::start(
        TimeControl::Unlimited,
        TimeControl::SuddenDeath { initial: ms(1_000) },
        Color::White,
        at(0),
    )
    .unwrap();
    assert_eq!(clock.flag_at(), None);
    clock.press(Color::White, at(50_000)).unwrap();
    assert_eq!(clock.flag_at(), Some(at(51_000)));
    assert_eq!(clock.remaining_for(Color::White, at(50_500)), None);
    assert_eq!(clock.remaining_for(Color::Black, at(50_500)), Some(ms(500)));
    assert_eq!(clock.flagged(at(51_000)), Some(Color::Black));
    assert_eq!(
        clock.press(Color::Black, at(51_000)),
        Err(ClockError::TimeExpired {
            loser: Color::Black
        })
    );
}

#[test]
fn takeback_restores_times_and_turn_from_the_last_recorded_move() {
    let mut clock = ChessClock::start(
        increment(600_000, 0),
        increment(600_000, 0),
        Color::White,
        at(0),
    )
    .unwrap();
    clock.press(Color::White, at(1_000)).unwrap();
    clock.press(Color::Black, at(3_000)).unwrap();
    assert_eq!(
        clock.remaining_for(Color::White, at(4_000)),
        Some(ms(598_000))
    );
    assert_eq!(
        clock.remaining_for(Color::Black, at(4_000)),
        Some(ms(598_000))
    );
    clock.take_back(1, at(5_000)).unwrap();
    assert_eq!(clock.turn(), Color::Black);
    assert_eq!(
        clock.remaining_for(Color::White, at(5_000)),
        Some(ms(599_000))
    );
    assert_eq!(
        clock.remaining_for(Color::Black, at(5_000)),
        Some(ms(600_000))
    );
}

#[test]
fn takeback_all_moves_restores_initial_times_and_turn() {
    let mut clock = ChessClock::start(
        increment(600_000, 0),
        increment(600_000, 0),
        Color::White,
        at(0),
    )
    .unwrap();
    clock.press(Color::White, at(1_000)).unwrap();
    clock.press(Color::Black, at(3_000)).unwrap();
    clock.take_back(2, at(7_000)).unwrap();
    assert_eq!(clock.turn(), Color::White);
    assert_eq!(
        clock.remaining_for(Color::White, at(7_000)),
        Some(ms(600_000))
    );
    assert_eq!(
        clock.remaining_for(Color::Black, at(7_000)),
        Some(ms(600_000))
    );
    assert_eq!(
        clock.remaining_for(Color::Black, at(8_000)),
        Some(ms(600_000))
    );
    clock.take_back(0, at(9_000)).unwrap();
    assert_eq!(
        clock.take_back(1, at(9_000)),
        Err(ClockError::NothingToTakeBack)
    );
}

#[test]
fn takeback_rejects_more_moves_than_recorded_without_changing_state() {
    let mut clock = ChessClock::start(
        increment(5_000, 0),
        increment(5_000, 0),
        Color::White,
        at(0),
    )
    .unwrap();
    clock.press(Color::White, at(1_000)).unwrap();
    assert_eq!(
        clock.take_back(2, at(2_000)),
        Err(ClockError::NothingToTakeBack)
    );
    assert_eq!(clock.turn(), Color::Black);
    assert_eq!(
        clock.remaining_for(Color::White, at(2_000)),
        Some(ms(4_000))
    );
}

#[test]
fn takeback_restores_a_moves_per_period_counter() {
    let control = TimeControl::MovesPerPeriod {
        moves: 2,
        initial: ms(10_000),
        increment: ms(1_000),
    };
    let mut clock = ChessClock::start(control, control, Color::White, at(0)).unwrap();
    clock.press(Color::White, at(1_000)).unwrap();
    clock.press(Color::Black, at(2_000)).unwrap();
    clock.press(Color::White, at(3_000)).unwrap();
    assert_eq!(
        clock.remaining_for(Color::White, at(3_000)),
        Some(ms(10_000))
    );
    clock.take_back(1, at(4_000)).unwrap();
    assert_eq!(clock.turn(), Color::White);
    clock.press(Color::White, at(4_000)).unwrap();
    assert_eq!(
        clock.remaining_for(Color::White, at(4_000)),
        Some(ms(10_000))
    );
}

proptest! {
    #[test]
    fn clock_times_never_go_negative_and_sum_before_a_press(
        initial in 0u64..1_000_000,
        elapsed in 0u64..1_000_000,
    ) {
        let elapsed = elapsed.min(initial);
        let clock = ChessClock::start(
            TimeControl::SuddenDeath { initial: ms(initial) },
            TimeControl::SuddenDeath { initial: ms(initial) },
            Color::White,
            at(10_000),
        ).unwrap();
        let times = clock.remaining(at(10_000 + elapsed));
        prop_assert_eq!(times.white, Some(ms(initial - elapsed)));
        prop_assert_eq!(times.black, Some(ms(initial)));
        prop_assert_eq!(
            times.white.unwrap().0 + times.black.unwrap().0,
            2 * initial - elapsed
        );
    }

    #[test]
    fn late_press_always_loses_on_time(
        initial in 0u64..1_000_000,
        extra in 0u64..1_000_000,
    ) {
        let mut clock = ChessClock::start(
            increment(initial, 5_000),
            increment(initial, 5_000),
            Color::White,
            at(0),
        ).unwrap();
        let arrival = initial.saturating_add(extra);
        prop_assert_eq!(
            clock.press(Color::White, at(arrival)),
            Err(ClockError::TimeExpired { loser: Color::White })
        );
        prop_assert_eq!(clock.turn(), Color::White);
        prop_assert_eq!(clock.remaining_for(Color::White, at(arrival)), Some(ms(0)));
    }

    #[test]
    fn remaining_time_is_monotonic_as_time_advances(
        initial in 1u64..1_000_000,
        increment_by in 0u64..100_000,
        first in 0u64..1_000_000,
        second in 0u64..1_000_000,
    ) {
        let mut clock = ChessClock::start(
            increment(initial, increment_by),
            increment(initial, increment_by),
            Color::White,
            at(0),
        ).unwrap();
        let early = first.min(initial - 1);
        clock.press(Color::White, at(early)).unwrap();
        let a = second.min(100_000);
        let b = a.saturating_add(10);
        let white_a = clock.remaining_for(Color::White, at(a));
        let white_b = clock.remaining_for(Color::White, at(b));
        let black_a = clock.remaining_for(Color::Black, at(a));
        let black_b = clock.remaining_for(Color::Black, at(b));
        prop_assert!(white_a >= white_b);
        prop_assert!(black_a >= black_b);
    }
}
