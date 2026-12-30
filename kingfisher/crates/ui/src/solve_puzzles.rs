//! The puzzle solving view: board, hints, solution, filter and session history.

mod build_commands;
mod connect_puzzles;
mod press_puzzles;
mod render_actions;
mod render_board_area;
mod render_filter;
mod render_puzzles;
mod render_side_panel;
mod render_stats;
mod translate_problems;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Focusable, IntoElement, Pixels, Render, Task,
    Window, div, prelude::*,
};
use kingfisher_app::solve_puzzles::{
    HintStep, PuzzleAction, PuzzleBoardSnapshot, PuzzleFilter, PuzzleSnapshot,
};
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Color};

use crate::apply_theme::Theme;
use crate::draw_board::{Arrow, Circle, ShapeColor};
use crate::enter_move::{BoardState, EnterMoveView, Intent};
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

pub use self::build_commands::{Command, CommandId, command_key, command_name};
pub use self::connect_puzzles::{PuzzleAccess, SolvePuzzlesEvent};

/// Time the opponent's first move stays visibly animated in the view.
pub const OPPONENT_ANIMATION_MS: u64 = 220;

type EventHandler = Rc<dyn Fn(SolvePuzzlesEvent, &mut App)>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ScheduledKind {
    FinishOpponent,
    Timer,
}

/// The puzzle solving view rendered inside one puzzle tab.
pub struct SolvePuzzlesView {
    access: PuzzleAccess,
    pub(super) snapshot: Option<Arc<PuzzleSnapshot>>,
    pub(super) board: Entity<EnterMoveView>,
    pub(super) bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub(super) board_side: f32,
    event_handler: Option<EventHandler>,
    root_focus: FocusHandle,
    pub(super) min_input: Entity<TextInputView>,
    pub(super) max_input: Entity<TextInputView>,
    pub(super) theme_search: Entity<TextInputView>,
    pub(super) last_synced_range: Option<(u16, u16)>,
    pub(super) last_synced_themes: Option<Vec<String>>,
    pub(super) selected_themes: Vec<String>,
    pub(super) filter_error: Option<&'static str>,
    pub(super) filter_open: bool,
    pub(super) theme_query: String,
    pub(super) clock_ms: u64,
    timer_generation: u64,
    _timer: Option<Task<()>>,
}

impl SolvePuzzlesView {
    /// Creates the puzzle view from its tab access.
    pub fn new(access: PuzzleAccess, cx: &mut Context<Self>) -> Self {
        let initial = access.read(cx);
        let filter = initial
            .as_ref()
            .map(|snapshot| snapshot.filter.clone())
            .unwrap_or_default();
        let range = (filter.range.min.value(), filter.range.max.value());
        let themes = filter.themes.clone();
        let initial_position = initial
            .as_ref()
            .and_then(|snapshot| snapshot.board.as_ref())
            .map(|board| board.position.clone())
            .unwrap_or_else(Chess::new);
        let weak = cx.weak_entity();
        let min_weak = weak.clone();
        let max_weak = weak.clone();
        let search_weak = weak.clone();
        let min_language = Language::current(cx);
        let max_language = min_language;
        let search_language = min_language;
        let min_input = cx.new(move |cx| {
            let mut input = TextInputView::new(
                cx,
                tr!(min_language, "solve.filter.min.placeholder"),
                tr!(min_language, "solve.filter.min.label"),
                false,
            );
            input.set_text(&range.0.to_string(), cx);
            input.on_submit(move |_, _, app| {
                drop(min_weak.update(app, |view, cx| view.apply_filter_from_fields(cx)));
            })
        });
        let max_input = cx.new(move |cx| {
            let mut input = TextInputView::new(
                cx,
                tr!(max_language, "solve.filter.max.placeholder"),
                tr!(max_language, "solve.filter.max.label"),
                false,
            );
            input.set_text(&range.1.to_string(), cx);
            input.on_submit(move |_, _, app| {
                drop(max_weak.update(app, |view, cx| view.apply_filter_from_fields(cx)));
            })
        });
        let theme_search = cx.new(move |cx| {
            let input = TextInputView::new(
                cx,
                tr!(search_language, "solve.filter.theme_search.placeholder"),
                tr!(search_language, "solve.filter.theme_search.label"),
                false,
            );
            input.on_change(move |text, app| {
                drop(search_weak.update(app, |view, cx| {
                    view.theme_query = text;
                    cx.notify();
                }));
            })
        });
        let board_weak = weak.clone();
        let board = cx.new(|cx| {
            let view = EnterMoveView::new(cx, &initial_position);
            view.on_intent(move |intent, _window, app| {
                if let Intent::Move(mv) = intent {
                    let uci = UciMove::from_move(*mv, CastlingMode::Standard).to_string();
                    let weak = board_weak.clone();
                    app.defer(move |cx| {
                        drop(weak.update(cx, |view, cx| view.submit_uci(uci, cx)));
                    });
                }
            })
        });
        let mut view = Self {
            access,
            snapshot: None,
            board,
            bounds: Rc::new(RefCell::new(None)),
            board_side: 420.0,
            event_handler: None,
            root_focus: cx.focus_handle().tab_stop(true),
            min_input,
            max_input,
            theme_search,
            last_synced_range: Some(range),
            last_synced_themes: Some(themes.clone()),
            selected_themes: themes,
            filter_error: None,
            filter_open: true,
            theme_query: String::new(),
            clock_ms: 0,
            timer_generation: 0,
            _timer: None,
        };
        if let Some(snapshot) = initial {
            view.install_snapshot(snapshot, cx);
        }
        view
    }

