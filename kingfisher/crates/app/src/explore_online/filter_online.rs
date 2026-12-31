//! Which online games count for the numbers of a position.

use serde::{Deserialize, Serialize};

use super::error::{ExplorerError, FilterField};

/// Time control of a game.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GameSpeed {
    /// Ultra bullet.
    UltraBullet,
    /// Bullet.
    Bullet,
    /// Blitz.
    Blitz,
    /// Rapid.
    Rapid,
    /// Classical.
    Classical,
    /// Correspondence.
    Correspondence,
}

impl GameSpeed {
    /// All speeds, the fastest first.
    pub const ALL: [Self; 6] = [
        Self::UltraBullet,
        Self::Bullet,
        Self::Blitz,
        Self::Rapid,
        Self::Classical,
        Self::Correspondence,
    ];

    pub(super) const fn query_value(self) -> &'static str {
        match self {
            Self::UltraBullet => "ultraBullet",
            Self::Bullet => "bullet",
            Self::Blitz => "blitz",
            Self::Rapid => "rapid",
            Self::Classical => "classical",
            Self::Correspondence => "correspondence",
        }
    }
}

/// A group of ratings, named by its lowest one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u16", into = "u16")]
pub struct Rating(u16);

impl Rating {
    /// All groups the server knows, the weakest first.
    pub const ALL: [Self; 9] = [
        Self(0),
        Self(1000),
        Self(1200),
        Self(1400),
        Self(1600),
        Self(1800),
        Self(2000),
        Self(2200),
        Self(2500),
    ];

    /// The lowest rating of the group.
    pub const fn lowest(self) -> u16 {
        self.0
    }
}

impl From<Rating> for u16 {
    fn from(rating: Rating) -> Self {
        rating.0
    }
}

impl TryFrom<u16> for Rating {
    type Error = &'static str;

    fn try_from(lowest: u16) -> Result<Self, Self::Error> {
        let known = Self::ALL.into_iter().find(|rating| rating.0 == lowest);
        known.ok_or("not a rating group")
    }
}

/// Side the named player had.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlayerColor {
    /// White.
    #[default]
    White,
    /// Black.
    Black,
}

/// Which games count. Speeds, ratings and the player apply only to games on Lichess.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OnlineFilter {
    /// Time controls that count; never empty.
    pub speeds: Vec<GameSpeed>,
    /// Rating groups that count; never empty.
    pub ratings: Vec<Rating>,
    /// First year.
    pub from_year: Option<u16>,
    /// Last year.
    pub to_year: Option<u16>,
    /// Lichess name of a player; empty for everyone.
    pub player: String,
    /// The side the player had.
    pub color: PlayerColor,
}

impl Default for OnlineFilter {
    /// Everything but the least serious games.
    fn default() -> Self {
        Self {
            speeds: GameSpeed::ALL[1..].to_vec(),
            ratings: Rating::ALL[1..].to_vec(),
            from_year: None,
            to_year: None,
            player: String::new(),
            color: PlayerColor::White,
        }
    }
}

impl OnlineFilter {
    /// Adds or removes a speed; the last one stays, because no speed means no games.
    pub fn toggle_speed(&mut self, speed: GameSpeed) {
        toggle(&mut self.speeds, speed, &GameSpeed::ALL);
    }

    /// Adds or removes a rating group; the last one stays.
    pub fn toggle_rating(&mut self, rating: Rating) {
        toggle(&mut self.ratings, rating, &Rating::ALL);
    }

    /// Checks what the user typed.
    ///
    /// # Errors
    ///
    /// Names the field that cannot be used.
    pub fn check(&self) -> Result<(), ExplorerError> {
        let letters = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        if self.player.len() > 30 || !self.player.chars().all(letters) {
            return Err(ExplorerError::InvalidFilter(FilterField::Player));
        }
        let year = |year: Option<u16>| year.is_none_or(|year| (1000..=9999).contains(&year));
        let ordered = self
            .from_year
            .zip(self.to_year)
            .is_none_or(|(from, to)| from <= to);
        if !year(self.from_year) || !year(self.to_year) || !ordered {
            return Err(ExplorerError::InvalidFilter(FilterField::Years));
        }
        Ok(())
    }
}

/// Keeps the order of `all`, so that equal choices are equal filters.
fn toggle<T: Copy + PartialEq>(chosen: &mut Vec<T>, item: T, all: &[T]) {
    if chosen == &[item] {
        return;
    }
    let had = chosen.contains(&item);
    let keep = |other: &T| {
        if *other == item {
            !had
        } else {
            chosen.contains(other)
        }
    };
    let next = all.iter().copied().filter(keep).collect();
    *chosen = next;
}
