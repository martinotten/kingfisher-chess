//! The editor view of one game tab: board, players, move list and commands.

mod enter_comment;
mod read_notation_lines;
mod read_shapes;
mod read_state;
mod render_board_panel;
mod render_context_menu;
mod render_notation;
mod render_notation_row;
mod render_players;
mod resolve_error;
mod resolve_intent;
mod resolve_key;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    AnyView, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable, IntoElement,
    ListAlignment, ListState, Pixels, Render, Subscription, Window, div, prelude::*, px,
};
use kingfisher_app::edit_game::{EditGameError, EditedGame, Orientation};
use kingfisher_domain::game_tree::NodeId;

use self::read_notation_lines::{NotationRow, build_rows};
use self::read_shapes::board_shapes;
use self::render_notation_row::ROW_HEIGHT;
use self::resolve_intent::request_intent;
use crate::apply_theme::EmptyState;
use crate::draw_board::Orientation as BoardOrientation;
use crate::enter_move::{BoardState, EnterMoveView};
use crate::translate_text::{Language, tr};

mod resolve_command;

pub use self::read_state::{GameAccess, GameSnapshot};
pub use self::resolve_command::{Command, CommandId, GLYPH_COMMANDS, command_key, command_name};

/// Events the game view reports to its owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditGameEvent {
    /// The selected node or its position changed.
    PositionChanged,
    /// The game content changed.
    ContentChanged,
}

#[derive(Clone, Copy)]
struct ContextMenu {
    node: NodeId,
    x: f32,
    y: f32,
    active: usize,
}

/// Where a new move context menu opens.
#[derive(Clone, Copy)]
pub(crate) struct ContextMenuRequest {
    pub(crate) node: NodeId,
    pub(crate) x: f32,
    pub(crate) y: f32,
}

struct CommentEdit {
    node: NodeId,
    input: Entity<crate::enter_text::TextInputView>,
    initial: String,
    _blur: Option<Subscription>,
}

type EditEventHandler = Rc<dyn Fn(EditGameEvent, &mut App)>;

/// The game editor view rendered inside one tab.
pub struct EditGameView {
    access: GameAccess,
    snapshot: Option<GameSnapshot>,
    board: Entity<EnterMoveView>,
    board_side: f32,
    list_focus: FocusHandle,
    menu_focus: FocusHandle,
    list_state: ListState,
    collapsed: HashSet<NodeId>,
    collapsed_version: u64,
    rows: Vec<NotationRow>,
    rows_version: Option<(u64, u64)>,
    row_index: HashMap<NodeId, usize>,
    context_menu: Option<ContextMenu>,
    comment: Option<CommentEdit>,
    edit_error: Option<EditGameError>,
    event_handler: Option<EditEventHandler>,
    bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    analysis_panel: Option<AnyView>,
    eval_bar: Option<AnyView>,
}

impl EditGameView {
    /// Creates the game view from its tab access.
    pub fn new(access: GameAccess, cx: &mut Context<Self>) -> Self {
        let snapshot = access.read(cx);
        let initial_position = snapshot
            .as_ref()
            .map(|item| item.position().clone())
            .unwrap_or_default();
        let weak = cx.weak_entity();
        let board = cx.new(|cx| {
            let view = EnterMoveView::new(cx, &initial_position);
            view.on_intent(move |intent, window, cx| {
                request_intent(&weak, *intent, window, cx);
            })
        });
        let mut view = Self {
            access,
            snapshot,
            board,
            board_side: 480.0,
            list_focus: cx.focus_handle().tab_stop(true).tab_index(0),
            menu_focus: cx.focus_handle().tab_stop(true).tab_index(0),
            list_state: ListState::new(0, ListAlignment::Top, px(180.0)),
            collapsed: HashSet::new(),
            collapsed_version: 0,
            rows: Vec::new(),
            rows_version: None,
            row_index: HashMap::new(),
            context_menu: None,
            comment: None,
            edit_error: None,
            event_handler: None,
            bounds: Rc::new(RefCell::new(None)),
            analysis_panel: None,
            eval_bar: None,
        };
        view.rebuild_rows();
        view.scroll_selected();
        view.sync_board(cx);
        view
    }

