//! The play view: setup form, game board with clocks and moves, failures and result.

mod build_commands;
mod build_inputs;
mod build_move_rows;
mod compute_layout;
mod connect_play;
mod press_keys;
mod render_clock;
mod render_clock_parts;
mod render_clock_view;
mod render_field_feedback;
mod render_game;
mod render_moves;
mod render_opening;
mod render_panel;
mod render_resign;
mod render_setup;
mod render_setup_sections;
mod render_setup_sections_book;
mod render_side_form;
mod render_side_labels;
mod render_starting;
mod resolve_actions;
mod schedule_clock;
mod search_opening;
mod sync_board;
mod translate_errors;
mod translate_results;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::rc::Rc;

use crate::enter_move::BoardState;
use gpui::{
    AnyElement, App, Bounds, Context, Entity, FocusHandle, Focusable, IntoElement, ListAlignment,
    ListState, Pixels, Render, Stateful, Task, Window, div, prelude::*, px,
};
use kingfisher_app::play_engine::{ClockFace, GameState, PlayError, PlayScreen, PlaySnapshot};
use shakmaty::Color;

use self::build_commands::{
    Command, CommandId, build_commands, command_enabled, command_key, command_name,
};
use self::build_inputs::{SetupInputs, build_inputs, sync_inputs};
use self::build_move_rows::group_moves;
use self::render_clock_view::PlayClockView;
use self::resolve_actions::request_intent;
use crate::apply_theme::EmptyState;
use crate::enter_move::EnterMoveView;
use crate::translate_text::{Language, tr};

pub use self::build_commands::{Command as PlayCommand, CommandId as PlayCommandId};
pub use self::build_commands::{
    command_key as play_command_key, command_name as play_command_name,
};
pub use self::connect_play::{PlayAccess, PlayAction, PlayEvent};

/// The play command table without a tab, used by the shortcut overview.
pub(crate) fn shortcut_commands(language: Language) -> Vec<PlayCommand> {
    build_commands(None, language)
}

type PlayEventHandler = Rc<dyn Fn(PlayEvent, &mut App)>;

/// The play view rendered inside one play tab.
pub struct PlayEngineView {
    access: PlayAccess,
    snapshot: Option<PlaySnapshot>,
    event_handler: Option<PlayEventHandler>,
    board: Entity<EnterMoveView>,
    white_clock: Entity<PlayClockView>,
    black_clock: Entity<PlayClockView>,
    board_side: f32,
    bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    inputs: SetupInputs,
    opening: search_opening::OpeningSearch,
    show_start_summary: bool,
    dialog: Option<ConfirmDialog>,
    confirm_cancel_focus: FocusHandle,
    confirm_ok_focus: FocusHandle,
    view_focus: FocusHandle,
    action_error: Option<PlayError>,
    list_state: ListState,
    list_len: usize,
    moves_source: Option<std::sync::Arc<Vec<kingfisher_app::play_engine::MoveSnapshot>>>,
    move_rows: Vec<MoveRow>,
    board_state: Option<BoardState>,
    clock_task: Option<Task<()>>,
    pending_focus_board: bool,
}

/// One dialog that asks before a game-ending or draw action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ConfirmDialog {
    /// Confirm resigning.
    Resign,
    /// Confirm aborting after both sides moved.
    Abort,
    /// Confirm offering a draw.
    DrawOffer,
}