    /// Sets the callback that receives view events.
    pub fn set_event_handler(&mut self, handler: impl Fn(SolvePuzzlesEvent, &mut App) + 'static) {
        self.event_handler = Some(Rc::new(handler));
    }

    /// The current snapshot, if the tab still exists.
    pub fn snapshot(&self) -> Option<&PuzzleSnapshot> {
        self.snapshot.as_deref()
    }

    /// Reads the access again and redraws when the owner changed the flow.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        match self.access.read(cx) {
            Some(next) => self.install_snapshot(next, cx),
            None => {
                self.snapshot = None;
                self.timer_generation = self.timer_generation.wrapping_add(1);
                self._timer = None;
                cx.notify();
            }
        }
    }

    /// The command table with names, keys and enabled states.
    pub fn commands(&self, language: Language, cx: &App) -> Vec<Command> {
        build_commands::build_commands(self.snapshot.as_deref(), language, cx)
    }

    /// Moves keyboard focus to the view root.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.root_focus, cx);
    }

    /// Moves keyboard focus to the interactive board.
    pub fn focus_board(&self, window: &mut Window, cx: &mut App) {
        let handle = self.board.read(cx).focus_handle(cx);
        window.focus(&handle, cx);
    }

    pub(super) fn emit_event(&self, event: SolvePuzzlesEvent, cx: &mut App) {
        if let Some(handler) = &self.event_handler {
            handler(event, cx);
        }
    }

    pub(super) fn install_snapshot(&mut self, next: Arc<PuzzleSnapshot>, cx: &mut Context<Self>) {
        self.clock_ms = self.clock_ms.max(next.now_ms);
        self.snapshot = Some(next);
        self.sync_filter_fields(cx);
        self.sync_board(cx);
        self.schedule_next_timer(cx);
        cx.notify();
    }

    pub(super) fn submit_uci(&mut self, uci: String, cx: &mut Context<Self>) {
        self.dispatch(PuzzleAction::SubmitMove(uci), cx);
    }

    pub(super) fn dispatch(&mut self, action: PuzzleAction, cx: &mut Context<Self>) {
        let now = Duration::from_millis(self.clock_ms);
        let next = self.access.update(cx, action, now);
        if let Some(next) = next {
            self.install_snapshot(next, cx);
        } else {
            self.snapshot = None;
            cx.notify();
        }
    }

    fn sync_filter_fields(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.clone() else {
            return;
        };
        let range = (
            snapshot.filter.range.min.value(),
            snapshot.filter.range.max.value(),
        );
        if self.last_synced_range != Some(range) {
            self.last_synced_range = Some(range);
            let min_text = range.0.to_string();
            let max_text = range.1.to_string();
            self.min_input
                .update(cx, |input, cx| input.set_text(&min_text, cx));
            self.max_input
                .update(cx, |input, cx| input.set_text(&max_text, cx));
            self.filter_error = None;
        }
        if self.last_synced_themes.as_ref() != Some(&snapshot.filter.themes) {
            self.last_synced_themes = Some(snapshot.filter.themes.clone());
            self.selected_themes = snapshot.filter.themes.clone();
        }
    }

    pub(super) fn sync_board(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return;
        };
        let state = board_state(snapshot, self.board_side);
        self.board
            .update(cx, |board, cx| board.set_state(state, cx));
    }

    pub(super) fn apply_filter_from_fields(&mut self, cx: &mut Context<Self>) {
        let min_text = self.min_input.read(cx).text();
        let max_text = self.max_input.read(cx).text();
        let Some(min) = parse_rating(&min_text) else {
            self.filter_error = Some("solve.filter.invalid");
            cx.notify();
            return;
        };
        let Some(max) = parse_rating(&max_text) else {
            self.filter_error = Some("solve.filter.invalid");
            cx.notify();
            return;
        };
        let Some(range) = kingfisher_app::solve_puzzles::RatingRange::new(
            kingfisher_app::solve_puzzles::Rating::new(min),
            kingfisher_app::solve_puzzles::Rating::new(max),
        ) else {
            self.filter_error = Some("solve.filter.invalid");
            cx.notify();
            return;
        };
        self.filter_error = None;
        let filter = PuzzleFilter {
            range,
            themes: self.selected_themes.clone(),
        };
        self.dispatch(PuzzleAction::SetFilter(filter), cx);
    }

    pub(super) fn schedule_next_timer(&mut self, cx: &mut Context<Self>) {
        self.timer_generation = self.timer_generation.wrapping_add(1);
        let generation = self.timer_generation;
        self._timer = None;
        let Some(snapshot) = self.snapshot.clone() else {
            return;
        };
        let now = self.clock_ms;
        let Some((due, kind)) = next_due(&snapshot, now) else {
            return;
        };
        let delay = Duration::from_millis(due.saturating_sub(now).max(1));
        let task = cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(delay).await;
            drop(weak.update(cx, |view, cx| {
                if view.timer_generation == generation {
                    view.fire_scheduled(due, kind, cx);
                }
            }));
        });
        self._timer = Some(task);
    }

    fn fire_scheduled(&mut self, due_ms: u64, kind: ScheduledKind, cx: &mut Context<Self>) {
        self.clock_ms = self.clock_ms.max(due_ms);
        let action = match kind {
            ScheduledKind::FinishOpponent => PuzzleAction::FinishOpponentMove,
            ScheduledKind::Timer => PuzzleAction::Timer,
        };
        self.dispatch(action, cx);
    }

    pub(super) fn sync_board_side(&mut self, side: f32, cx: &mut Context<Self>) {
        if (self.board_side - side).abs() > 0.5 {
            self.board_side = side;
            self.sync_board(cx);
        }
    }
}

