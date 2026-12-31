//! Board move and shape intents of the game editor.

use gpui::{App, Context, WeakEntity, Window};
use kingfisher_app::edit_game::PlayChoice;
use kingfisher_domain::edit_tree::{Edit, Shape};
use kingfisher_domain::game_tree::{NodeId, Step};
use shakmaty::Move;

use super::EditGameView;
use super::apply_shapes::{drawn_shape, node_shape_list, toggle_shape};
use super::list_commands::CommandId;
use crate::enter_move::{Intent, WheelStep};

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

pub(super) fn request_step(
    weak: &WeakEntity<EditGameView>,
    step: WheelStep,
    window: &mut Window,
    cx: &mut App,
) {
    let command = match step {
        WheelStep::Back => CommandId::Previous,
        WheelStep::Forward => CommandId::Next,
    };
    let weak = weak.clone();
    window.defer(cx, move |window, cx| {
        let run = |view: &mut EditGameView, cx: &mut Context<EditGameView>| {
            view.execute_command(command, window, cx);
        };
        drop(weak.update(cx, run));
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
        let choice = if next_step.is_some_and(|step| step != Step::Move(mv)) {
            PlayChoice::NewVariation
        } else {
            PlayChoice::NewMainLine
        };
        self.context_menu = None;
        self.update_result(cx, |game| game.play_move(mv, choice).map(|_| ()));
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
        self.set_shapes(node_id, &shapes, cx);
    }

    /// Removes every arrow and marked square of the selected position.
    pub(super) fn clear_shapes(&mut self, cx: &mut Context<Self>) {
        if let Some(node) = self.snapshot.as_ref().map(|snapshot| snapshot.selected) {
            self.set_shapes(node, &[], cx);
        }
    }

    fn set_shapes(&mut self, node: NodeId, shapes: &[Shape], cx: &mut Context<Self>) {
        self.update_result(cx, |game| {
            game.apply(Edit::SetShapes {
                node,
                shapes: shapes.to_vec(),
            })
            .map(|_| ())
        });
    }
}
