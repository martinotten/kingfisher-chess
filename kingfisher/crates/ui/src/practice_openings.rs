//! The opening practice view: overview, training board and session result.

mod build_commands;
mod press_keys;
mod read_state;
mod render_actions;
mod render_lists;
mod render_overview;
mod render_problem;
mod render_result;
mod render_training;
mod translate_errors;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, FocusHandle, Focusable, IntoElement, ListAlignment,
    ListState, Render, WeakEntity, Window, div, prelude::*, px,
};
use kingfisher_app::practice_openings::{Color, Hint, PracticeError, SessionTotals};
use shakmaty::Chess;

use crate::apply_theme::{Theme, panel_header};
use crate::draw_board::{Circle, Coordinates, Orientation, ShapeColor};
use crate::enter_move::{BoardState, EnterMoveView, Intent};
use crate::translate_text::{Language, format_integer, tr};

pub use self::build_commands::{Command, CommandId};
pub use self::read_state::{
    PracticeAccess, PracticeAction, PracticeFeedback, PracticeResult, PracticeSaveState,
    PracticeScreen, PracticeTraining, PracticeViewState,
};

const DIFFICULT_ROW_HEIGHT: f32 = 64.0;
const GAP_ROW_HEIGHT: f32 = 56.0;

type PracticeEventHandler = Rc<dyn Fn(PracticeOpeningsEvent, &mut App)>;

/// Events the practice view reports to its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PracticeOpeningsEvent {
    /// Open a line from the repertoire as a game.
    OpenLine {
        /// SAN moves from the repertoire root.
        line: Vec<String>,
        /// Colour of the repertoire.
        color: Color,
    },
}

/// The opening practice view rendered in one tab.
pub struct PracticeOpeningsView {
    access: PracticeAccess,
    state: Option<PracticeViewState>,
    event_handler: PracticeEventHandler,
    action_error: Option<PracticeError>,
    focus_handle: FocusHandle,
    board: Entity<EnterMoveView>,
    board_side: f32,
    difficult_list: ListState,
    gap_list: ListState,
    difficult_count: usize,
    gap_count: usize,
}

impl PracticeOpeningsView {
    /// Creates the practice view from its tab access.
    pub fn new(access: PracticeAccess, cx: &mut Context<Self>) -> Self {
        let state = access.read(cx);
        let difficult_count = state
            .as_ref()
            .map_or(0, |state| state.stats.difficult_lines.len());
        let gap_count = state.as_ref().map_or(0, |state| state.gaps.gaps.len());
        let weak = cx.weak_entity();
        let board = cx.new(|cx| {
            EnterMoveView::new(cx, &Chess::default()).on_intent(move |intent, window, cx| {
                request_board_intent(&weak, intent, window, cx);
            })
        });
        let mut view = Self {
            access,
            state,
            event_handler: Rc::new(|_, _| {}),
            action_error: None,
            focus_handle: cx.focus_handle(),
            board,
            board_side: 360.0,
            difficult_list: ListState::new(
                difficult_count,
                ListAlignment::Top,
                px(DIFFICULT_ROW_HEIGHT),
            ),
            gap_list: ListState::new(gap_count, ListAlignment::Top, px(GAP_ROW_HEIGHT)),
            difficult_count,
            gap_count,
        };
        view.sync_board(cx);
        view
    }

    /// Sets the callback that receives view events.
    pub fn set_event_handler(
        &mut self,
        handler: impl Fn(PracticeOpeningsEvent, &mut App) + 'static,
    ) {
        self.event_handler = Rc::new(handler);
    }

