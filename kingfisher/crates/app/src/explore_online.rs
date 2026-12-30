//! Lichess opening explorer use case with a bounded response cache.

mod build_urls;
mod error;
mod parse_position;
mod port;
mod store_cache;

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use shakmaty::Chess;

pub use build_urls::{EXPLORER_BASE_URL, lichess_endpoint, lichess_url, masters_url};
pub use error::{Endpoint, ExplorerError};
pub use parse_position::{ExplorerOpening, Position, PositionGame, PositionMove, PositionPlayer};
pub use port::{ExplorerHttp, ExplorerRequest, ExplorerToken};
pub use store_cache::{DEFAULT_CACHE_CAPACITY, DEFAULT_CACHE_TTL, ExplorerCache};

use crate::allow_network::RequestError;
use crate::run_jobs::Cancel;

/// Chess variant filter for Lichess games.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// Standard chess.
    Standard,
    /// Chess960.
    Chess960,
    /// Crazyhouse.
    Crazyhouse,
    /// Antichess.
    Antichess,
    /// Atomic chess.
    Atomic,
    /// Horde.
    Horde,
    /// King of the Hill.
    KingOfTheHill,
    /// Racing Kings.
    RacingKings,
    /// Three-check.
    ThreeCheck,
    /// Position from a FEN.
    FromPosition,
}

impl Variant {
    /// Returns the query parameter value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Standard => "standard",
            Self::Chess960 => "chess960",
            Self::Crazyhouse => "crazyhouse",
            Self::Antichess => "antichess",
            Self::Atomic => "atomic",
            Self::Horde => "horde",
            Self::KingOfTheHill => "kingOfTheHill",
            Self::RacingKings => "racingKings",
            Self::ThreeCheck => "threeCheck",
            Self::FromPosition => "fromPosition",
        }
    }
}

/// Time control speed filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
    /// Returns the query parameter value.
    pub fn as_str(self) -> &'static str {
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

/// Rating bucket filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rating {
    /// All ratings.
    R0,
    /// 1000 and above.
    R1000,
    /// 1200 and above.
    R1200,
    /// 1400 and above.
    R1400,
    /// 1600 and above.
    R1600,
    /// 1800 and above.
    R1800,
    /// 2000 and above.
    R2000,
    /// 2200 and above.
    R2200,
    /// 2500 and above.
    R2500,
}

impl Rating {
    /// Returns the query parameter number.
    pub fn value(self) -> u32 {
        match self {
            Self::R0 => 0,
            Self::R1000 => 1000,
            Self::R1200 => 1200,
            Self::R1400 => 1400,
            Self::R1600 => 1600,
            Self::R1800 => 1800,
            Self::R2000 => 2000,
            Self::R2200 => 2200,
            Self::R2500 => 2500,
        }
    }

    /// Converts a query parameter number back to a bucket.
    pub fn from_value(value: u32) -> Option<Self> {
        let rating = match value {
            0 => Self::R0,
            1000 => Self::R1000,
            1200 => Self::R1200,
            1400 => Self::R1400,
            1600 => Self::R1600,
            1800 => Self::R1800,
            2000 => Self::R2000,
            2200 => Self::R2200,
            2500 => Self::R2500,
            _ => return None,
        };
        Some(rating)
    }
}

/// Side the player played.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerColor {
    /// White.
    White,
    /// Black.
    Black,
}

impl PlayerColor {
    /// Returns the query parameter value.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::White => "white",
            Self::Black => "black",
        }
    }
}

/// A validated month used for explorer date filters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct YearMonth {
    year: u32,
    month: u8,
}

impl YearMonth {
    /// Creates a month between January 1 and December 9999.
    pub fn new(year: u32, month: u8) -> Result<Self, ExplorerError> {
        if !(1..=9999).contains(&year) {
            return Err(ExplorerError::InvalidOptions { field: "year" });
        }
        if !(1..=12).contains(&month) {
            return Err(ExplorerError::InvalidOptions { field: "month" });
        }
        Ok(Self { year, month })
    }

    /// Returns the year.
    pub fn year(self) -> u32 {
        self.year
    }

    /// Returns the month number from 1 to 12.
    pub fn month(self) -> u8 {
        self.month
    }

    pub(crate) fn month_text(self) -> String {
        format!("{:04}-{:02}", self.year, self.month)
    }

    pub(crate) fn year_text(self) -> String {
        format!("{:04}", self.year)
    }
}

