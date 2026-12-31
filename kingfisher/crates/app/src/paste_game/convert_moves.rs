//! Turning a Chess.com game into PGN.
//!
//! Chess.com writes every move as two characters: the squares it leaves and
//! reaches. A promotion replaces the second one by the new piece and the side
//! to which the pawn moves.

use kingfisher_domain::game_tree::Outcome;
use serde::Deserialize;
use serde_json::{Map, Value};
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Role, Square};

use super::error::PasteError;
use super::read_games;

/// The squares from a1 to h8, rank by rank.
const SQUARES: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789!?";
/// Three characters for each piece: towards the a-file, straight on, towards the h-file.
const PROMOTIONS: [(Role, &str); 4] = [
    (Role::Queen, "{~}"),
    (Role::Knight, "(^)"),
    (Role::Rook, "[_]"),
    (Role::Bishop, "@#$"),
];
/// The order in which PGN files name the most important tags.
const TAG_ORDER: [&str; 7] = ["Event", "Site", "Date", "Round", "White", "Black", "Result"];
const USUAL_START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

#[derive(Deserialize)]
struct Answer {
    game: Game,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Game {
    #[serde(default)]
    move_list: String,
    pgn_headers: Map<String, Value>,
}

/// The PGN of the game that Chess.com describes in `answer`.
pub(super) fn pgn_of_answer(answer: &[u8]) -> Result<String, PasteError> {
    let Answer { game } =
        serde_json::from_slice(answer).map_err(|_| PasteError::UnreadableAnswer)?;
    let tags = tags_of(game.pgn_headers);
    let mut pgn: String = tags
        .iter()
        .map(|(name, value)| format!("[{name} \"{}\"]\n", escaped(value)))
        .collect();
    let start = read_games(&pgn).into_iter().next();
    let mut position = start.map_or_else(Chess::default, |tree| tree.start().position().clone());
    pgn.push('\n');
    let codes: Vec<char> = game.move_list.chars().collect();
    for code in codes.chunks(2) {
        let san = play(&mut position, code).ok_or(PasteError::UnreadableAnswer)?;
        pgn.push_str(&san);
        pgn.push(' ');
    }
    let result = tags.iter().find(|(name, _)| name == "Result");
    let outcome = result.and_then(|(_, value)| Outcome::from_token(value));
    pgn.push_str(outcome.unwrap_or(Outcome::Unknown).as_str());
    Ok(pgn)
}

/// The tags worth keeping: Chess.com names the starting position even if it is the usual one.
fn tags_of(headers: Map<String, Value>) -> Vec<(String, String)> {
    let usual_start = headers.get("FEN").is_some_and(|fen| fen == USUAL_START);
    let mut tags: Vec<_> = headers
        .into_iter()
        .filter(|(name, _)| name != "initialSetup")
        .filter(|(name, _)| !usual_start || !["FEN", "SetUp"].contains(&name.as_str()))
        .filter_map(|(name, value)| Some((name, text_of(value)?)))
        .collect();
    let place = |name: &str| TAG_ORDER.iter().position(|known| *known == name);
    tags.sort_by_key(|(name, _)| place(name).unwrap_or(TAG_ORDER.len()));
    tags
}

fn text_of(value: Value) -> Option<String> {
    match value {
        // Apostrophes arrive with a backslash that belongs to the web page.
        Value::String(text) => Some(text.replace("\\'", "'")),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn escaped(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Plays the move written as `code` and names it.
fn play(position: &mut Chess, code: &[char]) -> Option<String> {
    let [from, to] = code else {
        return None;
    };
    let from = square(*from)?;
    let (to, promotion) = match square(*to) {
        Some(to) => (to, None),
        None => promoted(from, *to)?,
    };
    let uci = UciMove::Normal {
        from,
        to,
        promotion,
    };
    let chess_move = uci.to_move(position).ok()?;
    Some(SanPlus::from_move_and_play_unchecked(position, chess_move).to_string())
}

fn square(letter: char) -> Option<Square> {
    let index = SQUARES.find(letter)?;
    Square::ALL.get(index).copied()
}

fn promoted(from: Square, letter: char) -> Option<(Square, Option<Role>)> {
    let (role, side) = PROMOTIONS
        .iter()
        .find_map(|(role, sides)| Some((*role, sides.find(letter)?)))?;
    let forward = if from.rank() == shakmaty::Rank::Second {
        -8
    } else {
        8
    };
    let sideways = i32::try_from(side).ok()? - 1;
    Some((from.offset(forward + sideways)?, Some(role)))
}