    /// Reads the access again and redraws when the owner changed.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let next = self.access.read(cx);
        self.install_state(next, cx);
    }

    /// The current state, if the tab still exists.
    pub fn snapshot(&self) -> Option<&PracticeViewState> {
        self.state.as_ref()
    }

    /// The command table with names, keys and enabled states.
    pub fn commands(&self, language: Language) -> Vec<Command> {
        build_commands::build_commands(self.state.as_ref(), language)
    }

    fn install_state(&mut self, next: Option<PracticeViewState>, cx: &mut Context<Self>) {
        self.state = next;
        self.sync_lists();
        self.sync_board(cx);
        cx.notify();
    }

    fn sync_lists(&mut self) {
        let difficult = self
            .state
            .as_ref()
            .map_or(0, |state| state.stats.difficult_lines.len());
        if difficult != self.difficult_count {
            self.difficult_count = difficult;
            self.difficult_list.reset(difficult);
        }
        let gaps = self.state.as_ref().map_or(0, |state| state.gaps.gaps.len());
        if gaps != self.gap_count {
            self.gap_count = gaps;
            self.gap_list.reset(gaps);
        }
    }

    fn sync_board(&mut self, cx: &mut Context<Self>) {
        let state = self.state.as_ref();
        let training = state.and_then(|state| match &state.screen {
            PracticeScreen::Training(training) => Some((state, training)),
            PracticeScreen::Overview | PracticeScreen::Result(_) => None,
        });
        let position = training
            .and_then(|(_, training)| training.card.as_ref())
            .map_or_else(Chess::default, |card| card.position.clone());
        let orientation = match state.map_or(Color::White, |state| state.color) {
            Color::White => Orientation::WhiteBottom,
            Color::Black => Orientation::BlackBottom,
        };
        let read_only = training.is_none_or(|(_, training)| training.feedback.is_some());
        let circles = training
            .and_then(|(_, training)| training.hint.as_ref())
            .map_or_else(Vec::new, hint_circles);
        let board_state = BoardState {
            position,
            last_move: None,
            orientation,
            side: self.board_side,
            coordinates: Coordinates::Outside,
            premove_allowed: false,
            circles,
            arrows: Vec::new(),
            read_only,
        };
        self.board
            .update(cx, |board, cx| board.set_state(board_state, cx));
    }

    fn dispatch_action(&mut self, action: PracticeAction, cx: &mut Context<Self>) {
        match self.access.update(cx, &action) {
            Ok(next) => {
                self.action_error = None;
                self.install_state(next, cx);
            }
            Err(error) => {
                self.action_error = Some(error);
                cx.notify();
            }
        }
    }

    fn submit_move(&mut self, played: shakmaty::Move, cx: &mut Context<Self>) {
        self.dispatch_action(PracticeAction::Answer(played), cx);
    }

    fn execute_command(&mut self, id: CommandId, cx: &mut Context<Self>) {
        let action = match id {
            CommandId::Practice => PracticeAction::StartSession,
            CommandId::RevealHint => PracticeAction::RevealHint,
            CommandId::ShowAnswer => PracticeAction::ShowAnswer,
            CommandId::Next => PracticeAction::Next,
            CommandId::BackToOverview => PracticeAction::BackToOverview,
            CommandId::RetrySave => PracticeAction::RetrySave,
        };
        self.dispatch_action(action, cx);
    }

    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let Some(state) = self.state.clone() else {
            return div()
                .id("practice-missing")
                .debug_selector(|| "practice-missing".to_owned())
                .role(gpui::Role::Status)
                .aria_label(tr!(language, "practice.empty.missing"))
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_color(theme.palette.muted_text)
                        .child(tr!(language, "practice.empty.missing")),
                )
                .into_any_element();
        };
        self.stage_board(window, cx);
        match &state.screen {
            PracticeScreen::Overview => self.render_overview(&state, window, cx).into_any_element(),
            PracticeScreen::Training(training) => self
                .render_training(training, window, cx)
                .into_any_element(),
            PracticeScreen::Result(result) => self.render_result(result, cx).into_any_element(),
        }
    }

    fn stage_board(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let viewport = window.viewport_size();
        let width = f32::from(viewport.width);
        let height = f32::from(viewport.height);
        let narrow = width < 900.0;
        let side = if narrow {
            (width - 48.0).min(height * 0.45).clamp(180.0, 340.0)
        } else {
            (height - 160.0).clamp(240.0, 420.0)
        };
        if (self.board_side - side).abs() > 0.5 {
            self.board_side = side;
            self.sync_board(cx);
        }
    }

    pub(super) fn board_element(&self) -> Entity<EnterMoveView> {
        self.board.clone()
    }
}

impl Focusable for PracticeOpeningsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PracticeOpeningsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let header = panel_header(cx, "practice-title", tr!(language, "practice.panel.title"));
        let notices = self.render_notices(cx);
        let body = self.render_body(window, cx);
        div()
            .id("practice-openings-view")
            .debug_selector(|| "practice-openings-view".to_owned())
            .role(gpui::Role::Group)
            .aria_label(tr!(language, "practice.view.label"))
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .track_focus(&self.focus_handle)
            .capture_key_down(cx.listener(Self::on_key_capture))
            .bg(theme.palette.background)
            .text_color(theme.palette.text)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.sm))
                    .w_full()
                    .min_w_0()
                    .p(px(theme.spacing.md))
                    .border_b_1()
                    .border_color(theme.palette.border)
                    .bg(theme.palette.panel)
                    .child(header)
                    .children(notices),
            )
            .child(
                div()
                    .id("practice-body")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .w_full()
                    .child(body),
            )
    }
}

fn request_board_intent(
    weak: &WeakEntity<PracticeOpeningsView>,
    intent: &Intent,
    window: &mut Window,
    cx: &mut App,
) {
    let Intent::Move(played) = *intent else {
        return;
    };
    let weak = weak.clone();
    window.defer(cx, move |_, cx| {
        drop(weak.update(cx, |view, cx| view.submit_move(played, cx)));
    });
}

fn hint_circles(hint: &Hint) -> Vec<Circle> {
    match hint {
        Hint::Squares { from, to } => from
            .iter()
            .chain(to.iter())
            .map(|square| Circle::new(*square, ShapeColor::Yellow))
            .collect(),
        Hint::Piece { .. } | Hint::Answer { .. } => Vec::new(),
    }
}

/// Formats session totals as accessible labels.
pub(super) fn totals_items(
    language: Language,
    totals: SessionTotals,
) -> Vec<(&'static str, String)> {
    vec![
        (
            tr!(language, "practice.stat.correct"),
            format_integer(language, i64::from(totals.correct)),
        ),
        (
            tr!(language, "practice.stat.wrong"),
            format_integer(language, i64::from(totals.wrong)),
        ),
        (
            tr!(language, "practice.stat.streak"),
            format_integer(language, i64::from(totals.streak)),
        ),
        (
            tr!(language, "practice.stat.best_streak"),
            format_integer(language, i64::from(totals.best_streak)),
        ),
        (
            tr!(language, "practice.stat.remaining"),
            format_integer(language, totals.remaining as i64),
        ),
    ]
}
