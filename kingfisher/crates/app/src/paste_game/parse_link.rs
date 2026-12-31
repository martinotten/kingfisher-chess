//! Recognising the addresses of games on Lichess and Chess.com.

use url::Url;

use super::error::PasteError;

/// Letters of a Lichess game, and of the same game as one player sees it.
const LICHESS_LENGTHS: [usize; 2] = [8, 12];
/// Parts of a Lichess address that name no game.
const LICHESS_WORDS: [&str; 5] = ["game", "export", "embed", "white", "black"];

/// A game that a server knows, named by letters and digits only.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GameLink {
    /// A game on Lichess.
    Lichess(String),
    /// A game on Chess.com.
    ChessCom {
        /// The number of the game.
        id: String,
        /// Whether it was played over days; such games are numbered separately.
        daily: bool,
    },
}

impl GameLink {
    /// Reads `text` as an address, or says that it is none.
    ///
    /// The scheme may be missing only in front of a known server, because other
    /// text can look like an address too.
    pub(super) fn read(text: &str) -> Option<Result<Self, PasteError>> {
        if text.contains(char::is_whitespace) {
            return None;
        }
        if let Some((scheme, _)) = text.split_once("://") {
            let web = ["http", "https"]
                .iter()
                .any(|web| scheme.eq_ignore_ascii_case(web));
            return web.then(|| Self::of_address(text).ok_or(PasteError::UnknownLink));
        }
        let address = format!("https://{text}");
        Server::of(&Url::parse(&address).ok()?)?;
        Some(Self::of_address(&address).ok_or(PasteError::UnknownLink))
    }

    fn of_address(address: &str) -> Option<Self> {
        let url = Url::parse(address).ok()?;
        let parts: Vec<&str> = url
            .path_segments()?
            .filter(|part| !part.is_empty())
            .collect();
        match Server::of(&url)? {
            Server::Lichess => lichess_game(&parts),
            Server::ChessCom => chess_com_game(&parts),
        }
    }
}

enum Server {
    Lichess,
    ChessCom,
}

impl Server {
    fn of(url: &Url) -> Option<Self> {
        let host = url.host_str()?;
        let is = |name: &str| {
            host.strip_suffix(name)
                .is_some_and(|front| front.is_empty() || front.ends_with('.'))
        };
        if is("lichess.org") {
            Some(Self::Lichess)
        } else if is("chess.com") {
            Some(Self::ChessCom)
        } else {
            None
        }
    }
}

fn lichess_game(parts: &[&str]) -> Option<GameLink> {
    let mut names = parts.iter().filter(|part| !LICHESS_WORDS.contains(part));
    let (Some(name), None) = (names.next(), names.next()) else {
        return None;
    };
    let is_game = LICHESS_LENGTHS.contains(&name.len())
        && name.chars().all(|letter| letter.is_ascii_alphanumeric());
    is_game.then(|| GameLink::Lichess(name.chars().take(8).collect()))
}

fn chess_com_game(parts: &[&str]) -> Option<GameLink> {
    let is_number = |part: &&&str| part.chars().all(|digit| digit.is_ascii_digit());
    let id = parts.iter().find(is_number)?;
    parts.contains(&"game").then(|| GameLink::ChessCom {
        id: (*id).to_owned(),
        daily: parts.contains(&"daily"),
    })
}
