use std::str::FromStr;

use shakmaty::fen::Fen;
use shakmaty::{CastlingMode, Chess};

use super::store_nodes::{Tag, TreeError};

/// The standard starting position in FEN notation.
pub const INITIAL_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

/// The position a game starts from, with the castling rules it uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StartPosition {
    fen: String,
    position: Chess,
    castling_mode: CastlingMode,
    standard: bool,
}

impl StartPosition {
    /// The ordinary initial chess position.
    pub fn standard() -> Self {
        let position = Chess::new();
        Self {
            fen: INITIAL_FEN.to_owned(),
            position,
            castling_mode: CastlingMode::Standard,
            standard: true,
        }
    }

    /// Parses a FEN and detects whether standard or Chess960 castling applies.
    ///
    /// # Errors
    ///
    /// Returns [`TreeError::InvalidFen`] when the FEN is not a playable
    /// standard chess position.
    pub fn from_fen(fen: &str) -> Result<Self, TreeError> {
        let trimmed = fen.trim();
        let parsed = Fen::from_str(trimmed).map_err(|_| TreeError::InvalidFen(trimmed.into()))?;
        let mode = CastlingMode::detect(parsed.as_setup());
        Self::build(trimmed, &parsed, mode)
    }

    /// Parses a FEN with an explicit castling mode.
    ///
    /// # Errors
    ///
    /// Returns [`TreeError::InvalidFen`] when the FEN is not a playable
    /// position under `mode`.
    pub fn from_fen_with_mode(fen: &str, mode: CastlingMode) -> Result<Self, TreeError> {
        let trimmed = fen.trim();
        let parsed = Fen::from_str(trimmed).map_err(|_| TreeError::InvalidFen(trimmed.into()))?;
        Self::build(trimmed, &parsed, mode)
    }

    fn build(trimmed: &str, parsed: &Fen, mode: CastlingMode) -> Result<Self, TreeError> {
        let position = parsed
            .clone()
            .into_position::<Chess>(mode)
            .map_err(|_| TreeError::InvalidFen(trimmed.to_owned()))?;
        let standard = mode == CastlingMode::Standard && parsed.as_setup() == &initial_setup();
        Ok(Self {
            fen: if standard {
                INITIAL_FEN.to_owned()
            } else {
                trimmed.to_owned()
            },
            position,
            castling_mode: mode,
            standard,
        })
    }

    /// The FEN this position was built from.
    pub fn fen(&self) -> &str {
        &self.fen
    }

    /// The starting position.
    pub fn position(&self) -> &Chess {
        &self.position
    }

    /// The castling rules used for this game.
    pub const fn castling_mode(&self) -> CastlingMode {
        self.castling_mode
    }

    /// Whether this is the ordinary initial position with standard castling.
    pub const fn is_standard(&self) -> bool {
        self.standard
    }

    pub(crate) fn needs_variant_tag(&self) -> bool {
        if self.standard {
            return false;
        }
        let detected = Fen::from_str(&self.fen)
            .ok()
            .map(|fen| CastlingMode::detect(fen.as_setup()));
        detected != Some(self.castling_mode)
    }

    pub(crate) fn tags_for_writing(&self) -> Vec<Tag> {
        if self.standard {
            return Vec::new();
        }
        let mut tags = vec![Tag::new("SetUp", "1"), Tag::new("FEN", &self.fen)];
        if self.needs_variant_tag() {
            tags.push(Tag::new("Variant", "Chess960"));
        }
        tags
    }

    pub(crate) fn ensure_tags(&self, tags: &mut Vec<Tag>) {
        for tag in self.tags_for_writing() {
            if tags.iter().any(|present| present.name == tag.name) {
                continue;
            }
            if tag.name == "SetUp" {
                let position = tags
                    .iter()
                    .position(|present| present.name == "FEN")
                    .unwrap_or(tags.len());
                tags.insert(position, tag);
            } else {
                tags.push(tag);
            }
        }
    }
}

impl Default for StartPosition {
    fn default() -> Self {
        Self::standard()
    }
}

fn initial_setup() -> shakmaty::Setup {
    shakmaty::Setup::initial()
}
