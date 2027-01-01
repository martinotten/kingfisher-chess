//! Live analysis wiring, engine list and analysis events for the active tab.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::{App, AppContext as _, ClipboardItem, Context, Entity, Task, WeakEntity};
use kingfisher_app::analyse_position::{AnalyseError, AnalysisSnapshot, arrows_for_lines};
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::edit_game::PlayChoice;
use kingfisher_app::run_engine::{EngineId, write_engine_log};
use shakmaty::Move;

use super::Workspace;
use super::navigate_window::position_path_of;
use super::start_environment::AnalysisControl;
use crate::analyse_position::analyse_error_problem;
use crate::analyse_position::{
    AnalysisAccess, AnalysisAction, AnalysisEvent, AnalysisView, EvalBar, build_board_arrows,
    top_score,
};
use crate::translate_text::Language;

fn defer_analysis_event(
    weak: WeakEntity<Workspace>,
    tab_id: TabId,
    event: AnalysisEvent,
    cx: &mut App,
) {
    super::start_workspace::defer_update(cx, weak, move |workspace, cx| {
        workspace.on_analysis_event(tab_id, event, cx);
    });
}

pub(super) struct ActiveAnalysis {
    pub(super) tab_id: TabId,
    pub(super) control: Rc<dyn AnalysisControl>,
    pub(super) view: Entity<AnalysisView>,
    pub(super) eval: Entity<EvalBar>,
    pub(super) slot: Rc<RefCell<Option<AnalysisSnapshot>>>,
    pub(super) _pump: Task<()>,
}

impl Workspace {
    pub(super) fn start_active_analysis(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        if self.active.analysis.is_some() || self.pages.page() != super::Page::Board {
            return;
        }
        let Some((view_id, game_view)) = self.active.view.clone() else {
            return;
        };
        if view_id != tab_id {
            return;
        }
        let Some(position) = self.active_position_path() else {
            self.report_analysis_error(&AnalyseError::IllegalMove, cx);
            return;
        };
        let control: Rc<dyn crate::open_window::AnalysisControl> = match super::StartAnalysis::start(
            self.services.analysis.start.as_ref(),
            position,
            self.engine_configs(),
        ) {
            Ok(control) => Rc::from(control),
            Err(error) => {
                self.report_analysis_error(&error, cx);
                return;
            }
        };
        let initial = control.snapshot();
        let slot = Rc::new(RefCell::new(Some(initial.clone())));
        let analysis_view = self.create_analysis_view(tab_id, &slot, cx);
        let orientation = self.tab_orientation(tab_id);
        let eval = cx.new(|_| EvalBar::new(orientation));
        game_view.update(cx, |view, cx| {
            view.set_analysis_panel(analysis_view.clone().into(), cx);
            view.set_eval_bar(eval.clone().into(), cx);
        });
        let pump = self.spawn_analysis_pump(tab_id, Rc::clone(&control), cx);
        self.active.analysis = Some(ActiveAnalysis {
            tab_id,
            control,
            view: analysis_view,
            eval,
            slot,
            _pump: pump,
        });
        self.apply_analysis_visuals(tab_id, &initial, cx);
        cx.notify();
    }

    fn report_analysis_error(&mut self, error: &AnalyseError, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        self.emit_problem(analyse_error_problem(language, error), cx);
    }

    fn tab_orientation(&self, tab_id: TabId) -> crate::draw_board::Orientation {
        self.tabs
            .tab(tab_id)
            .and_then(|tab| tab.content().as_game())
            .map_or(crate::draw_board::Orientation::WhiteBottom, |game| {
                crate::edit_game::board_orientation(game.orientation())
            })
    }

    fn create_analysis_view(
        &self,
        tab_id: TabId,
        slot: &Rc<RefCell<Option<AnalysisSnapshot>>>,
        cx: &mut Context<Self>,
    ) -> Entity<AnalysisView> {
        let weak = cx.weak_entity();
        let read_slot = Rc::clone(slot);
        let action_weak = weak.clone();
        let access = AnalysisAccess::new(
            move |_| read_slot.borrow().clone(),
            move |cx, action| {
                action_weak
                    .update(cx, |workspace, cx| {
                        workspace.apply_analysis_action(tab_id, action, cx)
                    })
                    .unwrap_or(Ok(None))
            },
        );
        cx.new(|cx| {
            let mut view = AnalysisView::new(access, cx);
            view.set_event_handler(move |event, cx| {
                defer_analysis_event(weak.clone(), tab_id, event, cx);
            });
            view
        })
    }

    fn spawn_analysis_pump(
        &self,
        tab_id: TabId,
        control: Rc<dyn crate::open_window::AnalysisControl>,
        cx: &mut Context<Self>,
    ) -> Task<()> {
        cx.spawn(
            async move |weak, cx| {
                while wait_analysis_change(weak.clone(), tab_id, Rc::clone(&control), cx).await {}
            },
        )
    }

    pub(super) fn apply_analysis_action(
        &self,
        tab_id: TabId,
        action: &AnalysisAction,
        _cx: &mut Context<Self>,
    ) -> Result<Option<AnalysisSnapshot>, AnalyseError> {
        let Some(active) = self.active.analysis.as_ref() else {
            return Ok(None);
        };
        if active.tab_id != tab_id {
            return Ok(None);
        }
        match action {
            AnalysisAction::SetEngineEnabled { engine, enabled } => {
                active.control.set_engine_enabled(engine, *enabled)?;
                let snapshot = active.control.snapshot();
                *active.slot.borrow_mut() = Some(snapshot.clone());
                Ok(Some(snapshot))
            }
        }
    }

