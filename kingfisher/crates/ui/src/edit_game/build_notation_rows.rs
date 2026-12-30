//! Turns the flat notation list into drawable rows with collapsed variations.

use std::collections::HashSet;

use kingfisher_app::edit_game::NotationItem;
use kingfisher_domain::game_tree::{Glyph, NodeId, Outcome};
use kingfisher_domain::read_comment::comment_text;
use shakmaty::Color;

/// One drawable line of the move list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct NotationRow {
    /// What the line shows.
    pub kind: RowKind,
    /// Indentation level.
    pub depth: usize,
    /// Node the line belongs to, when any.
    pub node: Option<NodeId>,
    /// Whether a variation header is collapsed.
    pub collapsed: bool,
}

/// One move cell inside a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct MoveCell {
    /// Node reached by the move.
    pub node: NodeId,
    /// Move number.
    pub number: u32,
    /// Side that played the move.
    pub side: Color,
    /// Standard algebraic notation.
    pub san: String,
    /// Numeric annotation glyphs.
    pub glyphs: Vec<Glyph>,
}

/// The contents of one move-list line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum RowKind {
    /// An alternative variation toggle.
    VariationStart,
    /// One or two inline moves of a line.
    Move {
        /// Move cells in display order.
        moves: Vec<MoveCell>,
    },
    /// A readable comment line.
    Comment(String),
    /// The game result.
    Result(Outcome),
    /// Text that could not be understood.
    Unread(String),
}

/// Builds the visible rows for a notation list and collapsed variation set.
pub(super) fn build_rows(items: &[NotationItem], collapsed: &HashSet<NodeId>) -> Vec<NotationRow> {
    RowBuilder::new(collapsed).run(items)
}

struct RowBuilder<'a> {
    rows: Vec<NotationRow>,
    collapsed: &'a HashSet<NodeId>,
    skip_depth: Option<usize>,
}

impl<'a> RowBuilder<'a> {
    fn new(collapsed: &'a HashSet<NodeId>) -> Self {
        Self {
            rows: Vec::new(),
            collapsed,
            skip_depth: None,
        }
    }

    fn run(mut self, items: &[NotationItem]) -> Vec<NotationRow> {
        for item in items {
            if let Some(depth) = self.skip_depth {
                self.skip_depth = skip_variation(item, depth);
                continue;
            }
            self.push_item(item);
        }
        self.rows
    }

    fn push_item(&mut self, item: &NotationItem) {
        match item {
            NotationItem::VariationStart { depth, node } => {
                self.push_variation_start(*depth, *node);
            }
            NotationItem::Move {
                node,
                depth,
                number,
                side,
                san,
                glyphs,
            } => self.push_move(
                MoveCell {
                    node: *node,
                    number: *number,
                    side: *side,
                    san: san.clone(),
                    glyphs: glyphs.clone(),
                },
                *depth,
            ),
            NotationItem::Comment { node, depth, text } => self.push_comment(*node, *depth, text),
            NotationItem::Result(outcome) => self.rows.push(NotationRow {
                kind: RowKind::Result(*outcome),
                depth: 0,
                node: None,
                collapsed: false,
            }),
            NotationItem::Unread { node, depth, text } => self.push_unread(*node, *depth, text),
            NotationItem::VariationEnd { .. } => {}
        }
    }

    fn push_variation_start(&mut self, depth: usize, node: NodeId) {
        let is_collapsed = self.collapsed.contains(&node);
        self.rows.push(NotationRow {
            kind: RowKind::VariationStart,
            depth,
            node: Some(node),
            collapsed: is_collapsed,
        });
        if is_collapsed {
            self.skip_depth = Some(depth);
        }
    }

    fn push_move(&mut self, cell: MoveCell, depth: usize) {
        if self.append_second_move(depth, &cell) {
            return;
        }
        let node = cell.node;
        self.rows.push(NotationRow {
            kind: RowKind::Move { moves: vec![cell] },
            depth,
            node: Some(node),
            collapsed: false,
        });
    }

    fn append_second_move(&mut self, depth: usize, cell: &MoveCell) -> bool {
        let Some(last) = self.rows.last_mut() else {
            return false;
        };
        if last.depth != depth || cell.side != Color::Black {
            return false;
        }
        let RowKind::Move { moves } = &mut last.kind else {
            return false;
        };
        let Some(first) = moves.first() else {
            return false;
        };
        if moves.len() != 1 || first.side != Color::White || first.number != cell.number {
            return false;
        }
        moves.push(cell.clone());
        true
    }

