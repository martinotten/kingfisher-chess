//! Length-prefixed tag blobs and PGN tag header formatting.

use kingfisher_domain::game_tree::Tag;

use super::error::StoreError;

/// Encodes the complete tag list, preserving order, duplicates and NUL bytes.
pub(crate) fn encode_tags(tags: &[Tag]) -> Vec<u8> {
    let mut out = Vec::new();
    push_len(&mut out, tags.len());
    for tag in tags {
        push_bytes(&mut out, tag.name.as_bytes());
        push_bytes(&mut out, tag.value.as_bytes());
    }
    out
}

/// Decodes a tag blob written by [`encode_tags`].
pub(crate) fn decode_tags_inner(bytes: &[u8]) -> Result<Vec<Tag>, StoreError> {
    let mut cursor = 0;
    let count = read_len(bytes, &mut cursor)?;
    let mut tags = Vec::with_capacity(count.min(1024));
    for _ in 0..count {
        let name = read_string(bytes, &mut cursor)?;
        let value = read_string(bytes, &mut cursor)?;
        tags.push(Tag::new(name, value));
    }
    if cursor == bytes.len() {
        Ok(tags)
    } else {
        Err(StoreError::Damaged)
    }
}

/// Formats tags as the PGN header, including the blank separator line.
pub(crate) fn format_tag_header(tags: &[Tag]) -> String {
    let mut out = String::new();
    for tag in tags {
        out.push('[');
        out.push_str(&tag.name);
        out.push_str(" \"");
        escape_tag_value(&mut out, &tag.value);
        out.push_str("\"]\n");
    }
    if !tags.is_empty() {
        out.push('\n');
    }
    out
}

fn escape_tag_value(out: &mut String, value: &str) {
    for ch in value.chars() {
        match ch {
            '\\' | '"' => {
                out.push('\\');
                out.push(ch);
            }
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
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

fn read_string(bytes: &[u8], cursor: &mut usize) -> Result<String, StoreError> {
    let len = read_len(bytes, cursor)?;
    let end = cursor.checked_add(len).ok_or(StoreError::Damaged)?;
    let slice = bytes.get(*cursor..end).ok_or(StoreError::Damaged)?;
    let text = std::str::from_utf8(slice).map_err(|_| StoreError::Damaged)?;
    *cursor = end;
    Ok(text.to_owned())
}
