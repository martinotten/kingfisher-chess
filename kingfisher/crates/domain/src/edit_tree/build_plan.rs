use crate::game_tree::{
    GameTree, Glyph, NodeId, Outcome, StartPosition, Step, Tag, is_escape_unread,
};

use super::apply_change::Change;
use super::format_shapes::{extract_markups, replace_shapes};
use super::{Edit, EditError, Shape};

#[derive(Clone, Copy)]
pub(super) enum SelectionPlan {
    Keep,
    Node(NodeId),
}

pub(super) struct Planned {
    pub(super) changes: Vec<Change>,
    pub(super) selection: SelectionPlan,
    pub(super) created: Option<NodeId>,
    pub(super) merge_node: Option<NodeId>,
}

impl Planned {
    fn keep(changes: Vec<Change>) -> Self {
        Self {
            changes,
            selection: SelectionPlan::Keep,
            created: None,
            merge_node: None,
        }
    }
}

pub(super) fn build_plan(
    tree: &GameTree,
    selected: NodeId,
    edit: Edit,
) -> Result<Planned, EditError> {
    match edit {
        Edit::Play(step) => plan_play(tree, selected, step),
        Edit::SetComment { node, text } => plan_set_comment(tree, node, &text),
        Edit::ToggleGlyph { node, glyph } => plan_toggle_glyph(tree, node, glyph),
        Edit::SetShapes { node, shapes } => plan_set_shapes(tree, node, &shapes),
        Edit::Promote(node) => plan_promote(tree, node),
        Edit::MakeMain(node) => plan_make_main(tree, node),
        Edit::Delete(node) => plan_delete(tree, selected, node),
        Edit::SetTag { name, value } => plan_set_tag(tree, &name, &value),
        Edit::RemoveTag { name } => plan_remove_tag(tree, &name),
        Edit::SetOutcome(outcome) => plan_set_outcome(tree, outcome),
        Edit::ReplaceStart(start) => plan_replace_start(tree, start),
        Edit::Attach {
            parent,
            slot,
            branch,
        } => plan_attach(tree, parent, slot, branch),
    }
}

fn require_node(tree: &GameTree, node: NodeId) -> Result<&crate::game_tree::Node, EditError> {
    tree.node(node).ok_or(EditError::UnknownNode(node))
}

fn plan_play(tree: &GameTree, selected: NodeId, step: Step) -> Result<Planned, EditError> {
    let parent = require_node(tree, selected)?;
    if let Some(existing) = parent
        .children()
        .iter()
        .copied()
        .find(|child| tree.node(*child).and_then(|n| n.step()) == Some(step))
    {
        return Ok(Planned {
            changes: Vec::new(),
            selection: SelectionPlan::Node(existing),
            created: None,
            merge_node: None,
        });
    }
    let new_id = NodeId(tree.next_id);
    let mut changes = Vec::new();
    absorb_unread_changes(tree, selected, &mut changes)?;
    changes.push(Change::AddStep {
        parent: selected,
        step,
    });
    Ok(Planned {
        changes,
        selection: SelectionPlan::Node(new_id),
        created: Some(new_id),
        merge_node: None,
    })
}

fn replacement_comments(old: &[String], text: &str) -> Vec<String> {
    let markups: Vec<String> = old
        .iter()
        .flat_map(|comment| extract_markups(comment))
        .collect();
    if text.contains("[%") || markups.is_empty() {
        return if text.is_empty() {
            Vec::new()
        } else {
            vec![text.to_string()]
        };
    }
    let markup = markups.join(" ");
    if text.is_empty() {
        vec![markup]
    } else {
        vec![format!("{markup} {text}")]
    }
}

fn plan_set_comment(tree: &GameTree, node: NodeId, text: &str) -> Result<Planned, EditError> {
    let node_ref = require_node(tree, node)?;
    let comments = replacement_comments(node_ref.comments(), text);
    if comments == node_ref.comments() {
        return Ok(Planned::keep(Vec::new()));
    }
    let mut plan = Planned::keep(vec![Change::Comments {
        node,
        starting: false,
        comments,
    }]);
    plan.merge_node = Some(node);
    Ok(plan)
}

