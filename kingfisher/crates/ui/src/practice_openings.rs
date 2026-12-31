//! The opening practice view: overview, training board and session result.

mod build_commands;
mod choose_repertoire;
mod press_keys;
mod read_state;
mod render_actions;
mod render_feedback;
mod render_layout;
mod render_lists;
mod render_loading;
mod render_overview;
mod render_result;
mod render_training;
mod translate_errors;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable, IntoElement,
    ListAlignment, ListState, Pixels, Render, WeakEntity, Window, div, prelude::*, px,
};
use kingfisher_app::practice_openings::{
    PositionKey, PracticeAction, PracticeError, PracticeFeedback, PracticeScreen,
    PracticeViewState, SessionTotals,
};
use shakmaty::Chess;

use crate::apply_theme::Theme;
use crate::assign_keys::NamedCommand;
pub(super) use crate::enter_move::{BoardState, EnterMoveView, Intent, square_name};
use crate::translate_text::{Language, format_integer, tr};

pub use self::build_commands::{Command, CommandId};
pub use self::choose_repertoire::{
    ChooseRepertoireEvent, ChooseRepertoireState, ChooseRepertoireView,
};
pub(crate) use self::translate_errors::practice_error_problem;

pub use self::read_state::PracticeAccess;

const DIFFICULT_ROW_HEIGHT: f32 = 48.0;
const GAP_ROW_HEIGHT: f32 = 48.0;

/// The commands with a key, for the list of keys.
pub(crate) fn key_commands(language: Language) -> Vec<NamedCommand> {
    let commands = build_commands::build_commands(None, language).into_iter();
    let named = commands.map(|entry| NamedCommand {
        name: entry.name,
        command: entry.key,
    });
    named
        .filter(|entry| !entry.command.keys.is_empty())
        .collect()
}

type PracticeEventHandler = Rc<dyn Fn(PracticeOpeningsEvent, &mut App)>;

/// Events the practice view reports to its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PracticeOpeningsEvent {
    /// Show a position in the repertoire file, to work on it there.
    OpenPosition(PositionKey),
    /// Choose another repertoire for this tab.
    ChooseRepertoire,
    /// Find common replies in the games of a database.
    CompareGames,
    /// Give up the running comparison.
    StopComparing,
    /// A correct answer move was played on the practice board.
    MovePlayed {
        /// Standard algebraic notation of the played move.
        san: String,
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
    bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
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
            bounds: Rc::new(RefCell::new(None)),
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
        let played = correct_move_sound(self.state.as_ref(), next.as_ref());
        self.state = next;
        self.sync_lists();
        self.sync_board(cx);
        if let Some(san) = played {
            self.emit_event(PracticeOpeningsEvent::MovePlayed { san }, cx);
        }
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
            CommandId::ChooseRepertoire => {
                self.emit_event(PracticeOpeningsEvent::ChooseRepertoire, cx);
                return;
            }
        };
        self.dispatch_action(action, cx);
    }

    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = Theme::current(cx);
        self.stage_board(cx);
        let Some(state) = self.state.as_ref() else {
            let language = Language::current(cx);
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
        match &state.screen {
            PracticeScreen::Overview => self.render_overview(state, window, cx).into_any_element(),
            PracticeScreen::Loading(color) => self.render_loading(*color, cx).into_any_element(),
            PracticeScreen::Training(training) => self
                .render_training(training, window, cx)
                .into_any_element(),
            PracticeScreen::Result(result) => self.render_result(result, cx).into_any_element(),
        }
    }
}

fn correct_move_sound(
    previous: Option<&PracticeViewState>,
    next: Option<&PracticeViewState>,
) -> Option<String> {
    let next_feedback = match &next?.screen {
        PracticeScreen::Training(training) => training.feedback.as_ref()?,
        PracticeScreen::Overview | PracticeScreen::Loading(_) | PracticeScreen::Result(_) => {
            return None;
        }
    };
    let previous_feedback = previous.and_then(|state| match &state.screen {
        PracticeScreen::Training(training) => training.feedback.as_ref(),
        PracticeScreen::Overview | PracticeScreen::Loading(_) | PracticeScreen::Result(_) => None,
    });
    if previous_feedback == Some(next_feedback) {
        return None;
    }
    match next_feedback {
        PracticeFeedback::Correct {
            played: Some(san), ..
        } => Some(san.clone()),
        _ => None,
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
            .relative()
            .track_focus(&self.focus_handle)
            .capture_key_down(cx.listener(Self::on_key_capture))
            .child(self.bounds_probe(cx.weak_entity()))
            .bg(theme.palette.background)
            .text_color(theme.palette.text)
            .when(!notices.is_empty(), |view| {
                let notices = div()
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.sm))
                    .children(notices);
                view.child(notices.w_full().p(px(theme.spacing.md)))
            })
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
