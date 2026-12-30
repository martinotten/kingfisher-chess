//! Compact tag blobs and their exact reconstruction from columns.

use kingfisher_domain::game_tree::Tag;

use super::describe_game::StoredColumns;
use super::error::StoreError;

/// Encodes tag names and only those tag values that their columns cannot reproduce.
pub(crate) fn encode_tag_blobs(tags: &[Tag], columns: &StoredColumns) -> (Vec<u8>, Vec<u8>) {
    let mut names = Vec::with_capacity(16 + tags.len() * 16);
    push_len(&mut names, tags.len());
    let mut values = Vec::with_capacity(8 + tags.len() * 6);
    for tag in tags {
        push_bytes(&mut names, tag.name.as_bytes());
        if matches_column(&tag.name, &tag.value, columns) {
            values.push(0);
        } else {
            values.push(1);
            push_bytes(&mut values, tag.value.as_bytes());
        }
    }
    (names, values)
}

/// Decodes a names blob and values blob with the row's columns.
pub(crate) fn decode_tag_blobs(
    names: &[u8],
    values: &[u8],
    columns: &StoredColumns,
) -> Result<Vec<Tag>, StoreError> {
    let mut name_cursor = 0;
    let count = read_len(names, &mut name_cursor)?;
    let mut value_cursor = 0;
    let mut tags = Vec::with_capacity(count.min(1024));
    for _ in 0..count {
        let name = read_string(names, &mut name_cursor)?;
        let marker = *values.get(value_cursor).ok_or(StoreError::Damaged)?;
        value_cursor = value_cursor.saturating_add(1);
        let value = match marker {
            0 => column_text(&name, columns).ok_or(StoreError::Damaged)?,
            1 => read_string(values, &mut value_cursor)?,
            _ => return Err(StoreError::Damaged),
        };
        tags.push(Tag::new(name, value));
    }
    if name_cursor == names.len() && value_cursor == values.len() {
        Ok(tags)
    } else {
        Err(StoreError::Damaged)
    }
}

/// Reads the first stored value of `wanted`, without needing the other columns.
pub(crate) fn read_stored_tag_value(
    names: &[u8],
    values: &[u8],
    wanted: &str,
) -> Result<Option<String>, StoreError> {
    let mut name_cursor = 0;
    let count = read_len(names, &mut name_cursor)?;
    let mut value_cursor = 0;
    let mut found = None;
    for _ in 0..count {
        let name = read_str_slice(names, &mut name_cursor)?;
        let marker = *values.get(value_cursor).ok_or(StoreError::Damaged)?;
        value_cursor = value_cursor.saturating_add(1);
        match marker {
            0 => {}
            1 => {
                let value = read_str_slice(values, &mut value_cursor)?;
                if found.is_none() && name == wanted {
                    found = Some(value.to_owned());
                }
            }
            _ => return Err(StoreError::Damaged),
        }
    }
    if name_cursor == names.len() && value_cursor == values.len() {
        Ok(found)
    } else {
        Err(StoreError::Damaged)
    }
}

fn matches_column(name: &str, value: &str, columns: &StoredColumns) -> bool {
    match name {
        "White" => columns.white.as_deref() == Some(value),
        "WhiteElo" => columns
            .white_rating
            .is_some_and(|rating| rating_matches(rating, value)),
        "WhiteTitle" => columns.white_title.as_deref() == Some(value),
        "Black" => columns.black.as_deref() == Some(value),
        "BlackElo" => columns
            .black_rating
            .is_some_and(|rating| rating_matches(rating, value)),
        "BlackTitle" => columns.black_title.as_deref() == Some(value),
        "Event" => columns.event.as_deref() == Some(value),
        "Site" => columns.site.as_deref() == Some(value),
        "Round" => columns.round.as_deref() == Some(value),
        "Date" => columns.date.as_deref() == Some(value),
        "TimeControl" => columns.time_control.as_deref() == Some(value),
        "Result" => columns.outcome.as_str() == value,
        "FEN" => columns.start_fen.as_deref() == Some(value),
        _ => false,
    }
}

fn rating_matches(rating: i32, value: &str) -> bool {
    if rating < 0 {
        return false;
    }
    let mut digits = [0_u8; 10];
    let mut count = 0_usize;
    let mut rest = rating;
    for slot in &mut digits {
        *slot = b'0' + (rest % 10) as u8;
        count += 1;
        rest /= 10;
        if rest == 0 {
            break;
        }
    }
    let bytes = value.as_bytes();
    if bytes.len() != count {
        return false;
    }
    bytes
        .iter()
        .zip(digits.iter().take(count).rev())
        .all(|(left, right)| left == right)
}

fn column_text(name: &str, columns: &StoredColumns) -> Option<String> {
    match name {
        "White" => columns.white.clone(),
        "WhiteElo" => columns.white_rating.map(|rating| rating.to_string()),
        "WhiteTitle" => columns.white_title.clone(),
        "Black" => columns.black.clone(),
        "BlackElo" => columns.black_rating.map(|rating| rating.to_string()),
        "BlackTitle" => columns.black_title.clone(),
        "Event" => columns.event.clone(),
        "Site" => columns.site.clone(),
        "Round" => columns.round.clone(),
        "Date" => columns.date.clone(),
        "TimeControl" => columns.time_control.clone(),
        "Result" => Some(columns.outcome.as_str().to_owned()),
        "FEN" => columns.start_fen.clone(),
        _ => None,
    }
}

fn push_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    push_len(out, bytes.len());
    out.extend_from_slice(bytes);
}

fn push_len(out: &mut Vec<u8>, value: usize) {
    out.extend_from_slice(&(value as u32).to_le_bytes());
}

fn read_len(bytes: &[u8], cursor: &mut usize) -> Result<usize, StoreError> {
    let end = cursor.checked_add(4).ok_or(StoreError::Damaged)?;
    let slice = bytes.get(*cursor..end).ok_or(StoreError::Damaged)?;
    let mut array = [0_u8; 4];
    array.copy_from_slice(slice);
    *cursor = end;
    Ok(u32::from_le_bytes(array) as usize)
}

fn read_str_slice<'a>(bytes: &'a [u8], cursor: &mut usize) -> Result<&'a str, StoreError> {
    let len = read_len(bytes, cursor)?;
    let end = cursor.checked_add(len).ok_or(StoreError::Damaged)?;
    let slice = bytes.get(*cursor..end).ok_or(StoreError::Damaged)?;
    let text = std::str::from_utf8(slice).map_err(|_| StoreError::Damaged)?;
    *cursor = end;
    Ok(text)
}

fn read_string(bytes: &[u8], cursor: &mut usize) -> Result<String, StoreError> {
    let len = read_len(bytes, cursor)?;
    let end = cursor.checked_add(len).ok_or(StoreError::Damaged)?;
    let slice = bytes.get(*cursor..end).ok_or(StoreError::Damaged)?;
    let text = std::str::from_utf8(slice).map_err(|_| StoreError::Damaged)?;
    *cursor = end;
    Ok(text.to_owned())
}