fn plan_toggle_glyph(tree: &GameTree, node: NodeId, glyph: Glyph) -> Result<Planned, EditError> {
    let node_ref = require_node(tree, node)?;
    let mut glyphs = node_ref.glyphs().to_vec();
    if glyphs.contains(&glyph) {
        glyphs.retain(|item| *item != glyph);
    } else {
        remove_glyph_group(&mut glyphs, glyph);
        glyphs.push(glyph);
        glyphs.sort_unstable();
    }
    Ok(Planned::keep(vec![Change::Glyphs { node, glyphs }]))
}

fn remove_glyph_group(glyphs: &mut Vec<Glyph>, glyph: Glyph) {
    let number = glyph.0;
    let in_group = |item: u8| match number {
        1..=6 => (1..=6).contains(&item),
        10 | 13..=19 => matches!(item, 10 | 13..=19),
        _ => false,
    };
    glyphs.retain(|item| !in_group(item.0));
}

fn plan_set_shapes(tree: &GameTree, node: NodeId, shapes: &[Shape]) -> Result<Planned, EditError> {
    let node_ref = require_node(tree, node)?;
    let comments = replace_shapes(node_ref.comments(), shapes);
    if comments == node_ref.comments() {
        return Ok(Planned::keep(Vec::new()));
    }
    Ok(Planned::keep(vec![Change::Comments {
        node,
        starting: false,
        comments,
    }]))
}

fn normalize_comments_changes(
    tree: &GameTree,
    node: NodeId,
    changes: &mut Vec<Change>,
) -> Result<(), EditError> {
    let node_ref = require_node(tree, node)?;
    if node_ref.starting_comments().is_empty() {
        return Ok(());
    }
    let mut merged = node_ref.starting_comments().to_vec();
    merged.extend(node_ref.comments().iter().cloned());
    changes.push(Change::Comments {
        node,
        starting: true,
        comments: Vec::new(),
    });
    changes.push(Change::Comments {
        node,
        starting: false,
        comments: merged,
    });
    Ok(())
}

fn promote_changes(
    tree: &GameTree,
    parent: NodeId,
    child: NodeId,
    changes: &mut Vec<Change>,
) -> Result<(), EditError> {
    let parent_ref = require_node(tree, parent)?;
    if parent_ref.children().first() == Some(&child) {
        return Ok(());
    }
    let mut children = parent_ref.children().to_vec();
    children.retain(|id| *id != child);
    children.insert(0, child);
    changes.push(Change::Children { parent, children });
    normalize_comments_changes(tree, child, changes)
}

fn plan_promote(tree: &GameTree, node: NodeId) -> Result<Planned, EditError> {
    let node_ref = require_node(tree, node)?;
    let parent = node_ref.parent().ok_or(EditError::RootNotRemovable)?;
    let mut changes = Vec::new();
    promote_changes(tree, parent, node, &mut changes)?;
    Ok(Planned::keep(changes))
}

fn plan_make_main(tree: &GameTree, node: NodeId) -> Result<Planned, EditError> {
    let path = tree.path_to(node).ok_or(EditError::UnknownNode(node))?;
    let mut changes = Vec::new();
    for (parent, child) in path.iter().zip(path.iter().skip(1)) {
        promote_changes(tree, *parent, *child, &mut changes)?;
    }
    Ok(Planned::keep(changes))
}

fn is_inside(tree: &GameTree, node: NodeId, ancestor: NodeId) -> bool {
    let mut current = Some(node);
    while let Some(id) = current {
        if id == ancestor {
            return true;
        }
        current = tree.node(id).and_then(|item| item.parent());
    }
    false
}

fn plan_delete(tree: &GameTree, selected: NodeId, node: NodeId) -> Result<Planned, EditError> {
    let node_ref = require_node(tree, node)?;
    let parent = node_ref.parent().ok_or(EditError::RootNotRemovable)?;
    let selection = if is_inside(tree, selected, node) {
        SelectionPlan::Node(parent)
    } else {
        SelectionPlan::Keep
    };
    Ok(Planned {
        changes: vec![Change::Remove { node }],
        selection,
        created: None,
        merge_node: None,
    })
}

fn valid_tag_name(name: &str) -> bool {
    let mut chars = name.chars();
    let first_ok = chars.next().is_some_and(|ch| ch.is_ascii_alphabetic());
    first_ok
        && chars
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '+' | '#' | '=' | ':' | '-'))
}

fn is_start_tag(name: &str) -> bool {
    matches!(name, "SetUp" | "FEN" | "Variant")
}

