//! ECO code and name for chess positions, plus opening-name search.

use std::collections::HashMap;
use std::sync::OnceLock;

use shakmaty::fen::Fen;
use shakmaty::san::San;
use shakmaty::{Chess, EnPassantMode, Move, Position, Setup};

const ECO_DATA: [&str; 5] = [
    include_str!("name_opening/data/a.tsv"),
    include_str!("name_opening/data/b.tsv"),
    include_str!("name_opening/data/c.tsv"),
    include_str!("name_opening/data/d.tsv"),
    include_str!("name_opening/data/e.tsv"),
];
const FRC_DATA: &str = include_str!("name_opening/data/frc.tsv");

const EXTRA_ECO: &str = "Extra";
const FRC_ECO: &str = "FRC";
const SEARCH_THRESHOLD: f64 = 0.8;
const SEARCH_LIMIT: usize = 15;

/// The ECO code and name matching a known opening position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpeningName {
    /// ECO classification code, or an extra marker for synthetic positions.
    pub eco: &'static str,
    /// Opening name.
    pub name: &'static str,
}

/// A fuzzy name-search result with the position to load when chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpeningSuggestion {
    /// Opening name.
    pub name: String,
    /// FEN of the opening position.
    pub fen: String,
}

struct Record {
    eco: &'static str,
    name: &'static str,
    setup: Setup,
    fen: String,
    moves: Vec<Move>,
}

#[derive(Default)]
struct Table {
    records: Vec<Record>,
    by_position: HashMap<Setup, usize>,
    by_name: HashMap<&'static str, usize>,
}

static TABLE: OnceLock<Table> = OnceLock::new();

fn table() -> &'static Table {
    TABLE.get_or_init(build_table)
}

/// Finds the opening for a position, including transpositions.
pub fn find_opening(position: &Chess) -> Option<OpeningName> {
    find_opening_for_setup(&position.to_setup(EnPassantMode::Legal))
}

/// Finds the opening for a raw setup, including synthetic positions.
pub fn find_opening_for_setup(setup: &Setup) -> Option<OpeningName> {
    let index = *table().by_position.get(setup)?;
    let record = table().records.get(index)?;
    Some(OpeningName {
        eco: record.eco,
        name: record.name,
    })
}

/// Returns the opening of the last position along a game that is known.
pub fn last_named(positions: &[Chess]) -> Option<OpeningName> {
    positions.iter().rev().find_map(find_opening)
}

/// Returns the opening line for an exact opening name.
pub fn opening_line(name: &str) -> Option<Vec<Move>> {
    let table = table();
    let index = *table.by_name.get(name)?;
    let record = table.records.get(index)?;
    (!record.moves.is_empty()).then(|| record.moves.clone())
}

/// Finds opening names similar to `query`, best match first.
pub fn search_by_name(query: &str) -> Vec<OpeningSuggestion> {
    let query = query.to_lowercase();
    let mut scored: Vec<(&Record, f64)> = table()
        .records
        .iter()
        .filter_map(|record| {
            let score = similarity(&query, &record.name.to_lowercase());
            passes_threshold(score).then_some((record, score))
        })
        .collect();
    scored.sort_by(|left, right| right.1.total_cmp(&left.1));
    scored
        .into_iter()
        .take(SEARCH_LIMIT)
        .map(|(record, _)| OpeningSuggestion {
            name: record.name.to_owned(),
            fen: record.fen.clone(),
        })
        .collect()
}

fn similarity(left: &str, right: &str) -> f64 {
    sorensen_dice(left, right).max(jaro_winkler(left, right))
}

fn passes_threshold(score: f64) -> bool {
    score > SEARCH_THRESHOLD
}

fn build_table() -> Table {
    let mut table = Table::default();
    push_record(
        &mut table,
        Record {
            eco: EXTRA_ECO,
            name: "Starting Position",
            setup: Setup::default(),
            fen: default_fen(),
            moves: Vec::new(),
        },
    );
    push_record(
        &mut table,
        Record {
            eco: EXTRA_ECO,
            name: "Empty Board",
            setup: Setup::empty(),
            fen: empty_fen(),
            moves: Vec::new(),
        },
    );
    for data in ECO_DATA {
        for line in data.lines().skip(1) {
            if let Some(record) = parse_eco_row(line) {
                push_record(&mut table, record);
            }
        }
    }
    for line in FRC_DATA.lines().skip(1) {
        if let Some(record) = parse_frc_row(line) {
            push_record(&mut table, record);
        }
    }
    table
}

