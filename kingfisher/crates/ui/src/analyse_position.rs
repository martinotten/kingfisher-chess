//! The live analysis view of one game tab: engines, lines, eval bar and arrows.

mod build_arrows;
mod connect_analysis;
mod format_score;
mod render_analysis;
mod render_analysis_lines;
mod render_engine_card;
mod render_eval_bar;
mod render_line_parts;
mod translate_errors;

#[cfg(test)]
mod tests;

use kingfisher_app::run_engine::EngineId;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::{App, Context, FocusHandle, Render, Task, Window};
use kingfisher_app::analyse_position::{AnalyseError, AnalysisSnapshot};
use shakmaty::Move;

use crate::draw_board::Orientation;
use crate::translate_text::{Language, tr};

pub use self::build_arrows::{arrow_width, build_board_arrows};
pub use self::connect_analysis::{AnalysisAccess, AnalysisAction};
pub use self::format_score::top_score;
pub use self::render_eval_bar::EvalBar;
pub(crate) use self::translate_errors::engine_error_problem;

/// The delay between two drawn analysis updates.
pub const UPDATE_INTERVAL: Duration = Duration::from_millis(50);

/// Events the analysis view reports to its owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AnalysisEvent {
    /// The user clicked a move of a principal variation.
    PlayLine {
        /// Moves of the line up to and including the clicked move.
        moves: Vec<Move>,
    },
    /// The user asked to install an engine.
    InstallEngine,
    /// The user wants the lines exchanged with this engine in the clipboard.
    CopyLog(EngineId),
}

/// Identity of a command of the analysis view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandId {
    /// Install an engine from the empty state.
    InstallEngine,
    /// Dismiss the action error notice.
    DismissError,
}

/// One command with its translated name, key and enabled state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    /// Stable identity.
    pub id: CommandId,
    /// Translated visible name.
    pub name: &'static str,
    /// Default key, empty when unbound.
    pub key: &'static str,
    /// Whether the command currently applies.
    pub enabled: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct LineKey {
    engine: EngineId,
    index: usize,
}

type AnalysisEventHandler = Rc<dyn Fn(AnalysisEvent, &mut App)>;

/// The live analysis view rendered inside one game tab.
pub struct AnalysisView {
    access: AnalysisAccess,
    displayed: Option<AnalysisSnapshot>,
    pending: Option<AnalysisSnapshot>,
    cooldown: bool,
    cooldown_task: Option<Task<()>>,
    event_handler: Option<AnalysisEventHandler>,
    action_error: Option<AnalyseError>,
    draws: u64,
    orientation: Orientation,
    line_focus: HashMap<LineKey, FocusHandle>,
    line_cursors: HashMap<LineKey, usize>,
    pressed_token: Option<(LineKey, usize, Vec<Move>)>,
}

impl AnalysisView {
    /// Creates the view from its tab access.
    pub fn new(access: AnalysisAccess, cx: &mut Context<Self>) -> Self {
        let displayed = access.read(cx);
        Self {
            access,
            displayed,
            pending: None,
            cooldown: false,
            cooldown_task: None,
            event_handler: None,
            action_error: None,
            draws: 0,
            orientation: Orientation::WhiteBottom,
            line_focus: HashMap::new(),
            line_cursors: HashMap::new(),
            pressed_token: None,
        }
    }

    /// Shows the boards of the lines from the same side as the board of the game.
    pub fn set_orientation(&mut self, orientation: Orientation) {
        self.orientation = orientation;
    }

    /// Sets the callback that receives view events.
    pub fn set_event_handler(&mut self, handler: impl Fn(AnalysisEvent, &mut App) + 'static) {
        self.event_handler = Some(Rc::new(handler));
    }

