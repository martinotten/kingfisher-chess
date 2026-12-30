//! Building the engine search request from position, clocks and strength.

use std::time::Duration;

use kingfisher_domain::run_clock::{Millis, TimeControl, Timestamp};
use shakmaty::{Color, Position};

use crate::run_engine::{Clock, MultiPv, SearchLimit, SearchRequest};

use super::describe_setup::Strength;
use super::run_game::GameCore;

impl GameCore {
    pub(super) fn build_search_request(&self, side: Color, now: Timestamp) -> SearchRequest {
        SearchRequest {
            position: self.start.position().clone(),
            moves: self.moves.iter().map(|record| record.mv).collect(),
            multipv: MultiPv::default(),
            limit: self.search_limit(side, now),
        }
    }

    fn search_limit(&self, side: Color, now: Timestamp) -> SearchLimit {
        let player = match side {
            Color::White => &self.setup.white.player,
            Color::Black => &self.setup.black.player,
        };
        let strength = match player {
            super::describe_setup::SidePlayer::Engine(engine) => engine.strength,
            super::describe_setup::SidePlayer::Person => Strength::Depth(1),
        };
        match strength {
            Strength::TimeControl => SearchLimit::Clock(self.clock_limit(side, now)),
            Strength::Depth(depth) => SearchLimit::Depth(depth),
            Strength::Nodes(nodes) => SearchLimit::Nodes(nodes),
            Strength::MoveTime(millis) => SearchLimit::MoveTime(to_duration(millis)),
        }
    }

    fn clock_limit(&self, side: Color, now: Timestamp) -> Clock {
        let times = self.clock.remaining(self.effective_now(now));
        let (white_moves, black_moves) = self.move_counts_after_prefix();
        let (white_increment, white_moves_to_go) =
            active_period(&self.setup.white.clock, white_moves);
        let (black_increment, black_moves_to_go) =
            active_period(&self.setup.black.clock, black_moves);
        let moves_to_go = match side {
            Color::White => white_moves_to_go.or(black_moves_to_go),
            Color::Black => black_moves_to_go.or(white_moves_to_go),
        };
        Clock {
            white: times.white.map_or(Duration::ZERO, to_duration),
            black: times.black.map_or(Duration::ZERO, to_duration),
            white_increment: to_duration(white_increment),
            black_increment: to_duration(black_increment),
            moves_to_go,
        }
    }

    fn move_counts_after_prefix(&self) -> (u32, u32) {
        let mut turn = self.start.position().turn();
        let mut white = 0_u32;
        let mut black = 0_u32;
        for _ in self.moves.iter().skip(self.prefix_plies) {
            match turn {
                Color::White => white = white.saturating_add(1),
                Color::Black => black = black.saturating_add(1),
            }
            turn = !turn;
        }
        (white, black)
    }
}

fn to_duration(millis: Millis) -> Duration {
    Duration::from_millis(millis.0)
}

pub(super) fn active_period(control: &TimeControl, completed: u32) -> (Millis, Option<u32>) {
    let TimeControl::Timed(periods) = control else {
        return (Millis(0), None);
    };
    let mut remaining = completed;
    let mut last = Millis(0);
    for period in periods {
        last = period.increment;
        match period.moves {
            Some(limit) if remaining >= limit => remaining = remaining.saturating_sub(limit),
            Some(limit) => return (period.increment, Some(limit.saturating_sub(remaining))),
            None => return (period.increment, None),
        }
    }
    (last, None)
}
