//! The puzzle solving view: board, hints, solution, filter and session history.

mod build_commands;
mod connect_puzzles;
mod describe_board_state;
mod press_puzzles;
mod render_actions;
mod render_board_area;
mod render_clock;
mod render_exhausted;
mod render_filter;
mod render_notices;
mod render_puzzles;
mod render_side_panel;
mod render_solution;
mod render_stats;
mod schedule_timers;
mod translate_problems;
mod translate_themes;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Focusable, IntoElement, Pixels, Render, Task,
    WeakEntity, Window, div, prelude::*,
};
use kingfisher_app::solve_puzzles::{PuzzleAction, PuzzleFilter, PuzzleSnapshot};
use shakmaty::uci::UciMove;
use shakmaty::{CastlingMode, Chess, Move};

use crate::apply_theme::Theme;
use crate::enter_move::{EnterMoveView, Intent};
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

pub use self::build_commands::{Command, CommandId, command_key, command_name};

/// The puzzle command table without a tab, used by the shortcut overview.
pub(crate) fn shortcut_commands(language: Language, cx: &App) -> Vec<Command> {
    build_commands::build_commands(None, language, cx)
}
pub use self::connect_puzzles::{PuzzleAccess, PuzzleUpdate, SolvePuzzlesEvent};
pub use self::schedule_timers::OPPONENT_ANIMATION_MS;

type EventHandler = Rc<dyn Fn(SolvePuzzlesEvent, &mut App)>;

/// The puzzle solving view rendered inside one puzzle tab.
pub struct SolvePuzzlesView {
    access: PuzzleAccess,
    pub(super) snapshot: Option<Arc<PuzzleSnapshot>>,
    clock: Entity<render_clock::SolveClockView>,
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
        let themes = filter.themes;
        let initial_position = initial
            .as_ref()
            .and_then(|snapshot| snapshot.board.as_ref())
            .map(|board| board.position.clone())
            .unwrap_or_default();
        let weak = cx.weak_entity();
        let language = Language::current(cx);
        let min_input = create_min_input(cx, weak.clone(), range, language);
        let max_input = create_max_input(cx, weak.clone(), range, language);
        let theme_search = create_theme_search(cx, weak.clone(), language);
        let board = create_board(cx, weak, &initial_position);
        let clock = cx.new(|cx| render_clock::SolveClockView::new(access.clone(), cx));
        let mut view = Self {
            access,
            snapshot: None,
            clock,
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
            filter_open: false,
            theme_query: String::new(),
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
                self.clock
                    .update(cx, |clock, cx| clock.set_snapshot(None, cx));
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
        let events = connect_puzzles::sound_events(self.snapshot.as_deref(), &next);
        self.snapshot = Some(Arc::clone(&next));
        self.clock
            .update(cx, |clock, cx| clock.set_snapshot(Some(next), cx));
        self.sync_filter_fields(cx);
        self.sync_board(cx);
        self.schedule_next_timer(cx);
        for event in events {
            self.emit_event(event, cx);
        }
        cx.notify();
    }

    pub(super) fn submit_uci(&mut self, uci: String, cx: &mut Context<Self>) {
        self.dispatch(PuzzleAction::SubmitMove(uci), cx);
    }

    pub(super) fn dispatch(&mut self, action: PuzzleAction, cx: &mut Context<Self>) {
        let now = self.access.now(cx);
        if let Some(update) = self.access.update(cx, action, now) {
            if let Some(pgn) = update.open_game {
                self.emit_event(SolvePuzzlesEvent::OpenGame { pgn }, cx);
            }
            self.install_snapshot(update.snapshot, cx);
        } else {
            self.snapshot = None;
            self.clock
                .update(cx, |clock, cx| clock.set_snapshot(None, cx));
            cx.notify();
        }
    }

    #[cfg(test)]
    pub(super) fn current_elapsed_ms(&self, snapshot: &PuzzleSnapshot, cx: &App) -> u64 {
        render_clock::elapsed_ms(&self.access, snapshot, cx)
    }