/// Filters for Lichess games.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LichessOptions {
    /// Variant filter.
    pub variant: Option<Variant>,
    /// Speed filters.
    pub speeds: Option<Vec<GameSpeed>>,
    /// Rating filters.
    pub ratings: Option<Vec<Rating>>,
    /// Start month.
    pub since: Option<YearMonth>,
    /// End month.
    pub until: Option<YearMonth>,
    /// Number of moves.
    pub moves: Option<u64>,
    /// Number of top games.
    pub top_games: Option<u64>,
    /// Number of recent games.
    pub recent_games: Option<u64>,
    /// Player name.
    pub player: Option<String>,
    /// Side the player played.
    pub color: Option<PlayerColor>,
}

impl LichessOptions {
    /// Returns the filters the database panel starts with: main time controls,
    /// rating buckets and White.
    pub fn database_panel() -> Self {
        Self {
            variant: None,
            speeds: Some(vec![
                GameSpeed::Bullet,
                GameSpeed::Blitz,
                GameSpeed::Rapid,
                GameSpeed::Classical,
                GameSpeed::Correspondence,
            ]),
            ratings: Some(vec![
                Rating::R1000,
                Rating::R1200,
                Rating::R1400,
                Rating::R1600,
                Rating::R1800,
                Rating::R2000,
                Rating::R2200,
                Rating::R2500,
            ]),
            since: None,
            until: None,
            moves: None,
            top_games: None,
            recent_games: None,
            player: None,
            color: Some(PlayerColor::White),
        }
    }
}

/// Filters for master games.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MastersOptions {
    /// Start month; only its year is sent.
    pub since: Option<YearMonth>,
    /// End month; only its year is sent.
    pub until: Option<YearMonth>,
    /// Number of moves.
    pub moves: Option<u64>,
    /// Number of top games.
    pub top_games: Option<u64>,
}

/// Inputs shared by explorer requests.
#[derive(Clone, Copy, Debug)]
pub struct ExplorerContext<'a> {
    /// Position to query.
    pub position: &'a Chess,
    /// Optional Lichess token.
    pub token: Option<&'a ExplorerToken>,
    /// Monotonic time used for cache expiry.
    pub now: Duration,
}

/// Opening explorer flow with its response cache.
pub struct Explorer {
    source: Arc<dyn ExplorerHttp>,
    cache: ExplorerCache,
}

impl Explorer {
    /// Creates an explorer with the default cache.
    pub fn new(source: Arc<dyn ExplorerHttp>) -> Self {
        Self {
            source,
            cache: ExplorerCache::default(),
        }
    }

    /// Creates an explorer with a custom cache capacity and lifetime.
    pub fn with_cache(source: Arc<dyn ExplorerHttp>, capacity: usize, ttl: Duration) -> Self {
        Self {
            source,
            cache: ExplorerCache::new(capacity, ttl),
        }
    }

    /// Returns the response cache.
    pub fn cache_mut(&mut self) -> &mut ExplorerCache {
        &mut self.cache
    }

    /// Fetches Lichess games for a position.
    pub async fn lichess(
        &mut self,
        context: ExplorerContext<'_>,
        options: &LichessOptions,
        cancel: &Cancel,
    ) -> Result<Position, ExplorerError> {
        let call = FetchCall {
            endpoint: build_urls::lichess_endpoint(options),
            url: lichess_url(context.position, options),
            token: context.token.filter(|token| !token.is_empty()).cloned(),
            now: context.now,
            position: context.position,
        };
        self.fetch(call, cancel).await
    }

    /// Fetches master games for a position.
    pub async fn masters(
        &mut self,
        context: ExplorerContext<'_>,
        options: &MastersOptions,
        cancel: &Cancel,
    ) -> Result<Position, ExplorerError> {
        let call = FetchCall {
            endpoint: Endpoint::Masters,
            url: masters_url(context.position, options),
            token: context.token.filter(|token| !token.is_empty()).cloned(),
            now: context.now,
            position: context.position,
        };
        self.fetch(call, cancel).await
    }

    async fn fetch(
        &mut self,
        call: FetchCall<'_>,
        cancel: &Cancel,
    ) -> Result<Position, ExplorerError> {
        if cancel.is_cancelled() {
            return Err(RequestError::Cancelled.into());
        }
        if let Some(cached) = self.cache.get(&call.url, call.now) {
            return Ok(cached);
        }
        let request = ExplorerRequest {
            endpoint: call.endpoint,
            url: call.url.clone(),
            token: call.token,
        };
        let body = self.source.fetch(request, cancel.clone()).await?;
        let position = parse_position::parse_position(call.endpoint, &body, call.position)?;
        self.cache.insert(call.url, position.clone(), call.now);
        Ok(position)
    }
}

struct FetchCall<'a> {
    endpoint: Endpoint,
    url: String,
    token: Option<ExplorerToken>,
    now: Duration,
    position: &'a Chess,
}
