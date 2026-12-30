//! Writes a [`GameTree`](crate::game_tree::GameTree) as PGN text.
//!
//! Comments containing `}` cannot be written between braces. They are written
//! as a block of `;` line comments; a comment spanning several lines becomes
//! several consecutive `;` lines, and a blank line separates two such blocks.
//! The parser turns such a block back into one comment, so writing remains
//! lossless for every comment string.

mod format_comment;
mod format_pgn;
mod write_tokens;

use crate::game_tree::GameTree;

pub use format_comment::comment_text;

/// Options controlling PGN export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PgnOptions {
    /// Write the readable text of comments.
    pub comments: bool,
    /// Write numeric annotation glyphs.
    pub glyphs: bool,
    /// Write alternative variations.
    pub variations: bool,
    /// Write command markup such as `[%eval ...]` inside comments.
    pub extra_markups: bool,
}

impl Default for PgnOptions {
    fn default() -> Self {
        Self {
            comments: true,
            glyphs: true,
            variations: true,
            extra_markups: true,
        }
    }
}

/// Serializes `tree` as PGN using `options`.
pub fn write_pgn(tree: &GameTree, options: PgnOptions) -> String {
    format_pgn::format_pgn(tree, options)
}

#[cfg(test)]
mod tests;
