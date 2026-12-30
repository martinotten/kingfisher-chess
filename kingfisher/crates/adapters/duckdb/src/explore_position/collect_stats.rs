//! Accumulates explored-position statistics from confirmed games.

use std::collections::HashMap;

use kingfisher_app::explore_position::{MoveStats, PositionStats};
use kingfisher_domain::game_tree::Outcome;
use shakmaty::san::SanPlus;
use shakmaty::{Chess, Move};

#[derive(Default)]
pub(crate) struct Accumulator {
    total: u64,
    moves: HashMap<Move, MoveAccum>,
}

#[derive(Default)]
struct MoveAccum {
    games: u64,
    white_wins: u64,
    draws: u64,
    black_wins: u64,
    rating_sum: i64,
    rating_count: u64,
    last_year: Option<u16>,
}

pub(crate) struct GameOutcome {
    pub(crate) result: Outcome,
    pub(crate) white_rating: Option<i32>,
    pub(crate) black_rating: Option<i32>,
    pub(crate) date_key: i32,
    pub(crate) next_move: Option<Move>,
}

impl Accumulator {
    pub(crate) fn merge(&mut self, other: Self) {
        self.total = self.total.saturating_add(other.total);
        for (chess_move, other) in other.moves {
            let entry = self.moves.entry(chess_move).or_default();
            entry.games = entry.games.saturating_add(other.games);
            entry.white_wins = entry.white_wins.saturating_add(other.white_wins);
            entry.draws = entry.draws.saturating_add(other.draws);
            entry.black_wins = entry.black_wins.saturating_add(other.black_wins);
            entry.rating_sum = entry.rating_sum.saturating_add(other.rating_sum);
            entry.rating_count = entry.rating_count.saturating_add(other.rating_count);
            entry.last_year = match (entry.last_year, other.last_year) {
                (Some(left), Some(right)) => Some(left.max(right)),
                (left, right) => left.or(right),
            };
        }
    }

    pub(crate) fn record(&mut self, game: &GameOutcome) {
        self.total = self.total.saturating_add(1);
        let Some(next_move) = game.next_move else {
            return;
        };
        let entry = self.moves.entry(next_move).or_default();
        entry.games = entry.games.saturating_add(1);
        match game.result {
            Outcome::WhiteWins => entry.white_wins = entry.white_wins.saturating_add(1),
            Outcome::BlackWins => entry.black_wins = entry.black_wins.saturating_add(1),
            Outcome::Draw => entry.draws = entry.draws.saturating_add(1),
            Outcome::Unknown => {}
        }
        add_rating(entry, game.white_rating);
        add_rating(entry, game.black_rating);
        let year = game.date_key / 10_000;
        if (1..=9999).contains(&year) {
            let year = year as u16;
            entry.last_year = Some(entry.last_year.map_or(year, |old| old.max(year)));
        }
    }

    pub(crate) fn finish(self, reference: &Chess) -> PositionStats {
        let mut moves: Vec<MoveStats> = self
            .moves
            .into_iter()
            .map(|(chess_move, stats)| {
                let san = SanPlus::from_move(reference.clone(), chess_move).to_string();
                MoveStats {
                    chess_move,
                    san,
                    games: stats.games,
                    white_wins: stats.white_wins,
                    draws: stats.draws,
                    black_wins: stats.black_wins,
                    average_rating: average(stats.rating_sum, stats.rating_count),
                    last_year: stats.last_year,
                }
            })
            .collect();
        moves.sort_by(|left, right| {
            right
                .games
                .cmp(&left.games)
                .then_with(|| left.san.cmp(&right.san))
        });
        PositionStats {
            total: self.total,
            moves,
        }
    }
}

fn add_rating(entry: &mut MoveAccum, rating: Option<i32>) {
    if let Some(rating) = rating {
        entry.rating_sum = entry.rating_sum.saturating_add(i64::from(rating));
        entry.rating_count = entry.rating_count.saturating_add(1);
    }
}

fn average(sum: i64, count: u64) -> Option<f64> {
    if count == 0 {
        None
    } else {
        Some(sum as f64 / count as f64)
    }
}