fn default_fen() -> String {
    Fen::try_from_setup(Setup::default())
        .map(|fen| fen.to_string())
        .unwrap_or_default()
}

fn empty_fen() -> String {
    Fen::try_from_setup(Setup::empty())
        .map(|fen| fen.to_string())
        .unwrap_or_default()
}

fn push_record(table: &mut Table, record: Record) {
    let index = table.records.len();
    table
        .by_position
        .entry(record.setup.clone())
        .or_insert(index);
    table.by_name.entry(record.name).or_insert(index);
    table.records.push(record);
}

fn parse_eco_row(line: &'static str) -> Option<Record> {
    let mut parts = line.splitn(3, '\t');
    let eco = parts.next()?;
    let name = parts.next()?;
    let pgn = parts.next()?;
    let (position, moves) = replay_pgn(pgn)?;
    let setup = position.to_setup(EnPassantMode::Legal);
    let fen = Fen::try_from_setup(setup.clone()).ok()?.to_string();
    Some(Record {
        eco,
        name,
        setup,
        fen,
        moves,
    })
}

fn parse_frc_row(line: &'static str) -> Option<Record> {
    let mut parts = line.splitn(2, '\t');
    let name = parts.next()?;
    let parsed: Fen = parts.next()?.parse().ok()?;
    let setup = parsed.into_setup();
    let fen = Fen::try_from_setup(setup.clone()).ok()?.to_string();
    Some(Record {
        eco: FRC_ECO,
        name,
        setup,
        fen,
        moves: Vec::new(),
    })
}

fn replay_pgn(pgn: &str) -> Option<(Chess, Vec<Move>)> {
    let mut position = Chess::default();
    let mut moves = Vec::new();
    for token in pgn.split_whitespace() {
        if is_move_number(token) {
            continue;
        }
        let san: San = token.parse().ok()?;
        let chosen = san.to_move(&position).ok()?;
        position.play_unchecked(chosen);
        moves.push(chosen);
    }
    Some((position, moves))
}

fn is_move_number(token: &str) -> bool {
    token
        .chars()
        .all(|character| character.is_ascii_digit() || character == '.')
}

fn jaro_winkler(left: &str, right: &str) -> f64 {
    let similarity = jaro(left, right);
    if similarity <= 0.7 {
        return similarity;
    }
    let prefix = left
        .chars()
        .zip(right.chars())
        .take(4)
        .take_while(|(a, b)| a == b)
        .count();
    similarity + 0.1 * prefix as f64 * (1.0 - similarity)
}

fn jaro(left: &str, right: &str) -> f64 {
    let left: Vec<char> = left.chars().collect();
    let right: Vec<char> = right.chars().collect();
    if left.is_empty() && right.is_empty() {
        return 1.0;
    }
    let range = left.len().max(right.len()) / 2;
    let range = range.saturating_sub(1);
    let mut flags = MatchFlags {
        left: vec![false; left.len()],
        right: vec![false; right.len()],
    };
    let matches = match_chars(&left, &right, range, &mut flags);
    if matches == 0 {
        return 0.0;
    }
    let transpositions = transpositions(&left, &right, &flags) / 2;
    ((matches as f64 / left.len() as f64)
        + (matches as f64 / right.len() as f64)
        + ((matches - transpositions) as f64 / matches as f64))
        / 3.0
}

struct MatchFlags {
    left: Vec<bool>,
    right: Vec<bool>,
}

fn match_chars(left: &[char], right: &[char], range: usize, flags: &mut MatchFlags) -> usize {
    let mut matches = 0;
    for (index, character) in left.iter().enumerate() {
        let lower = index.saturating_sub(range);
        let upper = right
            .len()
            .min(index.saturating_add(range).saturating_add(1));
        let found = right
            .iter()
            .zip(flags.right.iter())
            .enumerate()
            .skip(lower)
            .take(upper.saturating_sub(lower))
            .find(|(_, (other, used))| *other == character && !**used)
            .map(|(found_index, _)| found_index);
        if let Some(right_index) = found
            && let Some(used) = flags.right.get_mut(right_index)
            && let Some(left_used) = flags.left.get_mut(index)
        {
            *used = true;
            *left_used = true;
            matches += 1;
        }
    }
    matches
}