    /// Reads the analysis again and draws at most one update per 50 ms.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let next = self.access.read(cx);
        match next {
            Some(next) => self.receive_snapshot(next, cx),
            None => self.clear_displayed(cx),
        }
    }

    /// The snapshot currently drawn by the view.
    pub fn snapshot(&self) -> Option<&AnalysisSnapshot> {
        self.displayed.as_ref()
    }

    /// Whether a principal variation line currently owns keyboard focus.
    pub fn line_focused(&self, window: &Window, cx: &App) -> bool {
        self.line_focus
            .values()
            .any(|handle| handle.contains_focused(window, cx))
    }

    fn line_cursor(&self, key: &LineKey, window: &Window, cx: &App) -> Option<usize> {
        let focused = self
            .line_focus
            .get(key)
            .is_some_and(|handle| handle.contains_focused(window, cx));
        focused.then(|| self.line_cursors.get(key).copied().unwrap_or(0))
    }

    /// The command table with names, keys and enabled states.
    pub fn commands(&self, language: Language) -> Vec<Command> {
        let empty = self
            .displayed
            .as_ref()
            .is_none_or(|snapshot| snapshot.engines.is_empty());
        vec![
            Command {
                id: CommandId::InstallEngine,
                name: tr!(language, "analysis.empty.install"),
                key: "",
                enabled: empty,
            },
            Command {
                id: CommandId::DismissError,
                name: tr!(language, "common.dismiss"),
                key: "",
                enabled: self.action_error.is_some(),
            },
        ]
    }

    pub(crate) fn emit_event(&self, event: AnalysisEvent, cx: &mut App) {
        if let Some(handler) = &self.event_handler {
            handler(event, cx);
        }
    }

    fn receive_snapshot(&mut self, next: AnalysisSnapshot, cx: &mut Context<Self>) {
        if self.displayed.as_ref() == Some(&next) {
            self.pending = None;
            return;
        }
        if self.pending.as_ref() == Some(&next) {
            return;
        }
        if self.cooldown {
            self.pending = Some(next);
            return;
        }
        self.show_snapshot(next, cx);
    }

    fn show_snapshot(&mut self, next: AnalysisSnapshot, cx: &mut Context<Self>) {
        self.apply_displayed(next, cx);
        self.start_cooldown(cx);
    }

    fn apply_displayed(&mut self, next: AnalysisSnapshot, cx: &mut Context<Self>) {
        let position_changed = self
            .displayed
            .as_ref()
            .is_some_and(|old| old.position != next.position);
        if position_changed {
            self.line_cursors.clear();
        }
        self.displayed = Some(next);
        self.drop_stale_lines();
        self.draws = self.draws.wrapping_add(1);
        cx.notify();
    }

    fn drop_stale_lines(&mut self) {
        let snapshot = self.displayed.as_ref();
        self.line_focus.retain(|key, _| line_exists(snapshot, key));
        self.line_cursors
            .retain(|key, _| line_exists(snapshot, key));
    }

    fn clear_displayed(&mut self, cx: &mut Context<Self>) {
        self.pending = None;
        if self.displayed.take().is_some() {
            self.line_focus.clear();
            self.line_cursors.clear();
            cx.notify();
        }
    }

    fn start_cooldown(&mut self, cx: &mut Context<Self>) {
        if self.cooldown_task.is_some() {
            return;
        }
        self.cooldown = true;
        let task = cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(UPDATE_INTERVAL).await;
            drop(weak.update(cx, |view, cx| view.finish_cooldown(cx)));
        });
        self.cooldown_task = Some(task);
    }

    fn finish_cooldown(&mut self, cx: &mut Context<Self>) {
        self.cooldown_task = None;
        self.cooldown = false;
        if let Some(next) = self.pending.take() {
            self.apply_displayed(next, cx);
            self.start_cooldown(cx);
        }
    }

    fn toggle_engine(&mut self, engine: EngineId, enabled: bool, cx: &mut Context<Self>) {
        let action = AnalysisAction::SetEngineEnabled { engine, enabled };
        match self.access.update(cx, &action) {
            Ok(Some(next)) => {
                self.action_error = None;
                self.receive_snapshot(next, cx);
            }
            Ok(None) => self.clear_displayed(cx),
            Err(error) => {
                self.action_error = Some(error);
                cx.notify();
            }
        }
    }
}

impl Render for AnalysisView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        self.render_analysis(window, cx)
    }
}

fn line_exists(snapshot: Option<&AnalysisSnapshot>, key: &LineKey) -> bool {
    snapshot
        .and_then(|snapshot| snapshot.engine(&key.engine))
        .and_then(|engine| engine.lines.lines().get(key.index))
        .is_some()
}
