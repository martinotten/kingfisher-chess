//! ECO code and name for chess positions, plus opening-name search.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::sync::OnceLock;

use shakmaty::fen::Fen;
use shakmaty::san::San;
use shakmaty::{
    Bitboard, Board, CastlingMode, Chess, Color, EnPassantMode, FromSetup, Move, Position, Setup,
    Square,
};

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
const FUZZY_RANK: u8 = 3;
const SEARCH_LIMIT: usize = 15;

/// The ECO code and name matching a known opening position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpeningName {
    /// ECO classification code, or an extra marker for synthetic positions.
    pub eco: &'static str,
    /// Opening name.
    pub name: &'static str,
}

/// A name-search result with the position to load when chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpeningSuggestion {
    /// Opening name.
    pub name: &'static str,
    /// Opening position to show when chosen.
    pub position: Setup,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct PositionKey {
    board: Board,
    turn: Color,
    castling_rights: Bitboard,
    ep_square: Option<Square>,
}

impl PositionKey {
    fn from_position(position: &Chess) -> Self {
        Self {
            board: position.board().clone(),
            turn: position.turn(),
            castling_rights: position.castles().castling_rights(),
            ep_square: position.legal_ep_square(),
        }
    }

    fn from_setup(setup: &Setup) -> Self {
        let ep_square = legal_ep_square(setup);
        Self {
            board: setup.board.clone(),
            turn: setup.turn,
            castling_rights: setup.castling_rights,
            ep_square,
        }
    }
}

fn legal_ep_square(setup: &Setup) -> Option<Square> {
    setup.ep_square?;
    let position = Chess::from_setup(setup.clone(), CastlingMode::Chess960).ok()?;
    position.legal_ep_square()
}

struct Record {
    eco: &'static str,
    name: &'static str,
    setup: Setup,
    moves: Vec<Move>,
}

#[derive(Default)]
struct Table {
    records: Vec<Record>,
    by_position: HashMap<PositionKey, usize>,
    by_name: HashMap<&'static str, usize>,
}

static TABLE: OnceLock<Table> = OnceLock::new();

fn table() -> &'static Table {
    TABLE.get_or_init(build_table)
}

/// Finds the opening for a position, including transpositions.
pub fn find_opening(position: &Chess) -> Option<OpeningName> {
    find_by_key(&PositionKey::from_position(position))
}

/// Finds the opening for a raw setup, including synthetic positions.
pub fn find_opening_for_setup(setup: &Setup) -> Option<OpeningName> {
    find_by_key(&PositionKey::from_setup(setup))
}

