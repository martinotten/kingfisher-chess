use crate::game_tree::{Outcome, StartPosition, Tag};

/// Header information read before the movetext.
pub(super) struct Header {
    pub(super) tags: Vec<Tag>,
    pub(super) start: StartPosition,
    pub(super) outcome: Outcome,
    pub(super) movetext_start: usize,
    pub(super) line_start: bool,
    pub(super) leading_escapes: String,
    pub(super) failure: Option<HeaderFailure>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HeaderFailure {
    InvalidFen { offset: usize },
    UnsupportedVariant { offset: usize },
}

/// Reads the tag pairs at the start of one game, stopping at the movetext.
///
/// The returned tags include start-position tags derived the same way
/// [`parse_game`](super::parse_game) derives them, so they equal the tags of
/// the parsed game.
pub fn read_tags(text: &str) -> Vec<Tag> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    read_header(text).tags
}

pub(super) fn read_header(text: &str) -> Header {
    let mut state = HeaderState::default();
    let mut line_blank = true;
    while let Some(ch) = char_at(text, state.pos) {
        if ch.is_whitespace() {
            line_blank = update_blank(line_blank, ch);
            state.pos += ch.len_utf8();
            continue;
        }
        if !line_blank {
            break;
        }
        if ch == '%' {
            state.visit_escape(text);
            line_blank = true;
            continue;
        }
        if ch == '[' && state.visit_tag(text) {
            line_blank = false;
            continue;
        }
        break;
    }
    state.finish(line_blank)
}

#[derive(Default)]
struct HeaderState {
    tags: Vec<Tag>,
    fen: Option<(String, usize)>,
    variant: Option<(String, usize)>,
    pos: usize,
    leading_escapes: String,
}

impl HeaderState {
    fn visit_escape(&mut self, text: &str) {
        let end = line_end_after(text, self.pos);
        self.leading_escapes.push_str(slice(text, self.pos, end));
        self.pos = end;
    }

    fn visit_tag(&mut self, text: &str) -> bool {
        let Some(parsed) = parse_tag(text, self.pos) else {
            return false;
        };
        let tag = parsed.tag;
        if tag.name == "FEN" && self.fen.is_none() {
            self.fen = Some((tag.value.clone(), parsed.value_start));
        }
        if tag.name == "Variant" && self.variant.is_none() {
            self.variant = Some((tag.value.clone(), parsed.value_start));
        }
        self.tags.push(tag);
        self.pos = parsed.end;
        true
    }

    fn finish(self, line_start: bool) -> Header {
        let start_result = build_start(self.fen.as_ref(), self.variant.as_ref());
        let (start, failure) = match start_result {
            Ok(start) => (start, None),
            Err(failure) => (fallback_start(self.variant.as_ref()), Some(failure)),
        };
        let mut tags = self.tags;
        start.ensure_tags(&mut tags);
        let outcome = tags
            .iter()
            .find(|tag| tag.name == "Result")
            .and_then(|tag| Outcome::from_token(tag.value.trim()))
            .unwrap_or(Outcome::Unknown);
        Header {
            tags,
            start,
            outcome,
            movetext_start: self.pos,
            line_start,
            leading_escapes: self.leading_escapes,
            failure,
        }
    }
}

fn update_blank(line_blank: bool, ch: char) -> bool {
    if ch == '\n' {
        true
    } else {
        line_blank && ch.is_whitespace()
    }
}

/// The fallback start position used when the header start is invalid.
pub fn fallback_start_from_tags(tags: &[Tag]) -> StartPosition {
    let variant = tags
        .iter()
        .find(|tag| tag.name == "Variant")
        .map(|tag| (tag.value.clone(), 0_usize));
    fallback_start(variant.as_ref())
}

/// Builds the start position from the first `Variant` and `FEN` tags.
///
/// Returns `None` when the variant is unsupported or the FEN is invalid.
pub fn start_from_tags(tags: &[Tag]) -> Option<StartPosition> {
    let fen = tags
        .iter()
        .find(|tag| tag.name == "FEN")
        .map(|tag| tag.value.as_str());
    let variant = tags
        .iter()
        .find(|tag| tag.name == "Variant")
        .map(|tag| tag.value.as_str());
    resolve_start(fen, variant).ok()
}

enum StartFailure {
    InvalidFen,
    UnsupportedVariant,
}

fn resolve_start(fen: Option<&str>, variant: Option<&str>) -> Result<StartPosition, StartFailure> {
    if let Some(name) = variant
        && !is_supported_variant(name)
    {
        return Err(StartFailure::UnsupportedVariant);
    }
    let mode = if variant.is_some_and(is_chess960) {
        Some(shakmaty::CastlingMode::Chess960)
    } else {
        None
    };
    match (fen, mode) {
        (Some(value), Some(mode)) => {
            StartPosition::from_fen_with_mode(value, mode).map_err(|_| StartFailure::InvalidFen)
        }
        (Some(value), None) => StartPosition::from_fen(value).map_err(|_| StartFailure::InvalidFen),
        (None, Some(mode)) => {
            StartPosition::from_fen_with_mode(crate::game_tree::INITIAL_FEN, mode)
                .map_err(|_| StartFailure::InvalidFen)
        }
        (None, None) => Ok(StartPosition::standard()),
    }
}

