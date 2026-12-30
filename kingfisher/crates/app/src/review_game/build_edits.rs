//! Turns a finished game report into editable tree commands.

use std::collections::BTreeMap;

use kingfisher_domain::edit_tree::Edit;
use kingfisher_domain::game_tree::{GameTree, Glyph, NodeId, RemovedBranch, Step};
use kingfisher_domain::position_score::Score;
use kingfisher_domain::rate_moves::MoveQuality;
use kingfisher_domain::read_comment::{read, set_eval};
use shakmaty::Move as ChessMove;

use super::build_report::{MoveReport, OpeningExit};
use super::describe_review::{ReviewOptions, ReviewRequest};
use super::read_engine_lines::PositionEvaluation;
use super::read_mainline::MainlineData;

const NOVELTY_GLYPH: Glyph = Glyph(146);
const MAX_VARIATION_PLIES: usize = 10;

/// Everything a report produces for the edit builder.
pub(super) struct EditInput<'a> {
    pub(super) request: &'a ReviewRequest,
    pub(super) data: &'a MainlineData,
    pub(super) analyses: &'a BTreeMap<usize, PositionEvaluation>,
    pub(super) moves: &'a [MoveReport],
    pub(super) opening_left: Option<OpeningExit>,
}

/// Builds the edit list for a game report snapshot.
pub(super) fn build_edits(input: &EditInput<'_>) -> Vec<Edit> {
    let mut builder = EditBuilder {
        options: input.request.options,
        input,
        glyphs: BTreeMap::new(),
        slots: BTreeMap::new(),
        scratch: input.request.tree.clone(),
        edits: Vec::new(),
    };
    builder.add_moves();
    if builder.options.compare_with_book
        && let Some(exit) = input.opening_left
    {
        builder.add_novelty(exit);
    }
    builder.edits
}

struct EditBuilder<'a, 'b> {
    options: ReviewOptions,
    input: &'a EditInput<'b>,
    glyphs: BTreeMap<NodeId, Vec<Glyph>>,
    slots: BTreeMap<NodeId, usize>,
    scratch: GameTree,
    edits: Vec<Edit>,
}

impl EditBuilder<'_, '_> {
    fn add_moves(&mut self) {
        for (index, report) in self.input.moves.iter().enumerate() {
            self.add_quality(report);
            self.add_move_evaluation(report);
            self.add_move_variation(index, report);
        }
    }

    fn add_quality(&mut self, report: &MoveReport) {
        if self.options.only_mark_mistakes
            && !matches!(
                report.quality,
                Some(MoveQuality::Mistake | MoveQuality::Blunder)
            )
        {
            return;
        }
        let node = report.node;
        let desired = report.quality.map(MoveQuality::glyph);
        let mut current = self.glyphs.get(&node).cloned().unwrap_or_else(|| {
            self.input
                .request
                .tree
                .node(node)
                .map(|item| item.glyphs().to_vec())
                .unwrap_or_default()
        });
        let has_quality = current.iter().any(|glyph| is_quality_glyph(*glyph));
        if !self.options.overwrite_earlier_marks && has_quality {
            return;
        }
        self.remove_stale_quality(node, &mut current, desired);
        if let Some(glyph) = desired
            && !current.contains(&glyph)
        {
            current.retain(|item| !is_quality_glyph(*item));
            current.push(glyph);
            current.sort_unstable();
            self.edits.push(Edit::ToggleGlyph { node, glyph });
        }
        self.glyphs.insert(node, current);
    }

    fn remove_stale_quality(
        &mut self,
        node: NodeId,
        current: &mut Vec<Glyph>,
        desired: Option<Glyph>,
    ) {
        if !self.options.overwrite_earlier_marks {
            return;
        }
        let stale: Vec<Glyph> = current
            .iter()
            .copied()
            .filter(|glyph| is_quality_glyph(*glyph) && Some(*glyph) != desired)
            .collect();
        for glyph in stale {
            current.retain(|item| *item != glyph);
            self.edits.push(Edit::ToggleGlyph { node, glyph });
        }
    }

