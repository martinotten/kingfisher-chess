use shakmaty::san::SanPlus;
use shakmaty::{Chess, Color, Position};

use super::PgnOptions;
use super::format_comment;
use super::write_tokens::TokenWriter;
use crate::game_tree::{GameTree, Node, NodeId, Step, Tag};

pub(super) fn format_pgn(tree: &GameTree, options: PgnOptions) -> String {
    let mut output = String::new();
    let tags = effective_tags(tree);
    write_tags(&mut output, &tags);
    let root = tree.root();
    let root_node = tree.node(root);
    if tree.movetext_unread {
        output.push_str(root_node.map_or("", Node::unread));
        return output;
    }
    let mut formatter = Formatter {
        tree,
        options,
        writer: TokenWriter::new(),
    };
    if let Some(root_node) = root_node {
        formatter.write_details(root, None, false);
        write_unread(&mut formatter.writer, root_node.unread());
    }
    formatter.run(vec![Action::Children {
        parent: root,
        line_start: true,
    }]);
    formatter.writer.token(tree.outcome().as_str());
    output.push_str(&formatter.writer.into_string());
    output
}

pub(super) fn effective_tags(tree: &GameTree) -> Vec<Tag> {
    let mut tags = tree.tags().to_vec();
    tree.start().ensure_tags(&mut tags);
    tags
}

pub(super) fn write_tags(output: &mut String, tags: &[Tag]) {
    for tag in tags {
        output.push('[');
        output.push_str(&tag.name);
        output.push_str(" \"");
        escape_tag_value(output, &tag.value);
        output.push_str("\"]\n");
    }
    if !tags.is_empty() {
        output.push('\n');
    }
}

fn escape_tag_value(output: &mut String, value: &str) {
    for ch in value.chars() {
        match ch {
            '\\' | '"' => {
                output.push('\\');
                output.push(ch);
            }
            '\n' => output.push_str("\\n"),
            '\r' => output.push_str("\\r"),
            _ => output.push(ch),
        }
    }
}

enum Action {
    Children { parent: NodeId, line_start: bool },
    Variation { parent: NodeId, node: NodeId },
    Unread(NodeId),
    CloseParen,
}

struct Formatter<'a> {
    tree: &'a GameTree,
    options: PgnOptions,
    writer: TokenWriter,
}

impl Formatter<'_> {
    fn run(&mut self, mut actions: Vec<Action>) {
        while let Some(action) = actions.pop() {
            match action {
                Action::Children { parent, line_start } => {
                    self.step_children(parent, line_start, &mut actions);
                }
                Action::Variation { parent, node } => {
                    self.writer.open_paren();
                    self.write_details(node, Some(parent), true);
                    actions.push(Action::CloseParen);
                    actions.push(Action::Unread(node));
                    actions.push(Action::Children {
                        parent: node,
                        line_start: false,
                    });
                }
                Action::Unread(node) => self.write_node_unread(node),
                Action::CloseParen => self.writer.close_paren(),
            }
        }
    }

    fn step_children(&mut self, parent: NodeId, line_start: bool, actions: &mut Vec<Action>) {
        let Some((main, alternatives)) = child_list(self.tree, parent) else {
            return;
        };
        self.write_details(main, Some(parent), line_start);
        actions.push(Action::Children {
            parent: main,
            line_start: false,
        });
        actions.push(Action::Unread(main));
        if self.options.variations {
            for alt in alternatives.into_iter().rev() {
                actions.push(Action::Variation { parent, node: alt });
            }
        }
    }

    fn write_node_unread(&mut self, node_id: NodeId) {
        if let Some(node) = self.tree.node(node_id) {
            write_unread(&mut self.writer, node.unread());
        }
    }

    fn write_details(&mut self, node_id: NodeId, parent_id: Option<NodeId>, line_start: bool) {
        let tree = self.tree;
        let options = self.options;
        let Some(node) = tree.node(node_id) else {
            return;
        };
        let parent_pos = parent_id.and_then(|id| tree.node(id)).map(Node::position);
        for comment in node.starting_comments() {
            write_comment(&mut self.writer, comment, options);
        }
        if let Some(step) = node.step() {
            let token = move_token(tree, step, parent_pos, line_start);
            self.writer.token(&token);
        }
        if options.glyphs {
            for glyph in node.glyphs() {
                self.writer.token(&format!("${}", glyph.0));
            }
        }
        for comment in node.comments() {
            write_comment(&mut self.writer, comment, options);
        }
    }
}

fn child_list(tree: &GameTree, parent: NodeId) -> Option<(NodeId, Vec<NodeId>)> {
    let node = tree.node(parent)?;
    let (&main, alternatives) = node.children().split_first()?;
    Some((main, alternatives.to_vec()))
}

fn write_comment(writer: &mut TokenWriter, comment: &str, options: PgnOptions) {
    if let Some(formatted) = format_comment(comment, options) {
        writer.comment(&formatted);
    }
}

fn move_token(tree: &GameTree, step: Step, parent: Option<&Chess>, line_start: bool) -> String {
    let position = parent.unwrap_or_else(|| tree.start().position());
    let san = match step {
        Step::Null => "--".to_string(),
        Step::Move(mv) => SanPlus::from_move(position.clone(), mv).to_string(),
    };
    let fullmove = position.fullmoves().get();
    match position.turn() {
        Color::White => format!("{fullmove}. {san}"),
        Color::Black if line_start => format!("{fullmove}... {san}"),
        Color::Black => san,
    }
}

fn write_unread(writer: &mut TokenWriter, unread: &str) {
    if unread.is_empty() {
        return;
    }
    if unread.starts_with('%') {
        writer.newline();
        writer.push_raw(unread);
        writer.newline();
    } else {
        if !writer.line_empty() {
            writer.push_raw(" ");
        }
        writer.push_raw(unread);
    }
}

#[cfg(test)]
mod tests;
