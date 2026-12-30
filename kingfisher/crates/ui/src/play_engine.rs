//! The play view: setup form, game board with clocks and moves, failures and result.

mod build_commands;
mod build_inputs;
mod compute_layout;
mod connect_play;
mod press_keys;
mod render_game;
mod render_moves;
mod render_panel;
mod render_resign;
mod render_setup;
mod render_setup_sections;
mod render_side_form;
mod render_side_labels;
mod resolve_actions;
mod schedule_clock;
mod sync_board;
mod translate_errors;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Bounds, Context, Entity, FocusHandle, Focusable, IntoElement, ListAlignment,
    ListState, Pixels, Render, Stateful, Task, Window, div, prelude::*, px,
};
use kingfisher_app::play_engine::{PlayError, PlayScreen, PlaySnapshot};

use self::build_commands::{
    Command, CommandId, build_commands, command_enabled, command_key, command_name,
};
use self::build_inputs::{SetupInputs, build_inputs, sync_inputs};
use self::resolve_actions::request_intent;
use crate::apply_theme::EmptyState;
use crate::enter_move::EnterMoveView;
use crate::translate_text::{Language, tr};

pub use self::build_commands::{Command as PlayCommand, CommandId as PlayCommandId};
pub use self::build_commands::{
    command_key as play_command_key, command_name as play_command_name,
};
pub use self::connect_play::{PlayAccess, PlayAction, PlayEvent};

type PlayEventHandler = Rc<dyn Fn(PlayEvent, &mut App)>;

/// The play view rendered inside one play tab.
pub struct PlayEngineView {
    access: PlayAccess,
    snapshot: Option<PlaySnapshot>,
    event_handler: Option<PlayEventHandler>,
    board: Entity<EnterMoveView>,
    board_side: f32,
    bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    inputs: SetupInputs,
    show_start_summary: bool,
    resign_dialog: bool,
    resign_cancel_focus: FocusHandle,
    resign_confirm_focus: FocusHandle,
    view_focus: FocusHandle,
    action_error: Option<PlayError>,
    list_state: ListState,
    list_len: usize,
    clock_task: Option<Task<()>>,
    pending_focus_board: bool,
}

impl PlayEngineView {
    /// Creates the play view from its tab access.
    pub fn new(access: PlayAccess, cx: &mut Context<Self>) -> Self {
        let snapshot = access.read(cx);
        let initial_position = match snapshot.as_ref().map(|item| &item.screen) {
            Some(PlayScreen::Game(game)) => game.position.clone(),
            _ => shakmaty::Chess::new(),
        };
        let weak = cx.weak_entity();
        let board_weak = weak.clone();
        let board = cx.new(|cx| {
            EnterMoveView::new(cx, &initial_position).on_intent(move |intent, window, cx| {
                request_intent(&board_weak, *intent, window, cx);
            })
        });
        let inputs = build_inputs(cx, &weak);
        let mut view = Self {
            access,
            snapshot: None,
            event_handler: None,
            board,
            board_side: 480.0,
            bounds: Rc::new(RefCell::new(None)),
            inputs,
            show_start_summary: false,
            resign_dialog: false,
            resign_cancel_focus: cx.focus_handle().tab_stop(true).tab_index(0),
            resign_confirm_focus: cx.focus_handle().tab_stop(true).tab_index(0),
            view_focus: cx.focus_handle(),
            action_error: None,
            list_state: ListState::new(0, ListAlignment::Top, px(28.0)),
            list_len: 0,
            clock_task: None,
            pending_focus_board: false,
        };
        if let Some(snapshot) = snapshot {
            view.install_snapshot(&snapshot, cx);
        }
        view
    }

    /// Sets the callback that receives view events.
    pub fn set_event_handler(&mut self, handler: impl Fn(PlayEvent, &mut App) + 'static) {
        self.event_handler = Some(Rc::new(handler));
    }