    fn push_comment(&mut self, node: NodeId, depth: usize, text: &str) {
        let readable = comment_text(text);
        let normalized = readable.split_whitespace().collect::<Vec<_>>().join(" ");
        if normalized.is_empty() {
            return;
        }
        self.rows.push(NotationRow {
            kind: RowKind::Comment(normalized),
            depth,
            node: Some(node),
            collapsed: false,
        });
    }

    fn push_unread(&mut self, node: NodeId, depth: usize, text: &str) {
        if text.is_empty() {
            return;
        }
        self.rows.push(NotationRow {
            kind: RowKind::Unread(text.to_owned()),
            depth,
            node: Some(node),
            collapsed: false,
        });
    }
}

fn skip_variation(item: &NotationItem, depth: usize) -> Option<usize> {
    match item {
        NotationItem::VariationEnd { depth: end } if *end == depth => None,
        _ => Some(depth),
    }
}

pub(super) fn build_row_index(rows: &[NotationRow]) -> std::collections::HashMap<NodeId, usize> {
    let mut index = std::collections::HashMap::new();
    for (position, row) in rows.iter().enumerate() {
        if let RowKind::Move { moves } = &row.kind {
            for cell in moves {
                index.entry(cell.node).or_insert(position);
            }
        }
    }
    index
}

#[cfg(test)]
mod tests {
    use super::*;
    use kingfisher_domain::game_tree::Outcome;

    fn move_item(side: Color, number: u32) -> NotationItem {
        NotationItem::Move {
            node: NodeId::root(),
            depth: 0,
            number,
            side,
            san: "x".into(),
            glyphs: Vec::new(),
        }
    }

    #[test]
    fn unmatched_black_moves_and_empty_unread_text_are_handled() {
        let collapsed = HashSet::new();
        let rows = build_rows(
            &[
                move_item(Color::White, 1),
                move_item(Color::Black, 2),
                NotationItem::Unread {
                    node: NodeId::root(),
                    depth: 0,
                    text: String::new(),
                },
                NotationItem::Result(Outcome::Draw),
            ],
            &collapsed,
        );
        assert_eq!(rows.len(), 3);
        assert!(matches!(&rows[0].kind, RowKind::Move { moves } if moves.len() == 1));
        assert!(matches!(&rows[1].kind, RowKind::Move { moves } if moves.len() == 1));
        let rows = build_rows(
            &[
                NotationItem::VariationStart {
                    depth: 0,
                    node: NodeId::root(),
                },
                move_item(Color::White, 1),
            ],
            &collapsed,
        );
        assert!(matches!(rows[0].kind, RowKind::VariationStart));
    }

    #[test]
    fn move_pairing_rejects_mismatched_columns_and_nested_collapse_keeps_skipping() {
        let collapsed = HashSet::new();
        let rows = build_rows(
            &[
                move_item(Color::White, 1),
                move_item(Color::Black, 2),
                move_item(Color::Black, 1),
            ],
            &collapsed,
        );
        assert_eq!(rows.len(), 3);
        let item = |side, depth, number| NotationItem::Move {
            node: NodeId::root(),
            depth,
            number,
            side,
            san: "x".into(),
            glyphs: Vec::new(),
        };
        let rows = build_rows(
            &[item(Color::White, 0, 1), item(Color::Black, 1, 1)],
            &collapsed,
        );
        assert_eq!(rows.len(), 2);
        let rows = build_rows(
            &[item(Color::Black, 0, 1), item(Color::White, 0, 1)],
            &collapsed,
        );
        assert_eq!(rows.len(), 2);

        let root = NodeId::root();
        let collapsed = HashSet::from([root]);
        let rows = build_rows(
            &[
                NotationItem::VariationStart {
                    depth: 0,
                    node: root,
                },
                NotationItem::VariationEnd { depth: 1 },
                item(Color::White, 0, 1),
                NotationItem::VariationEnd { depth: 0 },
                item(Color::White, 0, 1),
            ],
            &collapsed,
        );
        assert_eq!(rows.len(), 2);
        assert!(matches!(rows[0].kind, RowKind::VariationStart));
        assert!(matches!(&rows[1].kind, RowKind::Move { moves } if moves.len() == 1));
    }

    #[test]
    fn duplicate_black_moves_never_pair_into_one_line() {
        let collapsed = HashSet::new();
        let rows = build_rows(
            &[move_item(Color::Black, 1), move_item(Color::Black, 1)],
            &collapsed,
        );
        assert_eq!(rows.len(), 2);
        assert!(matches!(&rows[0].kind, RowKind::Move { moves } if moves.len() == 1));
        assert!(matches!(&rows[1].kind, RowKind::Move { moves } if moves.len() == 1));
    }
}