    #[cfg(test)]
    pub(super) fn clock_text(&self, cx: &App) -> String {
        let _ = cx;
        self.clock.read(cx).text()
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

    pub(super) fn refresh_after_bounds(&mut self, cx: &mut Context<Self>) {
        self.sync_board(cx);
        cx.notify();
    }

    pub(super) fn sync_board(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.as_ref() else {
            return;
        };
        let state = describe_board_state::board_state(
            snapshot,
            self.board_side,
            crate::draw_board::BoardDisplay::current(cx).coordinates,
        );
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

    pub(super) fn sync_board_side(&mut self, side: f32, cx: &mut Context<Self>) {
        if (self.board_side - side).abs() > 0.5 {
            self.board_side = side;
            self.sync_board(cx);
        }
    }
}

fn create_min_input(
    cx: &mut Context<SolvePuzzlesView>,
    weak: WeakEntity<SolvePuzzlesView>,
    range: (u16, u16),
    language: Language,
) -> Entity<TextInputView> {
    cx.new(move |cx| {
        let mut input = TextInputView::new(
            cx,
            tr!(language, "solve.filter.min.placeholder"),
            tr!(language, "solve.filter.min.label"),
            false,
        );
        input.set_text(&range.0.to_string(), cx);
        input.on_submit(move |_, _, app| {
            drop(weak.update(app, |view, cx| view.apply_filter_from_fields(cx)));
        })
    })
}

fn create_max_input(
    cx: &mut Context<SolvePuzzlesView>,
    weak: WeakEntity<SolvePuzzlesView>,
    range: (u16, u16),
    language: Language,
) -> Entity<TextInputView> {
    cx.new(move |cx| {
        let mut input = TextInputView::new(
            cx,
            tr!(language, "solve.filter.max.placeholder"),
            tr!(language, "solve.filter.max.label"),
            false,
        );
        input.set_text(&range.1.to_string(), cx);
        input.on_submit(move |_, _, app| {
            drop(weak.update(app, |view, cx| view.apply_filter_from_fields(cx)));
        })
    })
}

fn create_theme_search(
    cx: &mut Context<SolvePuzzlesView>,
    weak: WeakEntity<SolvePuzzlesView>,
    language: Language,
) -> Entity<TextInputView> {
    cx.new(move |cx| {
        TextInputView::new(
            cx,
            tr!(language, "solve.filter.theme_search.placeholder"),
            tr!(language, "solve.filter.theme_search.label"),
            false,
        )
        .on_change(move |text, app| update_theme_query(&weak, text, app))
    })
}

fn update_theme_query(weak: &WeakEntity<SolvePuzzlesView>, text: String, app: &mut App) {
    drop(weak.update(app, |view, cx| {
        view.theme_query = text;
        cx.notify();
    }));
}

fn create_board(
    cx: &mut Context<SolvePuzzlesView>,
    weak: WeakEntity<SolvePuzzlesView>,
    position: &Chess,
) -> Entity<EnterMoveView> {
    cx.new(|cx| {
        let view = EnterMoveView::new(cx, position);
        view.on_intent(move |intent, _window, app| {
            if let Intent::Move(mv) = intent {
                defer_board_move(weak.clone(), *mv, app);
            }
        })
    })
}

fn defer_board_move(weak: WeakEntity<SolvePuzzlesView>, mv: Move, app: &mut App) {
    let uci = UciMove::from_move(mv, CastlingMode::Standard).to_string();
    app.defer(move |cx| {
        drop(weak.update(cx, |view, cx| view.submit_uci(uci, cx)));
    });
}

fn parse_rating(text: &str) -> Option<u16> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.len() > 5 {
        return None;
    }
    trimmed.parse::<u16>().ok().filter(|value| *value <= 4000)
}

impl Focusable for SolvePuzzlesView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.root_focus.clone()
    }
}

impl Render for SolvePuzzlesView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let body = self.render_body(cx);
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