fn find_by_key(key: &PositionKey) -> Option<OpeningName> {
    let index = *table().by_position.get(key)?;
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
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Vec::new();
    }
    let mut ranked: Vec<(u8, f64, &Record)> = table()
        .records
        .iter()
        .filter_map(|record| rank_record(record, &query).map(|(rank, score)| (rank, score, record)))
        .collect();
    ranked.sort_by(|left, right| {
        left.0.cmp(&right.0).then_with(|| {
            Reverse(left.1)
                .partial_cmp(&Reverse(right.1))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
    });
    ranked
        .into_iter()
        .take(SEARCH_LIMIT)
        .map(|(_, _, record)| OpeningSuggestion {
            name: record.name,
            position: record.setup.clone(),
        })
        .collect()
}

fn rank_record(record: &Record, query: &str) -> Option<(u8, f64)> {
    let name = record.name.to_lowercase();
    if let Some(rank) = text_rank(&name, query) {
        return Some((rank, -(name.chars().count() as f64)));
    }
    let score = jaro_winkler(query, &name);
    (score > SEARCH_THRESHOLD).then_some((FUZZY_RANK, score))
}

fn text_rank(name: &str, query: &str) -> Option<u8> {
    if name.starts_with(query) {
        return Some(0);
    }
    if name
        .split(|character: char| !character.is_alphanumeric())
        .any(|word| word.starts_with(query))
    {
        return Some(1);
    }
    name.contains(query).then_some(2)
}

fn build_table() -> Table {
    let mut table = Table::default();
    push_record(
        &mut table,
        Record {
            eco: EXTRA_ECO,
            name: "Starting Position",
            setup: Setup::default(),
            moves: Vec::new(),
        },
    );
    push_record(
        &mut table,
        Record {
            eco: EXTRA_ECO,
            name: "Empty Board",
            setup: Setup::empty(),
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

fn push_record(table: &mut Table, record: Record) {
    let index = table.records.len();
    let key = PositionKey::from_setup(&record.setup);
    table.by_position.entry(key).or_insert(index);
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
    Some(Record {
        eco,
        name,
        setup,
        moves,
    })
}

fn parse_frc_row(line: &'static str) -> Option<Record> {
    let mut parts = line.splitn(2, '\t');
    let name = parts.next()?;
    let parsed: Fen = parts.next()?.parse().ok()?;
    let position = parsed
        .into_position::<Chess>(shakmaty::CastlingMode::Chess960)
        .ok()?;
    Some(Record {
        eco: FRC_ECO,
        name,
        setup: position.to_setup(EnPassantMode::Legal),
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
            let fen = Fen::try_from_setup(record.setup).unwrap();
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
    fn transpositions_match_even_with_different_move_numbers() {
        let direct = position(&["e4", "e5", "Nf3", "Nc6", "Bb5"]);
        let roundtrip = position(&["Nf3", "Nf6", "Ng1", "Ng8", "e4", "e5", "Nf3", "Nc6", "Bb5"]);
        let found = find_opening(&direct).unwrap();
        assert!(found.name.contains("Ruy Lopez"), "{found:?}");
        assert_eq!(find_opening(&roundtrip), Some(found));
    }

    #[test]
    fn key_ignores_move_counters_and_pseudo_legal_en_passant() {
        let position = position(&["e4"]);
        let base = position.to_setup(EnPassantMode::Legal);
        let mut changed = base.clone();
        changed.halfmoves = 99;
        changed.fullmoves = std::num::NonZeroU32::new(42).unwrap();
        assert_eq!(
            find_opening_for_setup(&base),
            find_opening_for_setup(&changed)
        );
        let setup_with_ep = Setup {
            ep_square: Some(Square::E3),
            ..Setup::default()
        };
        assert_eq!(
            find_opening_for_setup(&setup_with_ep),
            find_opening_for_setup(&Setup::default())
        );
    }

    #[test]
    fn uncheckable_en_passant_on_empty_board_is_ignored() {
        let setup = Setup {
            ep_square: Some(Square::E3),
            ..Setup::empty()
        };
        assert_eq!(
            find_opening_for_setup(&setup).map(|opening| opening.name),
            Some("Empty Board")
        );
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
    fn legal_en_passant_is_part_of_the_position_key() {
        let position = position(&["e4", "a6", "e5", "d5"]);
        let key = PositionKey::from_position(&position);
        assert_eq!(key.ep_square, Some(Square::D6));
        let setup = position.to_setup(EnPassantMode::Legal);
        let from_setup = PositionKey::from_setup(&setup);
        assert_eq!(from_setup.ep_square, Some(Square::D6));
        let no_ep = Setup {
            ep_square: None,
            ..setup
        };
        assert_ne!(PositionKey::from_setup(&no_ep), from_setup);
    }

    #[test]
    fn similarity_threshold_is_strict() {
        let record = Record {
            eco: "A00",
            name: "aababb",
            setup: Setup::default(),
            moves: Vec::new(),
        };
        assert_eq!(jaro_winkler("aaaa", "aababb"), SEARCH_THRESHOLD);
        assert_eq!(rank_record(&record, "aaaa"), None);
    }

    #[test]
    fn search_finds_best_matches_sorted_and_limited() {
        let results = search_by_name("bongcloud");
        assert_eq!(results[0].name, "Bongcloud Attack");
        assert!(results[0].position.board.piece_at(Square::E4).is_some());
        assert_eq!(search_by_name("BONgCloud attack").len(), 1);
        let sicilian = search_by_name("sicilian defense");
        assert!(sicilian.len() <= SEARCH_LIMIT);
        assert!(sicilian.len() > 1);
        assert!(sicilian.iter().all(|item| !item.name.is_empty()));
        assert!(search_by_name("").is_empty());
        assert!(search_by_name("   ").is_empty());
        assert!(search_by_name("zzzzzzzzzzzzzzzzzzzz").is_empty());
    }

    #[test]
    fn search_matches_duplicate_and_frc_names() {
        let results = search_by_name("fischer random 0");
        assert_eq!(
            results.first().map(|item| item.name),
            Some("Fischer Random 0")
        );
        assert!(results.len() <= SEARCH_LIMIT);
        assert!(results.len() > 1);
        let exact = search_by_name("starting position");
        assert_eq!(exact[0].name, "Starting Position");
        assert!(exact[0].position.board.piece_at(Square::E1).is_some());
    }

    #[test]
    fn search_ranks_start_prefix_word_prefix_contains_and_typos() {
        let start = search_by_name("bongcloud");
        assert_eq!(
            start.first().map(|item| item.name),
            Some("Bongcloud Attack")
        );
        let word = search_by_name("najdorf");
        assert!(
            word.iter()
                .any(|item| item.name == "Sicilian Defense: Najdorf Variation")
        );
        let contains = search_by_name("attack");
        assert!(!contains.is_empty());
        let typo = search_by_name("bongclod");
        assert!(typo.iter().any(|item| item.name == "Bongcloud Attack"));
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
    fn jaro_winkler_values_and_fuzzy_rank() {
        assert_eq!(jaro_winkler("", ""), 1.0);
        assert_eq!(jaro_winkler("abc", "abc"), 1.0);
        assert!(jaro_winkler("bongcloud", "bongcloud attack") > 0.8);
        assert_eq!(jaro_winkler("zzz", "qqq"), 0.0);
        assert_eq!(text_rank("abc", "zzz"), None);
        assert_eq!(
            rank_record(&table().records[0], "starting").map(|pair| pair.0),
            Some(0)
        );
    }

    #[test]
    fn text_rank_orders_prefix_word_and_contains() {
        assert_eq!(text_rank("bongcloud attack", "bong"), Some(0));
        assert_eq!(
            text_rank("sicilian defense: najdorf variation", "najdorf"),
            Some(1)
        );
        assert_eq!(text_rank("defense najdorf", "najdorf"), Some(1));
        assert_eq!(text_rank("sicilian defense", "defense"), Some(1));
        assert_eq!(text_rank("the najdorf defense", "dorf"), Some(2));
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
    }
}