fn plan_set_tag(tree: &GameTree, name: &str, value: &str) -> Result<Planned, EditError> {
    if !valid_tag_name(name) {
        return Err(EditError::InvalidTagName(name.to_string()));
    }
    if is_start_tag(name) {
        return Err(EditError::StartTag);
    }
    if name == "Result" {
        let outcome =
            Outcome::from_token(value).ok_or_else(|| EditError::InvalidTagValue(value.into()))?;
        return plan_set_result_value(tree, outcome);
    }
    let mut tags = tree.tags().to_vec();
    if value.is_empty() {
        tags.retain(|tag| tag.name != name);
    } else if let Some(tag) = tags.iter_mut().find(|tag| tag.name == name) {
        tag.value = value.to_string();
    } else {
        tags.push(Tag::new(name, value));
    }
    tags_change_if_different(tree, tags, tree.outcome())
}

fn plan_remove_tag(tree: &GameTree, name: &str) -> Result<Planned, EditError> {
    if is_start_tag(name) {
        return Err(EditError::StartTag);
    }
    let mut tags = tree.tags().to_vec();
    tags.retain(|tag| tag.name != name);
    tags_change_if_different(tree, tags, tree.outcome())
}

fn plan_set_outcome(tree: &GameTree, outcome: Outcome) -> Result<Planned, EditError> {
    plan_set_result_value(tree, outcome)
}

fn plan_set_result_value(tree: &GameTree, outcome: Outcome) -> Result<Planned, EditError> {
    let mut tags = tree.tags().to_vec();
    if let Some(tag) = tags.iter_mut().find(|tag| tag.name == "Result") {
        tag.value = outcome.as_str().to_string();
    } else {
        tags.push(Tag::new("Result", outcome.as_str()));
    }
    tags_change_if_different(tree, tags, outcome)
}

fn tags_change_if_different(
    tree: &GameTree,
    tags: Vec<Tag>,
    outcome: Outcome,
) -> Result<Planned, EditError> {
    if tags == tree.tags() && outcome == tree.outcome() {
        return Ok(Planned::keep(Vec::new()));
    }
    Ok(Planned::keep(vec![Change::Tags { tags, outcome }]))
}

fn tags_after_replace_start(old: &[Tag], start: &StartPosition) -> Vec<Tag> {
    let mut tags = old.to_vec();
    tags.retain(|tag| !matches!(tag.name.as_str(), "SetUp" | "FEN" | "Variant"));
    if start.is_standard() {
        return tags;
    }
    tags.extend(start.tags_for_writing());
    tags
}

fn plan_replace_start(tree: &GameTree, start: StartPosition) -> Result<Planned, EditError> {
    let tags = tags_after_replace_start(tree.tags(), &start);
    let mut changes = Vec::new();
    if tags != tree.tags() {
        changes.push(Change::Tags {
            tags,
            outcome: tree.outcome(),
        });
    }
    changes.push(Change::Start { start });
    Ok(Planned {
        changes,
        selection: SelectionPlan::Node(NodeId::root()),
        created: None,
        merge_node: None,
    })
}

fn absorb_unread_changes(
    tree: &GameTree,
    node: NodeId,
    changes: &mut Vec<Change>,
) -> Result<(), EditError> {
    let node_ref = require_node(tree, node)?;
    if node_ref.unread().is_empty() || is_escape_unread(node_ref.unread()) {
        return Ok(());
    }
    let mut comments = node_ref.comments().to_vec();
    comments.push(node_ref.unread().to_string());
    changes.push(Change::Unread {
        node,
        unread: String::new(),
    });
    changes.push(Change::Comments {
        node,
        starting: false,
        comments,
    });
    Ok(())
}

fn plan_attach(
    tree: &GameTree,
    parent: NodeId,
    slot: usize,
    branch: crate::game_tree::RemovedBranch,
) -> Result<Planned, EditError> {
    require_node(tree, parent)?;
    let root = branch.root();
    let mut branch = branch;
    branch.parent = parent;
    branch.slot = slot;
    let mut changes = Vec::new();
    absorb_unread_changes(tree, parent, &mut changes)?;
    changes.push(Change::Restore {
        branch: Box::new(branch),
    });
    Ok(Planned {
        changes,
        selection: SelectionPlan::Keep,
        created: Some(root),
        merge_node: None,
    })
}