fn build_start(
    fen: Option<&(String, usize)>,
    variant: Option<&(String, usize)>,
) -> Result<StartPosition, HeaderFailure> {
    match resolve_start(
        fen.map(|(value, _)| value.as_str()),
        variant.map(|(value, _)| value.as_str()),
    ) {
        Ok(start) => Ok(start),
        Err(StartFailure::UnsupportedVariant) => Err(HeaderFailure::UnsupportedVariant {
            offset: variant.map_or(0, |(_, offset)| *offset),
        }),
        Err(StartFailure::InvalidFen) => Err(HeaderFailure::InvalidFen {
            offset: fen.map_or(0, |(_, offset)| *offset),
        }),
    }
}

fn fallback_start(variant: Option<&(String, usize)>) -> StartPosition {
    let mode = variant
        .filter(|(name, _)| is_chess960(name))
        .map_or(shakmaty::CastlingMode::Standard, |_| {
            shakmaty::CastlingMode::Chess960
        });
    StartPosition::from_fen_with_mode(crate::game_tree::INITIAL_FEN, mode)
        .unwrap_or_else(|_| StartPosition::standard())
}

fn is_chess960(name: &str) -> bool {
    matches!(
        name.trim().to_ascii_lowercase().as_str(),
        "chess960" | "fischerandom" | "fischerrandom" | "fischer random" | "fischer-random"
    )
}

fn is_supported_variant(name: &str) -> bool {
    let lowered = name.trim().to_ascii_lowercase();
    lowered.is_empty()
        || matches!(
            lowered.as_str(),
            "standard"
                | "chess"
                | "chess960"
                | "fischerandom"
                | "fischerrandom"
                | "fischer random"
                | "fischer-random"
        )
}

pub(super) struct ParsedTag {
    pub(super) tag: Tag,
    pub(super) value_start: usize,
    pub(super) end: usize,
}

pub(super) fn parse_tag(text: &str, start: usize) -> Option<ParsedTag> {
    if char_at(text, start) != Some('[') {
        return None;
    }
    let mut pos = start + 1;
    pos = skip_spaces(text, pos);
    let name_start = pos;
    while let Some(ch) = char_at(text, pos) {
        if ch.is_whitespace() || ch == '"' || ch == ']' {
            break;
        }
        pos += ch.len_utf8();
    }
    let name = slice(text, name_start, pos).to_string();
    if name.is_empty() {
        return None;
    }
    pos = skip_spaces(text, pos);
    if char_at(text, pos) != Some('"') {
        return None;
    }
    pos += 1;
    let value_start = pos;
    let (value, after_value) = read_tag_value(text, pos);
    pos = after_value;
    while let Some(ch) = char_at(text, pos) {
        if ch == ']' {
            pos += 1;
            break;
        }
        if ch == '\n' || ch == '\r' {
            break;
        }
        pos += ch.len_utf8();
    }
    Some(ParsedTag {
        tag: Tag::new(name, value),
        value_start,
        end: pos,
    })
}

fn read_tag_value(text: &str, mut pos: usize) -> (String, usize) {
    let start = pos;
    let bytes = text.as_bytes();
    while let Some(&byte) = bytes.get(pos) {
        match byte {
            b'"' => {
                let value = text.get(start..pos).unwrap_or("").to_owned();
                return (value, pos + 1);
            }
            b'\n' | b'\r' => {
                let value = text.get(start..pos).unwrap_or("").to_owned();
                return (value, pos);
            }
            b'\\' => break,
            _ => pos += 1,
        }
    }
    if pos >= bytes.len() {
        let value = text.get(start..pos).unwrap_or("").to_owned();
        return (value, pos);
    }
    pos = start;
    let mut value = String::new();
    while let Some(ch) = char_at(text, pos) {
        if ch == '\n' || ch == '\r' {
            break;
        }
        if ch == '"' {
            return (value, pos + 1);
        }
        if ch == '\\' {
            pos += 1;
            match char_at(text, pos) {
                Some('"') => value.push('"'),
                Some('\\') => value.push('\\'),
                Some('n') => value.push('\n'),
                Some('r') => value.push('\r'),
                Some(other) => {
                    value.push('\\');
                    value.push(other);
                }
                None => value.push('\\'),
            }
            pos += char_len(text, pos);
            continue;
        }
        value.push(ch);
        pos += ch.len_utf8();
    }
    (value, pos)
}

fn skip_spaces(text: &str, mut pos: usize) -> usize {
    while let Some(ch) = char_at(text, pos) {
        if ch != ' ' && ch != '\t' {
            break;
        }
        pos += ch.len_utf8();
    }
    pos
}

fn line_end_after(text: &str, start: usize) -> usize {
    let mut pos = start;
    while let Some(ch) = char_at(text, pos) {
        pos += ch.len_utf8();
        if ch == '\n' {
            break;
        }
    }
    pos
}

fn char_len(text: &str, pos: usize) -> usize {
    char_at(text, pos).map_or(0, char::len_utf8)
}

fn char_at(text: &str, pos: usize) -> Option<char> {
    text.get(pos..)?.chars().next()
}

fn slice(text: &str, start: usize, end: usize) -> &str {
    text.get(start..end).unwrap_or("")
}

#[cfg(test)]
mod tests;