/// One row of the move list with up to one move per side.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct MoveRow {
    pub(super) number: u32,
    pub(super) white: Option<String>,
    pub(super) black: Option<String>,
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
        let white_clock = cx.new(|cx| PlayClockView::new(Color::White, None, cx));
        let black_clock = cx.new(|cx| PlayClockView::new(Color::Black, None, cx));
        let inputs = build_inputs(cx, &weak);
        let opening = search_opening::OpeningSearch::new(cx, &weak);
        let mut view = Self {
            access,
            snapshot: None,
            event_handler: None,
            board,
            white_clock,
            black_clock,
            board_side: 480.0,
            bounds: Rc::new(RefCell::new(None)),
            inputs,
            opening,
            show_start_summary: false,
            dialog: None,
            confirm_cancel_focus: cx.focus_handle().tab_stop(true).tab_index(0),
            confirm_ok_focus: cx.focus_handle().tab_stop(true).tab_index(0),
            view_focus: cx.focus_handle(),
            action_error: None,
            list_state: ListState::new(0, ListAlignment::Top, px(28.0)),
            list_len: 0,
            moves_source: None,
            move_rows: Vec::new(),
            board_state: None,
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
        let sound_events = sound_events(self.snapshot.as_ref(), next);
        self.snapshot = Some(next.clone());
        match &next.screen {
            PlayScreen::Setup(setup) => self.install_setup(&setup.form, cx),
            PlayScreen::Starting => {
                self.dialog = None;
                self.list_len = 0;
                self.list_state.reset(0);
                self.moves_source = None;
                self.move_rows.clear();
                self.update_clocks(None, None, cx);
                self.board_state = None;
                self.clock_task = None;
            }
            PlayScreen::Game(game) => {
                if game.resign_side.is_none() {
                    self.dialog = None;
                }
                self.install_game_moves(&game.moves);
                self.update_clocks(game.white_clock.clone(), game.black_clock.clone(), cx);
                if entering {
                    self.pending_focus_board = true;
                    self.board_state = None;
                }
                self.sync_board(cx);
                self.reschedule_clock(next.session, game, cx);
            }
        }
        for event in sound_events {
            self.emit_event(event, cx);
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
        self.dialog = None;
        sync_inputs(self, form, cx);
        self.list_len = 0;
        self.list_state.reset(0);
        self.moves_source = None;
        self.move_rows.clear();
        self.update_clocks(None, None, cx);
        self.board_state = None;
        self.clock_task = None;
    }

    fn install_game_moves(
        &mut self,
        moves: &std::sync::Arc<Vec<kingfisher_app::play_engine::MoveSnapshot>>,
    ) {
        if self
            .moves_source
            .as_ref()
            .is_some_and(|previous| std::sync::Arc::ptr_eq(previous, moves))
        {
            return;
        }
        self.moves_source = Some(std::sync::Arc::clone(moves));
        self.move_rows = group_moves(moves);
        let row_count = self.move_rows.len();
        match row_count.cmp(&self.list_len) {
            std::cmp::Ordering::Greater => {
                if let Some(added) = row_count.checked_sub(self.list_len) {
                    self.list_state.splice(self.list_len..self.list_len, added);
                }
            }
            std::cmp::Ordering::Less => self.list_state.reset(row_count),
            std::cmp::Ordering::Equal => {}
        }
        self.list_len = row_count;
        if let Some(last) = row_count.checked_sub(1) {
            self.list_state.scroll_to_reveal_item(last);
        }
    }

    pub(super) fn clear_snapshot(&mut self, cx: &mut Context<Self>) {
        self.snapshot = None;
        self.dialog = None;
        self.list_len = 0;
        self.list_state.reset(0);
        self.moves_source = None;
        self.move_rows.clear();
        self.update_clocks(None, None, cx);
        self.board_state = None;
        self.clock_task = None;
        cx.notify();
    }

    pub(super) fn update_clocks(
        &mut self,
        white: Option<ClockFace>,
        black: Option<ClockFace>,
        cx: &mut Context<Self>,
    ) {
        self.white_clock
            .update(cx, |clock, cx| clock.set_face(white, cx));
        self.black_clock
            .update(cx, |clock, cx| clock.set_face(black, cx));
    }

    pub(super) fn clock_tick_snapshot(&mut self, next: PlaySnapshot, cx: &mut Context<Self>) {
        let (white, black, session, delay) = match &next.screen {
            PlayScreen::Game(game) => (
                game.white_clock.clone(),
                game.black_clock.clone(),
                next.session,
                game.next_clock_change,
            ),
            _ => (None, None, next.session, None),
        };
        self.snapshot = Some(next);
        self.update_clocks(white, black, cx);
        self.reschedule_clock_delay(session, delay, cx);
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

fn game_of(snapshot: &PlaySnapshot) -> Option<&kingfisher_app::play_engine::GameSnapshot> {
    match &snapshot.screen {
        PlayScreen::Game(game) => Some(game),
        PlayScreen::Setup(_) | PlayScreen::Starting => None,
    }
}

fn sound_events(previous: Option<&PlaySnapshot>, next: &PlaySnapshot) -> Vec<PlayEvent> {
    let mut events = Vec::new();
    let Some(next_game) = game_of(next) else {
        return events;
    };
    let Some(previous) = previous else {
        return events;
    };
    let previous_game = game_of(previous);
    if !matches!(previous.screen, PlayScreen::Game(_)) || previous.session != next.session {
        events.push(PlayEvent::GameStarted);
        return events;
    }
    let Some(previous_game) = previous_game else {
        return events;
    };
    if previous_game.moves.len() < next_game.moves.len() {
        for added in next_game.moves.iter().skip(previous_game.moves.len()) {
            events.push(PlayEvent::MovePlayed {
                san: added.san.clone(),
            });
        }
    }
    if matches!(next_game.state, GameState::Over(_))
        && !matches!(previous_game.state, GameState::Over(_))
    {
        events.push(PlayEvent::GameEnded);
    }
    events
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
        let content: AnyElement = match self.snapshot.clone() {
            None => self.render_empty(cx).into_any_element(),
            Some(snapshot) => match snapshot.screen {
                PlayScreen::Setup(setup) => self
                    .render_setup(&setup, &snapshot.engines, cx)
                    .into_any_element(),
                PlayScreen::Starting => self.render_starting(cx).into_any_element(),
                PlayScreen::Game(_) => self.render_game(cx).into_any_element(),
            },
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
