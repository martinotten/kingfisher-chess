//! Grapheme, word, line and UTF-16 position helpers for text editing.

use unicode_segmentation::UnicodeSegmentation;

fn floor_char_boundary(text: &str, offset: usize) -> usize {
    let mut index = offset.min(text.len());
    while index > 0 && !text.is_char_boundary(index) {
        index -= 1;
    }
    index
}

fn grapheme_spans(text: &str) -> Vec<(usize, usize)> {
    text.grapheme_indices(true)
        .map(|(start, grapheme)| (start, start + grapheme.len()))
        .collect()
}

fn floor_grapheme_boundary(text: &str, offset: usize) -> usize {
    let offset = floor_char_boundary(text, offset);
    text.grapheme_indices(true)
        .map(|(start, _)| start)
        .take_while(|start| *start < offset)
        .last()
        .unwrap_or(0)
}

/// The previous grapheme boundary before an offset.
pub(super) fn previous_grapheme(text: &str, offset: usize) -> usize {
    floor_grapheme_boundary(text, offset)
}

/// The next grapheme boundary after an offset.
pub(super) fn next_grapheme(text: &str, offset: usize) -> usize {
    let offset = floor_char_boundary(text, offset);
    for (start, grapheme) in text.grapheme_indices(true) {
        let end = start + grapheme.len();
        if end > offset {
            return end;
        }
    }
    text.len()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Space,
    Word,
    Other,
}

fn class_of(grapheme: &str) -> Class {
    let character = grapheme.chars().next().unwrap_or('\0');
    if character.is_whitespace() {
        Class::Space
    } else if character.is_alphanumeric() || character == '_' {
        Class::Word
    } else {
        Class::Other
    }
}

fn count_spans_before(spans: &[(usize, usize)], offset: usize) -> usize {
    spans.iter().take_while(|(_, end)| *end <= offset).count()
}

fn span_text<'a>(text: &'a str, spans: &[(usize, usize)], index: usize) -> &'a str {
    let (start, end) = spans.get(index).copied().unwrap_or((0, 0));
    text.get(start..end).unwrap_or("")
}

fn class_at(text: &str, spans: &[(usize, usize)], index: usize) -> Class {
    class_of(span_text(text, spans, index))
}

/// The word boundary before an offset.
pub(super) fn previous_word(text: &str, offset: usize) -> usize {
    let spans = grapheme_spans(text);
    let mut index = count_spans_before(&spans, floor_char_boundary(text, offset));
    while index > 0 && class_at(text, &spans, index - 1) == Class::Space {
        index -= 1;
    }
    if index == 0 {
        return 0;
    }
    let class = class_at(text, &spans, index - 1);
    while index > 0 && class_at(text, &spans, index - 1) == class {
        index -= 1;
    }
    spans.get(index).map(|span| span.0).unwrap_or(text.len())
}

/// The word boundary after an offset.
pub(super) fn next_word(text: &str, offset: usize) -> usize {
    let spans = grapheme_spans(text);
    let mut index = count_spans_before(&spans, floor_char_boundary(text, offset));
    while index < spans.len() && class_at(text, &spans, index) == Class::Space {
        index += 1;
    }
    if index >= spans.len() {
        return text.len();
    }
    let class = class_at(text, &spans, index);
    while index < spans.len() && class_at(text, &spans, index) == class {
        index += 1;
    }
    spans.get(index).map(|span| span.0).unwrap_or(text.len())
}

/// The start of the line containing an offset.
pub(super) fn line_start(text: &str, offset: usize) -> usize {
    let offset = floor_char_boundary(text, offset);
    let prefix = text.get(..offset).unwrap_or("");
    prefix.rfind('\n').map(|index| index + 1).unwrap_or(0)
}

/// The end of the line containing an offset.
pub(super) fn line_end(text: &str, offset: usize) -> usize {
    let offset = floor_char_boundary(text, offset);
    let suffix = text.get(offset..).unwrap_or("");
    suffix
        .find('\n')
        .map(|index| offset + index)
        .unwrap_or(text.len())
}

fn grapheme_column(text: &str, start: usize, offset: usize) -> usize {
    let slice = text.get(start..offset).unwrap_or("");
    slice.graphemes(true).count()
}

fn byte_at_column(text: &str, start: usize, end: usize, column: usize) -> usize {
    let slice = text.get(start..end).unwrap_or("");
    slice
        .grapheme_indices(true)
        .nth(column)
        .map(|(index, _)| start + index)
        .unwrap_or(end)
}

/// Moves one line up or down, preserving the grapheme column.
pub(super) fn vertical_offset(text: &str, offset: usize, up: bool) -> usize {
    let offset = floor_char_boundary(text, offset);
    let start = line_start(text, offset);
    let end = line_end(text, offset);
    let column = grapheme_column(text, start, offset);
    if up {
        if start == 0 {
            return offset;
        }
        let previous_end = start.saturating_sub(1);
        let previous_start = line_start(text, previous_end);
        byte_at_column(text, previous_start, previous_end, column)
    } else {
        if end >= text.len() {
            return offset;
        }
        let next_start = end + 1;
        let next_end = line_end(text, next_start);
        byte_at_column(text, next_start, next_end, column)
    }
}

/// Converts a UTF-8 byte offset to a UTF-16 code unit offset.
pub(super) fn utf8_to_utf16(text: &str, utf8_offset: usize) -> usize {
    let prefix = text
        .get(..floor_char_boundary(text, utf8_offset))
        .unwrap_or("");
    prefix.chars().map(char::len_utf16).sum()
}

/// Converts a UTF-16 code unit offset to a UTF-8 byte offset.
pub(super) fn utf16_to_utf8(text: &str, utf16_offset: usize) -> usize {
    let mut utf16 = 0;
    for (index, character) in text.char_indices() {
        if utf16 >= utf16_offset {
            return index;
        }
        utf16 += character.len_utf16();
    }
    text.len()
}

/// Normalizes inserted text for the field's line mode.
pub(super) fn sanitize_insert(raw: &str, multiline: bool) -> String {
    let mut result = String::with_capacity(raw.len());
    let mut characters = raw.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\r' => {
                if characters.peek() == Some(&'\n') {
                    characters.next();
                }
                result.push(if multiline { '\n' } else { ' ' });
            }
            '\n' => result.push(if multiline { '\n' } else { ' ' }),
            control if control.is_control() => {}
            other => result.push(other),
        }
    }
    result
}

/// Counts grapheme clusters.
pub(super) fn grapheme_count(text: &str) -> usize {
    text.graphemes(true).count()
}

/// Keeps at most `max` grapheme clusters from the text.
pub(super) fn truncate_graphemes(text: &str, max: usize) -> String {
    if max == 0 {
        return String::new();
    }
    let end = text
        .grapheme_indices(true)
        .nth(max)
        .map(|(index, _)| index)
        .unwrap_or(text.len());
    text.get(..end).unwrap_or("").to_owned()
}

/// Clamps an offset to a char boundary inside the text.
pub(super) fn clamp_offset(text: &str, offset: usize) -> usize {
    floor_char_boundary(text, offset)
}