fn transpositions(left: &[char], right: &[char], flags: &MatchFlags) -> usize {
    let mut right_matches = right
        .iter()
        .zip(&flags.right)
        .filter_map(|(character, used)| used.then_some(character));
    let mut count = 0;
    for (character, used) in left.iter().zip(&flags.left) {
        if *used
            && let Some(other) = right_matches.next()
            && character != other
        {
            count += 1;
        }
    }
    count
}

fn sorensen_dice(left: &str, right: &str) -> f64 {
    let left: String = left
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    let right: String = right
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    if left == right {
        return 1.0;
    }
    if left.len() < 2 || right.len() < 2 {
        return 0.0;
    }
    let mut counts: HashMap<(char, char), usize> = HashMap::new();
    for bigram in left.chars().zip(left.chars().skip(1)) {
        *counts.entry(bigram).or_insert(0) += 1;
    }
    let mut intersection = 0;
    for bigram in right.chars().zip(right.chars().skip(1)) {
        if let Some(count) = counts.get_mut(&bigram)
            && *count > 0
        {
            *count -= 1;
            intersection += 1;
        }
    }
    (2 * intersection) as f64 / (left.len() + right.len() - 2) as f64
}

#[cfg(test)]
mod tests {
    use shakmaty::{CastlingMode, fen::Fen, san::San};

    use super::*;

    fn position(moves: &[&str]) -> Chess {
        let mut position = Chess::default();
        for text in moves {
            let san: San = text.parse().unwrap();
            let chosen = san.to_move(&position).unwrap();
            position.play_unchecked(chosen);
        }
        position
    }

    fn assert_eco_rows() -> usize {
        let mut rows = 0;
        for data in ECO_DATA {
            assert!(data.starts_with("eco\tname\tpgn\n"));
            for line in data.lines().skip(1) {
                let record = parse_eco_row(line).unwrap_or_else(|| panic!("{line}"));
                assert!(!record.moves.is_empty());
                assert!(!record.fen.is_empty());
                rows += 1;
            }
        }
        rows
    }

    fn assert_frc_rows() -> usize {
        let mut rows = 0;
        for line in FRC_DATA.lines().skip(1) {
            let record = parse_frc_row(line).unwrap_or_else(|| panic!("{line}"));
            assert_eq!(record.eco, FRC_ECO);
            assert!(!record.fen.is_empty());
            let fen: Fen = record.fen.parse().unwrap();
            assert!(fen.into_position::<Chess>(CastlingMode::Chess960).is_ok());
            rows += 1;
        }
        rows
    }

    #[test]
    fn every_tsv_row_replays_legally_and_is_loaded_once() {
        let rows = assert_eco_rows();
        assert_eq!(rows, 3641);
        let frc_rows = assert_frc_rows();
        assert_eq!(frc_rows, 960);
        assert_eq!(table().records.len(), 2 + rows + frc_rows);
        assert!(std::ptr::eq(super::table(), super::table()));
    }

    #[test]
    fn lookup_uses_position_and_reports_eco_and_name() {
        let bongcloud = position(&["e4", "e5", "Ke2"]);
        assert_eq!(
            find_opening(&bongcloud),
            Some(OpeningName {
                eco: "C20",
                name: "Bongcloud Attack",
            })
        );
        assert_eq!(
            find_opening(&Chess::default()),
            Some(OpeningName {
                eco: EXTRA_ECO,
                name: "Starting Position",
            })
        );
        assert_eq!(
            find_opening(&position(&["e4"])),
            Some(OpeningName {
                eco: "B00",
                name: "King's Pawn Game",
            })
        );
        let unknown = position(&["a3", "h6", "b3", "g6"]);
        assert_eq!(find_opening(&unknown), None);
    }