    fn add_move_evaluation(&mut self, report: &MoveReport) {
        if !self.options.add_evaluations || report.is_null {
            return;
        }
        if let Some(score) = report.score_after {
            self.add_evaluation(report.node, score);
        }
    }

    fn add_evaluation(&mut self, node: NodeId, score: Score) {
        let comments = self
            .input
            .request
            .tree
            .node(node)
            .map(|item| item.comments().to_vec())
            .unwrap_or_default();
        let existing = comments.iter().any(|comment| read(comment).eval.is_some());
        if !(existing && !self.options.overwrite_earlier_marks) {
            let text = update_eval_comment(&comments, score, existing);
            self.edits.push(Edit::SetComment { node, text });
        }
    }

    fn add_move_variation(&mut self, index: usize, report: &MoveReport) {
        if !self.options.add_better_variation || !self.wants_variation(report) {
            return;
        }
        let target = self.input.data.nodes.get(index).copied().zip(
            self.input
                .analyses
                .get(&index)
                .and_then(PositionEvaluation::best_line),
        );
        let Some((parent, line)) = target else {
            return;
        };
        self.add_variation(parent, line.moves.as_slice());
    }

    fn wants_variation(&self, report: &MoveReport) -> bool {
        if report.is_null {
            return false;
        }
        match report.quality {
            Some(MoveQuality::Mistake | MoveQuality::Blunder) => true,
            Some(MoveQuality::Dubious) if !self.options.only_mark_mistakes => true,
            _ => false,
        }
    }

    fn add_novelty(&mut self, exit: OpeningExit) {
        let node = self
            .input
            .data
            .nodes
            .get(exit.ply + 1)
            .copied()
            .unwrap_or_else(NodeId::root);
        let mut glyphs = self.glyphs.remove(&node).unwrap_or_default();
        if !glyphs.contains(&NOVELTY_GLYPH) {
            glyphs.push(NOVELTY_GLYPH);
            glyphs.sort_unstable();
            self.edits.push(Edit::ToggleGlyph {
                node,
                glyph: NOVELTY_GLYPH,
            });
        }
        self.glyphs.insert(node, glyphs);
    }

    fn add_variation(&mut self, parent: NodeId, moves: &[ChessMove]) {
        let Some(branch) = build_branch(&mut self.scratch, parent, moves) else {
            return;
        };
        let slot = self.slots.entry(parent).or_insert_with(|| {
            self.input
                .request
                .tree
                .children(parent)
                .map_or(0, <[NodeId]>::len)
        });
        let attach_slot = *slot;
        *slot += 1;
        self.edits.push(Edit::Attach {
            parent,
            slot: attach_slot,
            branch,
        });
    }
}

fn is_quality_glyph(glyph: Glyph) -> bool {
    MoveQuality::from_glyph(glyph).is_some()
}

pub(super) fn update_eval_comment(comments: &[String], score: Score, existing: bool) -> String {
    let mut updated = comments.to_vec();
    if existing {
        for comment in updated
            .iter_mut()
            .filter(|comment| read(comment).eval.is_some())
        {
            *comment = set_eval(comment, Some(score));
        }
    } else {
        let token = set_eval("", Some(score));
        match updated.first_mut() {
            Some(first) if !first.is_empty() => *first = format!("{token} {first}"),
            Some(first) => *first = token,
            None => updated.push(token),
        }
    }
    updated
        .into_iter()
        .filter(|comment| !comment.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn build_branch(
    scratch: &mut GameTree,
    parent: NodeId,
    moves: &[ChessMove],
) -> Option<RemovedBranch> {
    let mut current = parent;
    let mut first = None;
    for mv in moves.iter().take(MAX_VARIATION_PLIES) {
        let step = Step::Move(*mv);
        if has_child(scratch, current, step) {
            break;
        }
        let child = scratch.add_step(current, step).ok()?;
        first.get_or_insert(child);
        current = child;
    }
    let first = first?;
    scratch.remove(first).ok()
}

fn has_child(tree: &GameTree, node: NodeId, step: Step) -> bool {
    tree.children(node).is_some_and(|children| {
        children.iter().any(|child| {
            tree.node(*child)
                .and_then(|item| item.step())
                .is_some_and(|existing| existing == step)
        })
    })
}
