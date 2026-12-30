//! The whole-game review view: start form, progress, report and edits.

mod build_commands;
mod format_score;
mod press_keys;
mod read_state;
mod render_chart;
mod render_mistakes;
mod render_problem;
mod render_rating;
mod render_result;
mod render_shell;
mod render_start;
mod render_status;
mod translate_errors;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui::{
    App, Context, Entity, FocusHandle, Focusable, IntoElement, ListAlignment, ListState, Render,
    SharedString, Window, div, prelude::*, px,
};
use kingfisher_app::review_game::{ReviewError, ReviewLimit, ReviewSettings, ReviewStatus};
use kingfisher_domain::game_tree::NodeId;
use kingfisher_domain::rate_moves::MoveQuality;

use self::build_commands::command_key;

pub use self::build_commands::{Command, CommandId};
pub use self::read_state::{ReviewAccess, ReviewAction, ReviewEngineChoice, ReviewGameState};
use crate::apply_theme::Theme;
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

type ReviewEventHandler = Rc<dyn Fn(ReviewGameEvent, &mut App)>;

/// Events the review view reports to its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReviewGameEvent {
    /// Show one node of the game tree.
    ShowNode(NodeId),
    /// Apply the report edits to the game.
    ApplyEdits,
    /// Open the engine installation flow.
    InstallEngine,
}

/// The review view rendered in a game tab's report side panel.
pub struct ReviewGameView {
    access: ReviewAccess,
    state: Option<ReviewGameState>,
    event_handler: ReviewEventHandler,
    action_error: Option<ReviewError>,
    focus_handle: FocusHandle,
    limit_input: Entity<TextInputView>,
    mistakes: Vec<usize>,
    mistake_list: ListState,
}

impl ReviewGameView {
    /// Creates the view from its tab access.
    pub fn new(access: ReviewAccess, cx: &mut Context<Self>) -> Self {
        let state = access.read(cx);
        let initial_limit = state.as_ref().map_or_else(
            || limit_text(ReviewLimit::default()),
            |state| limit_text(state.settings.limit),
        );
        let weak = cx.weak_entity();
        let language = Language::current(cx);
        let placeholder = tr!(language, "review.limit.placeholder");
        let aria = tr!(language, "review.limit.input");
        let limit_input = cx.new(|cx| {
            let change_weak = weak.clone();
            let submit_weak = weak;
            TextInputView::new(cx, placeholder, aria, false)
                .with_max_length(12)
                .on_change(move |text, cx| {
                    defer_limit_update(change_weak.clone(), text, cx);
                })
                .on_submit(move |text, _, cx| {
                    defer_limit_update(submit_weak.clone(), text, cx);
                })
        });
        limit_input.update(cx, |input, cx| input.set_text(&initial_limit, cx));
        let mut view = Self {
            access,
            state,
            event_handler: Rc::new(|_, _| {}),
            action_error: None,
            focus_handle: cx.focus_handle(),
            limit_input,
            mistakes: Vec::new(),
            mistake_list: ListState::new(0, ListAlignment::Top, px(64.0)),
        };
        view.sync_mistakes();
        view
    }

    /// Sets the callback that receives view events.
    pub fn set_event_handler(&mut self, handler: impl Fn(ReviewGameEvent, &mut App) + 'static) {
        self.event_handler = Rc::new(handler);
    }

