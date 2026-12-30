//! Choosing a Polyglot move by binary searching the sorted book file.

use std::path::Path;

use shakmaty::uci::UciMove;
use shakmaty::{Chess, File, Move, Rank, Role, Square};

use super::choose_random::RandomSource;
use super::compute_book_hash::polyglot_hash;
use super::describe_game::BookMove;
use super::describe_setup::{BookFormat, BookSetup};
use super::error::{BookEntryProblem, BookError};
use super::port::OpeningBookFiles;

const RECORD_BYTES: u64 = 16;
const RECORD_LEN: usize = 16;

/// Chooses one legal weighted move from a Polyglot book for `position`.
///
/// # Errors
///
/// Returns a [`BookError`] for a missing, empty, truncated or broken book and
/// for a book entry whose move is illegal in `position`.
pub fn choose_book_move(
    book: &BookSetup,
    position: &Chess,
    files: &dyn OpeningBookFiles,
    random: &mut RandomSource,
) -> Result<Option<Move>, BookError> {
    if book.format() != Some(BookFormat::Polyglot) {
        return Err(BookError::NotPolyglot(book.path.clone()));
    }
    let moves = polyglot_book_moves(&book.path, position, files)?;
    Ok(select_weighted(&moves, random))
}

/// Returns every legal weighted move for `position` in a Polyglot book.
///
/// Only the records for the position's key are read; the book is searched
/// with the file port and never loaded into memory as a whole.
///
/// # Errors
///
/// Returns a [`BookError`] when the file cannot be read, is empty, has a size
/// that is not a multiple of 16, or contains a malformed or illegal record for
/// this position.
pub fn polyglot_book_moves(
    path: &Path,
    position: &Chess,
    files: &dyn OpeningBookFiles,
) -> Result<Vec<BookMove>, BookError> {
    let size = files.polyglot_len(path)?;
    if size == 0 {
        return Err(BookError::Empty(path.to_path_buf()));
    }
    if !size.is_multiple_of(RECORD_BYTES) {
        return Err(BookError::PolyglotSize {
            path: path.to_path_buf(),
            size,
        });
    }
    let count = size / RECORD_BYTES;
    let hash = polyglot_hash(position);
    let start = lower_bound(path, files, count, hash)?;
    if start >= count {
        return Ok(Vec::new());
    }
    collect_moves(path, files, count, start, hash, position)
}

fn lower_bound(
    path: &Path,
    files: &dyn OpeningBookFiles,
    count: u64,
    hash: u64,
) -> Result<u64, BookError> {
    let mut low = 0;
    let mut high = count;
    while low < high {
        let middle = low + (high - low) / 2;
        let record = read_record(path, files, middle)?;
        if record.key < hash {
            low = middle + 1;
        } else {
            high = middle;
        }
    }
    Ok(low)
}

fn collect_moves(
    path: &Path,
    files: &dyn OpeningBookFiles,
    count: u64,
    start: u64,
    hash: u64,
    position: &Chess,
) -> Result<Vec<BookMove>, BookError> {
    let first = read_record(path, files, start)?;
    if first.key != hash {
        return Ok(Vec::new());
    }
    let mut moves = Vec::new();
    let mut index = start;
    while index < count {
        let record = read_record(path, files, index)?;
        if record.key != hash {
            break;
        }
        let mv = decode_move(path, index, record.move_data, position)?;
        moves.push(BookMove {
            mv,
            weight: record.weight,
        });
        index += 1;
    }
    Ok(moves)
}

struct RawRecord {
    key: u64,
    move_data: u16,
    weight: u16,
}

fn read_record(
    path: &Path,
    files: &dyn OpeningBookFiles,
    index: u64,
) -> Result<RawRecord, BookError> {
    let offset = index.checked_mul(RECORD_BYTES).ok_or_else(|| broken(path, index))?;
    let bytes = files.read_polyglot_chunk(path, offset, RECORD_LEN)?;
    if bytes.len() != RECORD_LEN {
        return Err(broken(path, index));
    }
    let key = read_u64(&bytes, 0).ok_or_else(|| broken(path, index))?;
    let move_data = read_u16(&bytes, 8).ok_or_else(|| broken(path, index))?;
    let weight = read_u16(&bytes, 10).ok_or_else(|| broken(path, index))?;
    Ok(RawRecord {
        key,
        move_data,
        weight,
    })
}

fn read_u64(bytes: &[u8], offset: usize) -> Option<u64> {
    let end = offset.checked_add(8)?;
    let chunk = bytes.get(offset..end)?;
    let array = <[u8; 8]>::try_from(chunk).ok()?;
    Some(u64::from_be_bytes(array))
}

fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let end = offset.checked_add(2)?;
    let chunk = bytes.get(offset..end)?;
    let array = <[u8; 2]>::try_from(chunk).ok()?;
    Some(u16::from_be_bytes(array))
}

fn decode_move(
    path: &Path,
    index: u64,
    move_data: u16,
    position: &Chess,
) -> Result<Move, BookError> {
    let to = (move_data & 0x3f) as u8;
    let from = ((move_data >> 6) & 0x3f) as u8;
    let promotion = match (move_data >> 12) & 0x0f {
        0 => None,
        1 => Some(Role::Knight),
        2 => Some(Role::Bishop),
        3 => Some(Role::Rook),
        4 => Some(Role::Queen),
        _ => {
            return Err(BookError::BrokenEntry {
                path: path.to_path_buf(),
                entry: entry_number(index),
                problem: BookEntryProblem::InvalidPromotion,
            });
        }
    };
    let uci = UciMove::Normal {
        from: square(from),
        to: square(to),
        promotion,
    };
    uci.to_move(position).map_err(|_| BookError::IllegalMove {
        path: path.to_path_buf(),
        entry: entry_number(index),
    })
}

fn square(index: u8) -> Square {
    Square::from_coords(
        File::new(u32::from(index % 8)),
        Rank::new(u32::from(index / 8)),
    )
}

fn broken(path: &Path, index: u64) -> BookError {
    BookError::BrokenEntry {
        path: path.to_path_buf(),
        entry: entry_number(index),
        problem: BookEntryProblem::InvalidRecord,
    }
}

fn entry_number(index: u64) -> usize {
    usize::try_from(index.saturating_add(1)).unwrap_or(usize::MAX)
}

pub(super) fn select_weighted(moves: &[BookMove], random: &mut RandomSource) -> Option<Move> {
    if moves.is_empty() {
        return None;
    }
    let total: u64 = moves.iter().map(|item| u64::from(item.weight)).sum();
    if total == 0 {
        let index = random.below(moves.len() as u64);
        return usize::try_from(index)
            .ok()
            .and_then(|index| moves.get(index))
            .map(|item| item.mv);
    }
    let mut target = random.below(total);
    for item in moves {
        let weight = u64::from(item.weight);
        if target < weight {
            return Some(item.mv);
        }
        target = target.saturating_sub(weight);
    }
    moves.last().map(|item| item.mv)
}
