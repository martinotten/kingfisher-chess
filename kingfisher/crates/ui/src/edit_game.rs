//! The editor view of one game tab: board, players, move list and commands.

mod apply_intents;
mod apply_shapes;
mod build_commands;
mod build_notation_rows;
mod capture_game;
mod enter_comment;
mod press_keys;
mod render_board_panel;
mod render_context_menu;
mod render_notation;
mod render_notation_row;
mod render_opening;
mod render_players;
mod sync_scroll;
mod translate_errors;

#[cfg(test)]
mod tests;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use gpui::{
    AnyView, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable, IntoElement,
    ListAlignment, ListState, Pixels, Render, Subscription, Window, div, prelude::*, px,
};
use kingfisher_app::edit_game::{EditGameError, EditedGame};
use kingfisher_domain::game_tree::NodeId;

use self::apply_intents::request_intent;
use self::apply_shapes::board_shapes;
use self::build_notation_rows::NotationRow;
use crate::apply_theme::EmptyState;
use crate::enter_move::{BoardState, EnterMoveView};
use crate::translate_text::{Language, tr};

pub use self::build_commands::{Command, CommandId, GLYPH_COMMANDS, command_key, command_name};
pub use self::capture_game::{GameAccess, GameSnapshot};
pub(crate) use self::render_board_panel::board_orientation;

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

/// What the move list must do after its next layout.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum PendingScroll {
    /// Nothing pending.
    None,
    /// Reveal the selected row only when it is not fully visible.
    Reveal,
    /// Keep the selected row at this distance from the viewport top.
    Keep(Pixels),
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
    opening_hovered: bool,
    event_handler: Option<EditEventHandler>,
    bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    scroll_fix: Rc<Cell<PendingScroll>>,
    analysis_panel: Option<AnyView>,
    eval_bar: Option<AnyView>,
    analysis_arrows: Vec<crate::draw_board::Arrow>,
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
            opening_hovered: false,
            event_handler: None,
            bounds: Rc::new(RefCell::new(None)),
            scroll_fix: Rc::new(Cell::new(PendingScroll::None)),
            analysis_panel: None,
            eval_bar: None,
            analysis_arrows: Vec::new(),
        };
        view.rebuild_rows(None);
        view.scroll_selected_to_top();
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

    /// Replaces the arrows drawn from the live analysis onto the board.
    pub fn set_analysis_arrows(
        &mut self,
        arrows: Vec<crate::draw_board::Arrow>,
        cx: &mut Context<Self>,
    ) {
        self.analysis_arrows = arrows;
        self.sync_board(cx);
    }

    /// The command table with names, keys and enabled states.
    pub fn commands(&self, language: Language, cx: &App) -> Vec<Command> {
        build_commands::build_commands(
            self.snapshot.as_ref(),
            language,
            cx.platform_info().is_mac(),
        )
    }

    pub(crate) fn command_entry(&self, id: CommandId, language: Language, cx: &App) -> Command {
        Command {
            id,
            name: command_name(id, language),
            key: command_key(id, language, cx.platform_info().is_mac()),
            enabled: build_commands::command_enabled(id, self.snapshot.as_ref()),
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
        self.opening_hovered = false;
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
        let keep = previous
            .filter(|old| old.selected == next.selected)
            .and_then(|old| self.visible_selected_offset(old.selected));
        self.snapshot = Some(next);
        if selected_changed {
            self.reveal_selected();
        }
        let revision = self.snapshot.as_ref().map_or(0, |item| item.revision.get());
        let rebuilt = if self.rows_version != Some((revision, self.collapsed_version)) {
            self.rebuild_rows(keep)
        } else {
            false
        };
        if rebuilt {
            // Rebuilding rows already schedules reveal or keeps the old offset.
        } else if selected_changed {
            self.scroll_selected_if_needed();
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

    pub(crate) fn toggle_collapsed(&mut self, node: NodeId, cx: &mut Context<Self>) {
        let keep = self
            .snapshot
            .as_ref()
            .and_then(|snapshot| self.visible_selected_offset(snapshot.selected));
        if !self.collapsed.remove(&node) {
            self.collapsed.insert(node);
        }
        self.collapsed_version = self.collapsed_version.wrapping_add(1);
        self.rebuild_rows(keep);
        cx.notify();
    }

    fn sync_board(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return;
        };
        let (circles, mut arrows) = snapshot
            .selected_node()
            .map(board_shapes)
            .unwrap_or_default();
        arrows.extend(self.analysis_arrows.iter().cloned());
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