    #[test]
    fn transpositions_reach_the_same_named_opening() {
        let direct = position(&["e4", "e5", "Nf3", "Nc6", "Bc4", "Bc5"]);
        let reordered = position(&["e4", "e5", "Bc4", "Bc5", "Nf3", "Nc6"]);
        assert_eq!(direct, reordered);
        let found = find_opening(&direct).unwrap();
        assert_eq!(find_opening(&reordered), Some(found));
        assert!(found.name.contains("Italian Game"));
        let fen = Fen::try_from_setup(direct.to_setup(EnPassantMode::Legal))
            .unwrap()
            .to_string();
        let parsed: Chess = fen
            .parse::<Fen>()
            .unwrap()
            .into_position(CastlingMode::Standard)
            .unwrap();
        assert_eq!(find_opening(&parsed), Some(found));
    }

    #[test]
    fn last_named_scans_backwards_and_can_return_none() {
        let path = vec![
            Chess::default(),
            position(&["e4"]),
            position(&["e4", "e5", "Ke2"]),
            position(&["a3", "h6", "b3", "g6"]),
        ];
        assert_eq!(
            last_named(&path).map(|opening| opening.name),
            Some("Bongcloud Attack")
        );
        assert_eq!(last_named(&[]), None);
        assert_eq!(last_named(&path[3..]), None);
        assert_eq!(
            last_named(&path[..2]).map(|opening| opening.name),
            Some("King's Pawn Game")
        );
        let empty = find_opening_for_setup(&Setup::empty()).unwrap();
        assert_eq!(
            empty,
            OpeningName {
                eco: EXTRA_ECO,
                name: "Empty Board"
            }
        );
        assert_eq!(
            find_opening_for_setup(&Setup::default()).map(|opening| opening.name),
            Some("Starting Position")
        );
    }

    #[test]
    fn opening_line_returns_legal_moves_for_insert_and_none_otherwise() {
        let line = opening_line("Bongcloud Attack").unwrap();
        assert_eq!(line.len(), 3);
        let mut replay = Chess::default();
        for chosen in &line {
            replay.play_unchecked(*chosen);
        }
        assert_eq!(find_opening(&replay).unwrap().name, "Bongcloud Attack");
        assert_eq!(opening_line("Starting Position"), None);
        assert_eq!(opening_line("Empty Board"), None);
        assert_eq!(opening_line("Fischer Random 0"), None);
        assert_eq!(opening_line("not an opening"), None);
        assert_eq!(opening_line("Amar Opening").unwrap().len(), 1);
    }

    #[test]
    fn search_finds_best_matches_sorted_and_limited() {
        let results = search_by_name("bongcloud");
        assert_eq!(results[0].name, "Bongcloud Attack");
        assert!(results[0].fen.starts_with("rnbqkbnr/pppp1ppp/"));
        assert_eq!(search_by_name("BONgCloud attack").len(), 1);
        let sicilian = search_by_name("sicilian defense");
        assert!(sicilian.len() <= SEARCH_LIMIT);
        assert!(sicilian.len() > 1);
        assert!(
            sicilian
                .iter()
                .all(|item| !item.name.is_empty() && item.fen.contains(' '))
        );
        assert!(sicilian.windows(2).all(|pair| {
            similarity("sicilian defense", &pair[0].name.to_lowercase())
                >= similarity("sicilian defense", &pair[1].name.to_lowercase())
        }));
        assert!(search_by_name("").is_empty());
        assert!(search_by_name("zzzzzzzzzzzzzzzzzzzz").is_empty());
    }

    #[test]
    fn search_matches_duplicate_and_frc_names() {
        let results = search_by_name("fischer random 0");
        assert_eq!(
            results.first().map(|item| item.name.as_str()),
            Some("Fischer Random 0")
        );
        assert!(results.len() <= SEARCH_LIMIT);
        assert!(results.len() > 1);
        let exact = search_by_name("starting position");
        assert_eq!(exact[0].name, "Starting Position");
        assert!(exact[0].fen.starts_with("rnbqkbnr/pppppppp/"));
    }

    #[test]
    fn jaro_handles_empty_and_equal_strings() {
        assert_eq!(jaro("", ""), 1.0);
        assert_eq!(jaro("", "a"), 0.0);
        assert_eq!(jaro("a", ""), 0.0);
        assert_eq!(jaro("abc", "abc"), 1.0);
        assert_eq!(jaro("ab", "ba"), 0.0);
    }