    /// Sets the callback that receives view events.
    pub fn set_event_handler(&mut self, handler: impl Fn(EditGameEvent, &mut App) + 'static) {
        self.event_handler = Some(Rc::new(handler));
    }

    /// Reads the access again and redraws when the owner changed the game.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let previous = self.snapshot.clone();
        let next = self.access.read(cx);
        match next {
            Some(next) => self.install_snapshot(previous.as_ref(), next, cx),
            None => self.clear_snapshot(cx),
        }
    }

    /// The current snapshot, if the tab still exists.
    pub fn snapshot(&self) -> Option<&GameSnapshot> {
        self.snapshot.as_ref()
    }

    /// Places the live analysis panel below the move list.
    pub fn set_analysis_panel(&mut self, view: AnyView, cx: &mut Context<Self>) {
        self.analysis_panel = Some(view);
        cx.notify();
    }

    /// Places the evaluation bar next to the board.
    pub fn set_eval_bar(&mut self, view: AnyView, cx: &mut Context<Self>) {
        self.eval_bar = Some(view);
        cx.notify();
    }

    /// The command table with names, keys and enabled states.
    pub fn commands(&self, language: Language) -> Vec<Command> {
        resolve_command::build_commands(self.snapshot.as_ref(), language)
    }

    pub(crate) fn command_entry(&self, id: CommandId, language: Language) -> Command {
        Command {
            id,
            name: command_name(id, language),
            key: command_key(id),
            enabled: resolve_command::command_enabled(id, self.snapshot.as_ref()),
        }
    }

    fn emit_event(&self, event: EditGameEvent, cx: &mut App) {
        if let Some(handler) = &self.event_handler {
            handler(event, cx);
        }
    }

    fn clear_snapshot(&mut self, cx: &mut Context<Self>) {
        self.snapshot = None;
        self.rows.clear();
        self.row_index.clear();
        self.rows_version = None;
        self.comment = None;
        self.context_menu = None;
        self.edit_error = None;
        cx.notify();
    }

    fn install_snapshot(
        &mut self,
        previous: Option<&GameSnapshot>,
        next: GameSnapshot,
        cx: &mut Context<Self>,
    ) {
        let content_changed = previous.is_some_and(|old| old.revision != next.revision);
        let selected_changed = previous.is_none_or(|old| old.selected != next.selected);
        let position_changed =
            selected_changed || previous.is_none_or(|old| old.position() != next.position());
        self.snapshot = Some(next);
        if selected_changed {
            self.reveal_selected();
        }
        let revision = self.snapshot.as_ref().map_or(0, |item| item.revision.get());
        if self.rows_version != Some((revision, self.collapsed_version)) {
            self.rebuild_rows();
        }
        if selected_changed {
            self.scroll_selected();
        }
        self.sync_board(cx);
        cx.notify();
        if content_changed {
            self.emit_event(EditGameEvent::ContentChanged, cx);
        }
        if position_changed {
            self.emit_event(EditGameEvent::PositionChanged, cx);
        }
    }

    pub(crate) fn update_game<F>(&mut self, cx: &mut Context<Self>, mut change: F)
    where
        F: FnMut(&mut EditedGame),
    {
        let previous = self.snapshot.clone();
        let next = self.access.update(cx, &mut change);
        match next {
            Some(next) => self.install_snapshot(previous.as_ref(), next, cx),
            None => self.clear_snapshot(cx),
        }
    }

    pub(crate) fn update_result<F>(&mut self, cx: &mut Context<Self>, mut change: F)
    where
        F: FnMut(&mut EditedGame) -> Result<(), EditGameError>,
    {
        let previous = self.snapshot.clone();
        let mut failure = None;
        let next = self.access.update(cx, &mut |game| {
            if let Err(error) = change(game) {
                failure = Some(error);
            }
        });
        match next {
            Some(next) => self.install_snapshot(previous.as_ref(), next, cx),
            None => self.clear_snapshot(cx),
        }
        self.edit_error = failure;
        cx.notify();
    }

    fn rebuild_rows(&mut self) {
        let Some(snapshot) = self.snapshot.as_ref() else {
            self.rows.clear();
            self.row_index.clear();
            self.rows_version = None;
            return;
        };
        let items = snapshot.notation.clone();
        let rows = build_rows(&items, &self.collapsed);
        let index = build_row_index(&rows);
        self.rows_version = Some((snapshot.revision.get(), self.collapsed_version));
        self.rows = rows;
        self.row_index = index;
        self.list_state
            .reset_with_uniform_height(self.rows.len(), px(ROW_HEIGHT));
    }

    fn reveal_selected(&mut self) {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return;
        };
        let tree = snapshot.tree.clone();
        let root = tree.root();
        let mut node = snapshot.selected;
        let mut expanded = false;
        while node != root {
            let Some(parent) = tree.node(node).and_then(|item| item.parent()) else {
                break;
            };
            let first = tree
                .children(parent)
                .and_then(|children| children.first().copied());
            if first != Some(node) && self.collapsed.remove(&node) {
                expanded = true;
            }
            node = parent;
        }
        if expanded {
            self.collapsed_version = self.collapsed_version.wrapping_add(1);
        }
    }

    fn scroll_selected(&mut self) {
        let selected = self.snapshot.as_ref().map(|item| item.selected);
        let Some(row) = selected.and_then(|node| self.row_index.get(&node).copied()) else {
            return;
        };
        self.list_state.scroll_to_reveal_item(row);
    }

    pub(crate) fn toggle_collapsed(&mut self, node: NodeId, cx: &mut Context<Self>) {
        if !self.collapsed.remove(&node) {
            self.collapsed.insert(node);
        }
        self.collapsed_version = self.collapsed_version.wrapping_add(1);
        self.rebuild_rows();
        self.scroll_selected();
        cx.notify();
    }

    fn sync_board(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return;
        };
        let (circles, arrows) = snapshot
            .selected_node()
            .map(board_shapes)
            .unwrap_or_default();
        let state = BoardState {
            position: snapshot.position().clone(),
            last_move: snapshot.last_move(),
            orientation: board_orientation(snapshot.orientation),
            side: self.board_side,
            coordinates: crate::draw_board::Coordinates::Inside,
            premove_allowed: false,
            circles,
            arrows,
            read_only: false,
        };
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
    }

    fn render_empty(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let language = Language::current(cx);
        div()
            .id("edit-game-empty")
            .debug_selector(|| "edit-game-empty".to_owned())
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                EmptyState::new(
                    "edit-game-empty-state",
                    tr!(language, "edit.empty.title"),
                    tr!(language, "edit.empty.description"),
                )
                .render(cx),
            )
    }
}

fn build_row_index(rows: &[NotationRow]) -> HashMap<NodeId, usize> {
    let mut index = HashMap::new();
    for (position, row) in rows.iter().enumerate() {
        if let read_notation_lines::RowKind::Move { moves } = &row.kind {
            insert_move_cells(&mut index, moves, position);
        }
    }
    index
}

fn insert_move_cells(
    index: &mut HashMap<NodeId, usize>,
    moves: &[read_notation_lines::MoveCell],
    position: usize,
) {
    for cell in moves {
        index.entry(cell.node).or_insert(position);
    }
}

fn board_orientation(orientation: Orientation) -> BoardOrientation {
    match orientation {
        Orientation::White => BoardOrientation::WhiteBottom,
        Orientation::Black => BoardOrientation::BlackBottom,
    }
}

impl Focusable for EditGameView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.list_focus.clone()
    }
}

impl Render for EditGameView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.snapshot.is_none() {
            return self.render_empty(cx).into_any_element();
        }
        self.render_game(window, cx).into_any_element()
    }
}