    /// Reads the access again and redraws when the owner changed the tab.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        match self.access.read(cx) {
            Some(snapshot) => self.install_snapshot(&snapshot, cx),
            None => self.clear_snapshot(cx),
        }
    }

    /// The current snapshot, if the tab still exists.
    pub fn snapshot(&self) -> Option<&PlaySnapshot> {
        self.snapshot.as_ref()
    }

    /// The command table with names, keys and enabled states.
    pub fn commands(&self, language: Language) -> Vec<Command> {
        build_commands(self.snapshot.as_ref(), language)
    }

    pub(super) fn command_entry(&self, id: CommandId, language: Language, _cx: &App) -> Command {
        Command {
            id,
            name: command_name(id, language),
            key: command_key(id),
            enabled: command_enabled(id, self.snapshot.as_ref()),
        }
    }

    pub(super) fn install_snapshot(&mut self, next: &PlaySnapshot, cx: &mut Context<Self>) {
        let entering = self.is_new_game(next);
        self.snapshot = Some(next.clone());
        match &next.screen {
            PlayScreen::Setup(form) => self.install_setup(form, cx),
            PlayScreen::Game(game) => {
                if game.resign_side.is_none() {
                    self.resign_dialog = false;
                }
                self.install_moves(game.moves.len());
                if entering {
                    self.pending_focus_board = true;
                }
                self.sync_board(cx);
                self.reschedule_clock(next.session, game, cx);
            }
        }
        cx.notify();
    }

    fn is_new_game(&self, next: &PlaySnapshot) -> bool {
        match (self.snapshot.as_ref(), &next.screen) {
            (Some(previous), PlayScreen::Game(_)) => previous.session != next.session,
            (None, PlayScreen::Game(_)) => true,
            _ => false,
        }
    }

    fn install_setup(
        &mut self,
        form: &kingfisher_app::play_engine::SetupForm,
        cx: &mut Context<Self>,
    ) {
        self.resign_dialog = false;
        sync_inputs(self, form, cx);
        self.list_len = 0;
        self.list_state.reset(0);
        self.clock_task = None;
    }

    fn install_moves(&mut self, move_count: usize) {
        if move_count == self.list_len {
            return;
        }
        if move_count > self.list_len {
            self.list_state
                .splice(self.list_len..self.list_len, move_count - self.list_len);
        } else {
            self.list_state.reset(move_count);
        }
        self.list_len = move_count;
        if move_count > 0 {
            self.list_state.scroll_to_reveal_item(move_count - 1);
        }
    }

    pub(super) fn clear_snapshot(&mut self, cx: &mut Context<Self>) {
        self.snapshot = None;
        self.resign_dialog = false;
        self.list_len = 0;
        self.list_state.reset(0);
        self.clock_task = None;
        cx.notify();
    }

    fn render_empty(&self, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let language = Language::current(cx);
        div()
            .id("play-engine-empty")
            .debug_selector(|| "play-engine-empty".to_owned())
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                EmptyState::new(
                    "play-missing-state",
                    tr!(language, "play.missing.title"),
                    tr!(language, "play.missing.description"),
                )
                .render(cx),
            )
    }
}

impl Focusable for PlayEngineView {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        let in_game = self
            .snapshot
            .as_ref()
            .is_some_and(|snapshot| matches!(snapshot.screen, PlayScreen::Game(_)));
        if in_game {
            self.board_focus_handle(cx)
        } else {
            self.view_focus.clone()
        }
    }
}

impl Render for PlayEngineView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = crate::apply_theme::Theme::current(cx);
        let language = Language::current(cx);
        let content: AnyElement = match self.snapshot.as_ref().map(|item| &item.screen) {
            None => self.render_empty(cx).into_any_element(),
            Some(PlayScreen::Setup(_)) => self.render_setup(cx).into_any_element(),
            Some(PlayScreen::Game(_)) => self.render_game(window, cx).into_any_element(),
        };
        let overlay = self.render_resign(cx);
        let mut root = div()
            .id("play-engine-view")
            .debug_selector(|| "play-engine-view".to_owned())
            .role(gpui::Role::Group)
            .aria_label(tr!(language, "play.view.label"))
            .relative()
            .size_full()
            .track_focus(&self.view_focus)
            .bg(theme.palette.background)
            .capture_key_down(cx.listener(Self::on_key_capture))
            .child(self.bounds_probe(cx.weak_entity()))
            .child(content);
        if let Some(overlay) = overlay {
            root = root.child(overlay);
        }
        if self.pending_focus_board {
            self.pending_focus_board = false;
            let handle = self.board_focus_handle(cx);
            window.focus(&handle, cx);
        }
        root
    }
}
