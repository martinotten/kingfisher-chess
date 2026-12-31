//! Writes a [`GameTree`](crate::game_tree::GameTree) as PGN text.
//!
//! Comments containing `}` cannot be written between braces. They are written
//! as a block of `;` line comments; a comment spanning several lines becomes
//! several consecutive `;` lines, and a blank line separates two such blocks.
//! The parser turns such a block back into one comment, so writing remains
//! lossless for every comment string.

mod format_pgn;
mod write_tokens;

use crate::game_tree::{GameTree, Tag};
use crate::read_comment::extract_markups;

pub use crate::read_comment::comment_text;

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

/// Formats one comment according to the export options.
fn format_comment(comment: &str, options: PgnOptions) -> Option<String> {
    if options.comments && options.extra_markups {
        return Some(comment.to_string());
    }
    if !options.comments && !options.extra_markups {
        return None;
    }
    if options.extra_markups {
        let markups = extract_markups(comment).join(" ");
        (!markups.is_empty()).then_some(markups)
    } else {
        let text = comment_text(comment);
        (!text.is_empty()).then_some(text)
    }
}

/// Serializes `tree` as PGN using `options`.
pub fn write_pgn(tree: &GameTree, options: PgnOptions) -> String {
    format_pgn::format_pgn(tree, options)
}

/// Formats tags as a PGN header including the blank separator line.
pub fn format_tag_header(tags: &[Tag]) -> String {
    let mut output = String::new();
    format_pgn::write_tags(&mut output, tags);
    output
}

/// Formats the effective PGN header of `tree`, including derived start tags.
pub fn format_tree_header(tree: &GameTree) -> String {
    format_tag_header(&format_pgn::effective_tags(tree))
}

#[cfg(test)]
mod tests;