fn parse_rating(text: &str) -> Option<u16> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > 5 {
        return None;
    }
    trimmed.parse::<u16>().ok().filter(|value| *value <= 4000)
}

fn next_due(snapshot: &PuzzleSnapshot, now: u64) -> Option<(u64, ScheduledKind)> {
    let mut due: Option<(u64, ScheduledKind)> = None;
    let mut consider = |at: u64, kind: ScheduledKind| {
        if due.is_none_or(|(current, _)| at < current) {
            due = Some((at, kind));
        }
    };
    if snapshot.opponent_moving {
        consider(now + OPPONENT_ANIMATION_MS, ScheduledKind::FinishOpponent);
    }
    if snapshot.wrong_move_pending
        && let Some(at) = snapshot.takeback_at_ms
    {
        consider(at, ScheduledKind::Timer);
    }
    if let Some(at) = snapshot.save_deadline_ms {
        consider(at, ScheduledKind::Timer);
    }
    if let Some(at) = snapshot.save_retry_at_ms {
        consider(at, ScheduledKind::Timer);
    }
    due
}

fn board_state(snapshot: &PuzzleSnapshot, side: f32) -> BoardState {
    let Some(board) = snapshot.board.as_ref() else {
        let mut state = BoardState::new(&Chess::new());
        state.side = side;
        state.read_only = true;
        return state;
    };
    build_board_state(snapshot, board, side)
}

fn build_board_state(
    snapshot: &PuzzleSnapshot,
    board: &PuzzleBoardSnapshot,
    side: f32,
) -> BoardState {
    let orientation = if board.solver == Color::White {
        crate::draw_board::Orientation::WhiteBottom
    } else {
        crate::draw_board::Orientation::BlackBottom
    };
    let mut circles = Vec::new();
    let mut arrows = Vec::new();
    apply_hint_shapes(board, &mut circles, &mut arrows);
    BoardState {
        position: board.position.clone(),
        last_move: board.last_move,
        orientation,
        side,
        coordinates: crate::draw_board::Coordinates::Inside,
        premove_allowed: false,
        circles,
        arrows,
        read_only: board.outcome.is_some()
            || !matches!(
                snapshot.phase,
                kingfisher_app::solve_puzzles::PuzzleTabPhase::Solving
            ),
    }
}

fn apply_hint_shapes(
    board: &PuzzleBoardSnapshot,
    circles: &mut Vec<Circle>,
    arrows: &mut Vec<Arrow>,
) {
    if board.hint == HintStep::Piece
        && let Some(square) = board.hint_piece
    {
        circles.push(Circle::new(square, ShapeColor::Green));
    }
    if board.hint == HintStep::Target
        && let (Some(from), Some(to)) = (board.hint_piece, board.hint_target)
    {
        circles.push(Circle::new(from, ShapeColor::Green));
        arrows.push(Arrow::new(from, to, ShapeColor::Green));
    }
}

impl Focusable for SolvePuzzlesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.root_focus.clone()
    }
}

impl Render for SolvePuzzlesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let body = self.render_body(window, cx);
        div()
            .id("solve-puzzles-view")
            .debug_selector(|| "solve-puzzles-view".to_owned())
            .role(gpui::Role::Group)
            .aria_label(tr!(language, "solve.view.label"))
            .relative()
            .size_full()
            .bg(theme.palette.background)
            .track_focus(&self.root_focus)
            .capture_key_down(cx.listener(Self::on_key_capture))
            .child(self.render_bounds_probe(cx.weak_entity()))
            .child(body)
    }
}