    /// Reads the access again and redraws when the owner changed.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let next = self.access.read(cx);
        self.install_state(next, cx);
    }

    /// The current state, if the tab still exists.
    pub fn snapshot(&self) -> Option<&ReviewGameState> {
        self.state.as_ref()
    }

    /// The command table with names, keys and enabled states.
    pub fn commands(&self, language: Language) -> Vec<Command> {
        build_commands::build_commands(self.state.as_ref(), self.action_error.is_some(), language)
    }

    pub(super) fn command_entry(&self, id: CommandId, language: Language, _cx: &App) -> Command {
        let entry = self
            .commands(language)
            .into_iter()
            .find(|command| command.id == id);
        entry.unwrap_or(Command {
            id,
            name: "",
            key: command_key(id),
            enabled: false,
        })
    }

    fn command_enabled(&self, id: CommandId, cx: &App) -> bool {
        self.command_entry(id, Language::current(cx), cx).enabled
    }

    fn install_state(&mut self, next: Option<ReviewGameState>, cx: &mut Context<Self>) {
        self.state = next;
        self.sync_mistakes();
        self.sync_limit_text(cx);
        cx.notify();
    }

    fn sync_limit_text(&mut self, cx: &mut Context<Self>) {
        let Some(state) = self.state.as_ref() else {
            return;
        };
        let expected = limit_text(state.settings.limit);
        let current = self.limit_input.read(cx).text();
        if current != expected {
            self.limit_input.update(cx, |input, cx| {
                input.set_text(&expected, cx);
                input.set_validation(None, cx);
            });
        }
    }

    fn sync_mistakes(&mut self) {
        let report = self
            .state
            .as_ref()
            .filter(|state| state.snapshot.status == ReviewStatus::Finished)
            .and_then(|state| state.snapshot.report.as_ref());
        let mistakes: Vec<usize> = report.map_or_else(Vec::new, |report| {
            report
                .moves
                .iter()
                .enumerate()
                .filter(|(_, item)| is_mistake(item.quality))
                .map(|(index, _)| index)
                .collect()
        });
        if mistakes == self.mistakes {
            return;
        }
        self.mistakes = mistakes;
        self.mistake_list.reset(self.mistakes.len());
    }

    fn dispatch_action(&mut self, action: &ReviewAction, cx: &mut Context<Self>) {
        match self.access.update(cx, action) {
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

    fn update_settings(&mut self, settings: ReviewSettings, cx: &mut Context<Self>) {
        self.dispatch_action(&ReviewAction::UpdateSettings(settings), cx);
    }

    fn update_limit_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let Some(settings) = self.state.as_ref().map(|state| state.settings.clone()) else {
            return;
        };
        let current = settings.limit;
        match parse_limit(text, current) {
            Some(limit) if limit == current => {
                self.set_limit_validation(None, cx);
            }
            Some(limit) => {
                self.set_limit_validation(None, cx);
                let mut settings = settings;
                settings.limit = limit;
                self.update_settings(settings, cx);
            }
            None => {
                let language = Language::current(cx);
                self.set_limit_validation(Some(tr!(language, "review.limit.invalid")), cx);
            }
        }
    }

    fn set_limit_validation(&mut self, message: Option<&'static str>, cx: &mut Context<Self>) {
        self.limit_input.update(cx, |input, cx| {
            input.set_validation(message.map(SharedString::from), cx);
        });
    }

    fn change_limit_kind(&mut self, kind: LimitKind, cx: &mut Context<Self>) {
        let Some(settings) = self.state.as_ref().map(|state| state.settings.clone()) else {
            return;
        };
        if kind.matches(settings.limit) {
            return;
        }
        let mut settings = settings;
        settings.limit = kind.default_limit();
        self.update_settings(settings, cx);
    }

    fn select_engine(&mut self, id: &kingfisher_app::run_engine::EngineId, cx: &mut Context<Self>) {
        let Some(settings) = self.state.as_ref().map(|state| state.settings.clone()) else {
            return;
        };
        let mut settings = settings;
        settings.engine = Some(id.clone());
        self.update_settings(settings, cx);
    }

    fn execute_command(&mut self, id: CommandId, cx: &mut Context<Self>) {
        match id {
            CommandId::Start => self.dispatch_action(&ReviewAction::Start, cx),
            CommandId::Cancel => self.dispatch_action(&ReviewAction::Cancel, cx),
            CommandId::Resume => self.dispatch_action(&ReviewAction::Resume, cx),
            CommandId::ApplyEdits => self.emit_event(ReviewGameEvent::ApplyEdits, cx),
            CommandId::InstallEngine => self.emit_event(ReviewGameEvent::InstallEngine, cx),
            CommandId::DismissError => {
                self.action_error = None;
                cx.notify();
            }
        }
    }
}

impl Focusable for ReviewGameView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ReviewGameView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let header = self.render_panel_header(language, cx);
        let notices = self.render_notices(cx);
        let body = self.render_body(window, cx);
        div()
            .id("review-game-view")
            .debug_selector(|| "review-game-view".to_owned())
            .role(gpui::Role::Group)
            .aria_label(tr!(language, "review.view.label"))
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .track_focus(&self.focus_handle)
            .capture_key_down(cx.listener(Self::on_key_capture))
            .bg(theme.palette.panel)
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
                    .child(header)
                    .children(notices),
            )
            .child(body)
    }
}

fn defer_limit_update(weak: gpui::WeakEntity<ReviewGameView>, text: String, cx: &mut App) {
    cx.defer(move |cx| {
        drop(weak.update(cx, |view, cx| view.update_limit_text(&text, cx)));
    });
}

/// The three search limit kinds of the start form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LimitKind {
    /// Milliseconds per position.
    Time,
    /// Plies per position.
    Depth,
    /// Nodes per position.
    Nodes,
}

impl LimitKind {
    pub(super) const ALL: [Self; 3] = [Self::Time, Self::Depth, Self::Nodes];

    pub(super) fn matches(self, limit: ReviewLimit) -> bool {
        matches!(
            (self, limit),
            (Self::Time, ReviewLimit::Time { .. })
                | (Self::Depth, ReviewLimit::Depth { .. })
                | (Self::Nodes, ReviewLimit::Nodes { .. })
        )
    }

    pub(super) fn default_limit(self) -> ReviewLimit {
        match self {
            Self::Time => ReviewLimit::Time { millis: 500 },
            Self::Depth => ReviewLimit::Depth { plies: 12 },
            Self::Nodes => ReviewLimit::Nodes { nodes: 1_000_000 },
        }
    }
}

fn limit_text(limit: ReviewLimit) -> String {
    match limit {
        ReviewLimit::Time { millis } => millis.to_string(),
        ReviewLimit::Depth { plies } => plies.to_string(),
        ReviewLimit::Nodes { nodes } => nodes.to_string(),
    }
}

fn parse_limit(text: &str, current: ReviewLimit) -> Option<ReviewLimit> {
    let text = text.trim();
    match current {
        ReviewLimit::Time { .. } => text
            .parse::<u64>()
            .ok()
            .filter(|value| *value > 0)
            .map(|millis| ReviewLimit::Time { millis }),
        ReviewLimit::Depth { .. } => text
            .parse::<u32>()
            .ok()
            .filter(|value| *value > 0)
            .map(|plies| ReviewLimit::Depth { plies }),
        ReviewLimit::Nodes { .. } => text
            .parse::<u64>()
            .ok()
            .filter(|value| *value > 0)
            .map(|nodes| ReviewLimit::Nodes { nodes }),
    }
}

fn is_mistake(quality: Option<MoveQuality>) -> bool {
    matches!(quality, Some(MoveQuality::Mistake | MoveQuality::Blunder))
}