    #[test]
    fn jaro_matches_reference_strings() {
        assert!((jaro("french", "quebec") - 5.0 / 9.0).abs() < 1e-12);
        assert!((jaro("Friedrich Nietzsche", "Jean-Paul Sartre") - 0.392).abs() < 0.001);
        assert!((jaro("a cat", "an act") - 0.8777777777777778).abs() < 1e-12);
    }

    #[test]
    fn jaro_winkler_boosts_only_long_prefixes_above_threshold() {
        assert_eq!(jaro_winkler("abc", "xyz"), 0.0);
        assert_eq!(jaro_winkler("ab", "ac"), jaro("ab", "ac"));
        assert!((jaro_winkler("cheeseburger", "cheese fries") - 0.866).abs() < 0.001);
        let base = jaro("abc", "abd");
        assert_eq!(jaro_winkler("abc", "abd"), base + 0.2 * (1.0 - base));
    }

    #[test]
    fn sorensen_dice_handles_empty_and_equal_strings() {
        assert_eq!(sorensen_dice("", ""), 1.0);
        assert_eq!(sorensen_dice("", "a"), 0.0);
        assert_eq!(sorensen_dice("a", ""), 0.0);
        assert_eq!(sorensen_dice("", "ab"), 0.0);
        assert_eq!(sorensen_dice("ab", ""), 0.0);
        assert_eq!(sorensen_dice("ferris", "ferris"), 1.0);
        assert_eq!(sorensen_dice("ferris", "ferr is"), 1.0);
    }

    #[test]
    fn sorensen_dice_matches_reference_strings() {
        assert_eq!(sorensen_dice("french", "quebec"), 0.0);
        assert!((sorensen_dice("feris", "ferris") - 0.8888888888888888).abs() < 1e-12);
        assert_eq!(sorensen_dice("ab", "ac"), 0.0);
        assert_eq!(sorensen_dice("ab", "abc"), 2.0 / 3.0);
        assert_eq!(sorensen_dice("abab", "ab"), 0.5);
        assert_eq!(sorensen_dice("ab", "abab"), 0.5);
    }

    #[test]
    fn similarity_takes_the_better_metric() {
        assert_eq!(similarity("", ""), 1.0);
        assert_eq!(similarity("abc", "abc"), 1.0);
        assert!(similarity("bongcloud", "bongcloud attack") > 0.8);
        assert_eq!(similarity("zzz", "qqq"), 0.0);
    }

    #[test]
    fn threshold_is_strict() {
        assert!(!passes_threshold(SEARCH_THRESHOLD));
        assert!(!passes_threshold(SEARCH_THRESHOLD - 0.001));
        assert!(passes_threshold(SEARCH_THRESHOLD + 0.001));
    }

    #[test]
    fn malformed_eco_rows_are_rejected() {
        assert!(parse_eco_row("").is_none());
        assert!(parse_eco_row("A00\tname").is_none());
        assert!(parse_eco_row("A00\tname\t1. e4 *").is_none());
        assert!(parse_eco_row("A00\tname\t1. e9").is_none());
        assert!(parse_eco_row("A00\tname\t1. e4 e5 2. Ke2 illegal").is_none());
        assert!(parse_eco_row("A00\tname\t1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7#").is_some());
    }

    #[test]
    fn malformed_frc_rows_are_rejected() {
        assert!(parse_frc_row("").is_none());
        assert!(parse_frc_row("only name").is_none());
        assert!(parse_frc_row("name\tnot a fen").is_none());
    }

    #[test]
    fn row_helpers_skip_move_numbers_and_empty_lines() {
        assert!(is_move_number("12..."));
        assert!(is_move_number("1"));
        assert!(!is_move_number("e4"));
        assert_eq!(replay_pgn("1. e4 e5").unwrap().1.len(), 2);
        let missing = parse_eco_row("A00\tname\t1.").unwrap();
        assert!(missing.moves.is_empty());
        assert_eq!(
            default_fen().split(' ').next(),
            Some("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR")
        );
        assert_eq!(empty_fen().split(' ').next(), Some("8/8/8/8/8/8/8/8"));
    }
}
