//! Results, ratings and openings of a player, counted from their games.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use kingfisher_domain::game_tree::Outcome;

use super::port::PlayerGame;

/// Openings shown for each colour.
const OPENINGS: usize = 6;

/// Results from the player's point of view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Won games.
    pub wins: u32,
    /// Drawn games.
    pub draws: u32,
    /// Lost games.
    pub losses: u32,
}

impl Tally {
    fn add(&mut self, game: &PlayerGame) {
        let count = match (game.outcome, game.white) {
            (Outcome::WhiteWins, true) | (Outcome::BlackWins, false) => &mut self.wins,
            (Outcome::WhiteWins, false) | (Outcome::BlackWins, true) => &mut self.losses,
            (Outcome::Draw, _) => &mut self.draws,
            (Outcome::Unknown, _) => return,
        };
        *count += 1;
    }

    /// Games with a known result.
    pub fn games(self) -> u32 {
        self.wins + self.draws + self.losses
    }

    /// Points per game between 0 and 1, or nothing without a result.
    pub fn score(self) -> Option<f64> {
        let points = f64::from(self.wins) + f64::from(self.draws) / 2.0;
        (self.games() > 0).then(|| points / f64::from(self.games()))
    }
}

/// A rating and when the player had it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RatingPoint {
    /// The day as `year * 10000 + month * 100 + day`.
    pub date: i32,
    /// The rating.
    pub rating: u16,
}

/// How often an opening was played and with what results.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpeningTally {
    /// The opening without its variation.
    pub name: &'static str,
    /// The results.
    pub tally: Tally,
    /// All its games, also those without a result.
    pub games: u32,
}

/// Everything the profile of a player shows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerSummary {
    /// All counted games, also those without a result.
    pub games: u32,
    /// Results with White.
    pub white: Tally,
    /// Results with Black.
    pub black: Tally,
    /// The highest rating of each day with a rated game, oldest first.
    pub ratings: Vec<RatingPoint>,
    /// The rating in the latest game with a date.
    pub last_rating: Option<RatingPoint>,
    /// The highest rating. Its date is zero when that is unknown.
    pub best_rating: Option<RatingPoint>,
    /// The most played openings with White.
    pub white_openings: Vec<OpeningTally>,
    /// The most played openings with Black.
    pub black_openings: Vec<OpeningTally>,
}

impl PlayerSummary {
    pub(super) fn count<'a>(games: impl Iterator<Item = &'a PlayerGame>) -> Self {
        let mut summary = Self::default();
        let mut ratings = BTreeMap::new();
        let mut openings = [BTreeMap::new(), BTreeMap::new()];
        let [white_openings, black_openings] = &mut openings;
        for game in games {
            summary.games += 1;
            let (tally, openings) = if game.white {
                (&mut summary.white, &mut *white_openings)
            } else {
                (&mut summary.black, &mut *black_openings)
            };
            tally.add(game);
            if let Some(name) = game.opening {
                let (count, tally): &mut (u32, Tally) = openings.entry(name).or_default();
                *count += 1;
                tally.add(game);
            }
            if let Some(rating) = game.rating {
                let date = game.date;
                summary.add_rating(RatingPoint { date, rating }, &mut ratings);
            }
        }
        let point = |(date, rating)| RatingPoint { date, rating };
        summary.ratings = ratings.into_iter().map(point).collect();
        summary.white_openings = most_played(white_openings);
        summary.black_openings = most_played(black_openings);
        summary
    }

    fn add_rating(&mut self, point: RatingPoint, days: &mut BTreeMap<i32, u16>) {
        if self
            .best_rating
            .is_none_or(|best| best.rating < point.rating)
        {
            self.best_rating = Some(point);
        }
        // Without a year the rating has no place in time.
        if point.date < 10_000 {
            return;
        }
        if self.last_rating.is_none_or(|last| last.date <= point.date) {
            self.last_rating = Some(point);
        }
        let highest = days.entry(point.date).or_insert(point.rating);
        *highest = point.rating.max(*highest);
    }

    /// Results with both colours.
    pub fn both(&self) -> Tally {
        Tally {
            wins: self.white.wins + self.black.wins,
            draws: self.white.draws + self.black.draws,
            losses: self.white.losses + self.black.losses,
        }
    }
}

fn most_played(openings: &BTreeMap<&'static str, (u32, Tally)>) -> Vec<OpeningTally> {
    let rows = openings.iter();
    let mut rows: Vec<_> = rows
        .map(|(name, (games, tally))| OpeningTally {
            name,
            tally: *tally,
            games: *games,
        })
        .collect();
    rows.sort_by_key(|row| Reverse(row.games));
    rows.truncate(OPENINGS);
    rows
}