    /// Pauses all engines when one is thinking, otherwise starts them all.
    pub(super) fn toggle_engines(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some(active) = &self.active.analysis else {
            return;
        };
        let control = Rc::clone(&active.control);
        let engines = control.snapshot().engines;
        let enabled = !engines.iter().any(|engine| engine.enabled);
        for engine in engines {
            if let Err(error) = control.set_engine_enabled(&engine.id, enabled) {
                self.report_analysis_error(&error, cx);
                break;
            }
        }
        self.refresh_analysis(tab_id, cx);
    }

    pub(super) fn refresh_analysis(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some(active) = self.active.analysis.as_ref() else {
            return;
        };
        if active.tab_id != tab_id {
            return;
        }
        let snapshot = active.control.snapshot();
        *active.slot.borrow_mut() = Some(snapshot.clone());
        let view = active.view.clone();
        view.update(cx, |view, cx| view.refresh(cx));
        self.apply_analysis_visuals(tab_id, &snapshot, cx);
    }

    pub(super) fn refresh_analysis_at_active(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.tabs.active() {
            self.refresh_analysis(id, cx);
        }
    }

    pub(super) fn apply_analysis_visuals(
        &mut self,
        tab_id: TabId,
        snapshot: &AnalysisSnapshot,
        cx: &mut Context<Self>,
    ) {
        let Some(active) = self.active.analysis.as_ref() else {
            return;
        };
        if active.tab_id != tab_id {
            return;
        }
        let eval = active.eval.clone();
        let lines = active.view.clone();
        let score = top_score(snapshot);
        let orientation = self
            .tabs
            .tab(tab_id)
            .and_then(|tab| tab.content().as_game())
            .map_or(crate::draw_board::Orientation::WhiteBottom, |game| {
                crate::edit_game::board_orientation(game.orientation())
            });
        eval.update(cx, |bar, cx| {
            bar.set_orientation(orientation, cx);
            bar.set_score(score, cx);
        });
        lines.update(cx, |lines, _| lines.set_orientation(orientation));
        let mut lines_by_slot: BTreeMap<usize, &[kingfisher_app::run_engine::SearchLine]> =
            BTreeMap::new();
        for (slot, engine) in snapshot.engines.iter().enumerate() {
            if engine.enabled && !engine.lines.lines().is_empty() {
                lines_by_slot.insert(slot, engine.lines.lines());
            }
        }
        let arrows = build_board_arrows(&arrows_for_lines(&lines_by_slot, false));
        if let Some((id, view)) = self.active.view.clone()
            && id == tab_id
        {
            cx.defer(move |cx| {
                view.update(cx, |view, cx| view.set_analysis_arrows(arrows, cx));
            });
        }
    }

    pub(super) fn on_position_changed(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        if self.tabs.active() != Some(tab_id) {
            return;
        }
        self.refresh_explorer(cx);
        let Some(path) = self
            .tabs
            .tab(tab_id)
            .and_then(|tab| tab.content().as_game())
            .and_then(position_path_of)
        else {
            return;
        };
        if let Some(active) = self.active.analysis.as_ref()
            && active.tab_id == tab_id
        {
            active.control.navigate(path);
            let snapshot = active.control.snapshot();
            *active.slot.borrow_mut() = Some(snapshot.clone());
            let view = active.view.clone();
            view.update(cx, |view, cx| view.refresh(cx));
            self.apply_analysis_visuals(tab_id, &snapshot, cx);
        }
    }

    pub(super) fn on_analysis_event(
        &mut self,
        tab_id: TabId,
        event: AnalysisEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            AnalysisEvent::PlayLine { moves } => {
                if self.tabs.active() != Some(tab_id) {
                    return;
                }
                let mut applied = false;
                self.apply_game_update(
                    tab_id,
                    &mut |game| applied = play_analysis_moves(game, &moves),
                    cx,
                );
                if applied {
                    self.reload_active_game_view(cx);
                    self.on_position_changed(tab_id, cx);
                }
            }
            AnalysisEvent::InstallEngine => self.prompt_install_engine(cx),
            AnalysisEvent::CopyLog(engine) => self.copy_engine_log(tab_id, &engine, cx),
        }
    }
}

impl Workspace {
    /// Copies what the program and an engine told each other.
    fn copy_engine_log(&self, tab_id: TabId, engine: &EngineId, cx: &mut Context<Self>) {
        let analysis = self.active.analysis.as_ref();
        if let Some(active) = analysis.filter(|active| active.tab_id == tab_id) {
            let text = write_engine_log(&active.control.engine_log(engine));
            // An engine that never ran must not empty the clipboard.
            if !text.is_empty() {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
        }
    }
}

fn play_analysis_moves(game: &mut kingfisher_app::edit_game::EditedGame, moves: &[Move]) -> bool {
    game.play_line(moves, PlayChoice::NewMainLine)
        .is_ok_and(|applied| applied.changed)
}

async fn wait_analysis_change(
    weak: WeakEntity<Workspace>,
    tab_id: TabId,
    control: Rc<dyn crate::open_window::AnalysisControl>,
    cx: &mut gpui::AsyncApp,
) -> bool {
    control.changed().await;
    weak.update(cx, |workspace, cx| workspace.refresh_analysis(tab_id, cx))
        .is_ok()
}
