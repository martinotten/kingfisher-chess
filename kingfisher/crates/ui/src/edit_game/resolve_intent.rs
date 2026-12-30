//! Board move and shape intents of the game editor.

use gpui::{App, Context, WeakEntity, Window};
use kingfisher_app::edit_game::PlayChoice;
use kingfisher_domain::edit_tree::Edit;
use kingfisher_domain::game_tree::Step;
use shakmaty::Move;

use super::EditGameView;
use super::read_shapes::{drawn_shape, node_shape_list, toggle_shape};
use crate::enter_move::Intent;

#[derive(Clone, Copy)]
struct ShapeInput {
    from: shakmaty::Square,
    to: Option<shakmaty::Square>,
    color: crate::draw_board::ShapeColor,
}

pub(super) fn request_intent(
    weak: &WeakEntity<EditGameView>,
    intent: Intent,
    window: &mut Window,
    cx: &mut App,
) {
    let weak = weak.clone();
    window.defer(cx, move |window, cx| {
        deliver_intent(&weak, intent, window, cx);
    });
}

fn deliver_intent(
    weak: &WeakEntity<EditGameView>,
    intent: Intent,
    window: &mut Window,
    cx: &mut App,
) {
    let Some(entity) = weak.upgrade() else {
        return;
    };
    entity.update(cx, |view, cx| view.handle_intent(&intent, window, cx));
}

impl EditGameView {
    pub(super) fn handle_intent(
        &mut self,
        intent: &Intent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match *intent {
            Intent::Move(mv) => self.play_board_move(mv, cx),
            Intent::DrawCircle { square, color } => self.toggle_drawn_shape(
                ShapeInput {
                    from: square,
                    to: None,
                    color,
                },
                cx,
            ),
            Intent::DrawArrow { from, to, color } => self.toggle_drawn_shape(
                ShapeInput {
                    from,
                    to: Some(to),
                    color,
                },
                cx,
            ),
            Intent::QueuePremove(_) => {}
        }
    }

    fn play_board_move(&mut self, mv: Move, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return;
        };
        let children = snapshot.tree.children(snapshot.selected).unwrap_or(&[]);
        let next_step = children
            .first()
            .and_then(|child| snapshot.tree.node(*child))
            .and_then(|node| node.step());
        let choice = if next_step.is_some() && next_step != Some(Step::Move(mv)) {
            PlayChoice::NewVariation
        } else {
            PlayChoice::NewMainLine
        };
        self.context_menu = None;
        self.can_redo = false;
        self.update_game(cx, |game| {
            drop(game.play_move(mv, choice));
        });
    }

    fn toggle_drawn_shape(&mut self, input: ShapeInput, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return;
        };
        let node_id = snapshot.selected;
        let Some(node) = snapshot.tree.node(node_id) else {
            return;
        };
        let Some(shape) = drawn_shape(input.from, input.to, input.color) else {
            return;
        };
        let mut shapes = node_shape_list(node);
        toggle_shape(&mut shapes, shape);
        self.can_redo = false;
        self.update_game(cx, |game| {
            drop(game.apply(Edit::SetShapes {
                node: node_id,
                shapes: shapes.clone(),
            }));
        });
    }
}
