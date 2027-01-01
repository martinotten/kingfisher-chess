//! Reading the entries of the rating list.

use serde::Deserialize;

use super::error::FideError;
use crate::filter_games::normalize_search_text;

/// One entry of the rating list.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct FidePlayer {
    /// Number of the player at FIDE.
    pub id: u32,
    /// Family name, comma, first name.
    pub name: String,
    /// Title such as GM.
    pub title: Option<String>,
    /// Three letters of the federation.
    pub federation: Option<String>,
    /// Year of birth.
    pub year: Option<u16>,
    /// Classical rating.
    pub standard: Option<u16>,
    /// Rapid rating.
    pub rapid: Option<u16>,
    /// Blitz rating.
    pub blitz: Option<u16>,
    /// Whether the player has not played rated games for a long time.
    #[serde(default)]
    pub inactive: bool,
}

impl FidePlayer {
    /// The page of the player at FIDE.
    pub fn page(&self) -> String {
        format!("https://ratings.fide.com/profile/{}", self.id)
    }
}

/// Keeps the players called like the asked `name`. When there are none, a first name may be spelled
/// differently: `Kasparov, Gary` is `Kasparov, Garry` in the list.
pub(super) fn keep_named(players: Vec<FidePlayer>, name: &[String]) -> Vec<FidePlayer> {
    let (named, others): (Vec<_>, Vec<_>) = players
        .into_iter()
        .partition(|player| has_name(player, name));
    if !named.is_empty() {
        return named;
    }
    let similar = others.into_iter().filter(|it| has_similar_name(it, name));
    similar.collect()
}

/// Whether every word of `name` begins a word of the player's name, so that `Carlsen,M` fits
/// `Carlsen, Magnus` and the order does not matter.
fn has_name(player: &FidePlayer, name: &[String]) -> bool {
    let own = words(&player.name);
    let begins = |word: &String| own.iter().any(|it| it.starts_with(word));
    name.iter().all(begins)
}

/// Whether one word is the same and the others at least begin with the same two letters.
fn has_similar_name(player: &FidePlayer, name: &[String]) -> bool {
    let own = words(&player.name);
    let start = |word: &String| word.chars().take(2).collect::<String>();
    let alike = |word: &String| own.iter().any(|it| start(it) == start(word));
    name.iter().any(|word| own.contains(word)) && name.iter().all(alike)
}

/// The words of a name in lower case and without accents.
pub(super) fn words(name: &str) -> Vec<String> {
    let name = normalize_search_text(name);
    let parts = name.split(|letter: char| !letter.is_alphanumeric());
    let parts = parts.filter(|part| !part.is_empty());
    parts.map(str::to_owned).collect()
}

pub(super) fn parse_players(body: &[u8]) -> Result<Vec<FidePlayer>, FideError> {
    serde_json::from_slice(body).map_err(|error| FideError::InvalidResponse {
        message: error.to_string(),
    })
}
