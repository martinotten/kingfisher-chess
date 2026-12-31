//! The whole-game review view: start form, progress, report and edits.

mod build_commands;
mod draw_chart;
mod format_score;
mod press_keys;
mod read_limit;
mod read_state;
mod render_chart;
mod render_mistakes;
mod render_rating;
mod render_result;
mod render_shell;
mod render_start;
mod render_status;
mod translate_errors;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Focusable, IntoElement, ListAlignment, ListState,
    Pixels, Render, SharedString, Window, div, prelude::*, px,
};
use kingfisher_app::review_game::{ReviewError, ReviewLimit, ReviewSettings, ReviewStatus};
use kingfisher_domain::game_tree::NodeId;
use kingfisher_domain::rate_moves::MoveQuality;

use self::build_commands::command_key;

use self::read_limit::{LimitKind, defer_limit_update, limit_text, parse_limit};

pub use self::build_commands::{Command, CommandId};
pub use self::read_state::{ReviewAccess, ReviewAction, ReviewEngineChoice, ReviewGameState};
use crate::apply_theme::Theme;
use crate::assign_keys::NamedCommand;
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

/// The commands with keys of their own; the game editor starts a review with its own command.
pub(crate) fn key_commands(language: Language) -> Vec<NamedCommand> {
    let commands = build_commands::build_commands(None, false, false, language);
    let own = commands
        .into_iter()
        .filter(|entry| entry.id == CommandId::Cancel);
    let named = own.map(|entry| NamedCommand {
        name: entry.name,
        command: entry.key,
    });
    named.collect()
}

type ReviewEventHandler = Rc<dyn Fn(ReviewGameEvent, &mut App)>;

/// Events the review view reports to its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReviewGameEvent {
    /// Show one node of the game tree.
    ShowNode(NodeId),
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
    mistakes_focus: FocusHandle,
    mistake_list: ListState,
    chart_focus: FocusHandle,
    chart_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    chart_hover: Option<usize>,
    /// Whether the chart shows how likely each result is.
    show_chances: bool,
    chart_dragging: bool,
    chart_drag_index: Option<usize>,
    /// Whether the start form covers an earlier report.
    form_open: bool,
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
            mistakes_focus: cx.focus_handle().tab_stop(true).tab_index(0),
            mistake_list: ListState::new(0, ListAlignment::Top, px(64.0)),
            chart_focus: cx.focus_handle().tab_stop(true).tab_index(0),
            chart_bounds: Rc::new(RefCell::new(None)),
            chart_hover: None,
            show_chances: false,
            chart_dragging: false,
            chart_drag_index: None,
            form_open: false,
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
        build_commands::build_commands(
            self.state.as_ref(),
            self.form_open,
            self.action_error.is_some(),
            language,
        )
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
        if next
            .as_ref()
            .is_some_and(|state| state.snapshot.is_running())
        {
            self.form_open = false;
        }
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

    /// Starts a review with the remembered settings when that is possible.
    pub fn start(&mut self, cx: &mut Context<Self>) {
        if self.command_enabled(CommandId::Start, cx) {
            self.execute_command(CommandId::Start, cx);
        }
    }

    fn show_form(&mut self, open: bool, cx: &mut Context<Self>) {
        self.form_open = open;
        cx.notify();
    }

    fn execute_command(&mut self, id: CommandId, cx: &mut Context<Self>) {
        match id {
            CommandId::Start => self.dispatch_action(&ReviewAction::Start, cx),
            CommandId::Cancel => self.dispatch_action(&ReviewAction::Cancel, cx),
            CommandId::Resume => self.dispatch_action(&ReviewAction::Resume, cx),
            CommandId::ApplyEdits => self.dispatch_action(&ReviewAction::ApplyReport, cx),
            CommandId::NewReport => self.show_form(true, cx),
            CommandId::BackToReport => self.show_form(false, cx),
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
            .when(!notices.is_empty(), |view| {
                view.child(div().w_full().p(px(theme.spacing.md)).children(notices))
            })
            .child(body)
    }
}

fn is_mistake(quality: Option<MoveQuality>) -> bool {
    matches!(
        quality,
        Some(MoveQuality::Dubious | MoveQuality::Mistake | MoveQuality::Blunder)
    )
}
