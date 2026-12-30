//! Live analysis wiring, engine list and analysis events for the active tab.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, Entity, Task, WeakEntity};
use kingfisher_app::analyse_position::{
    AnalyseError, AnalysisSnapshot, EngineConfig, EngineId, SearchSettings, arrows_for_lines,
};
use kingfisher_app::arrange_tabs::TabId;
use kingfisher_app::edit_game::PlayChoice;
use kingfisher_app::run_engine::EngineBinary;
use shakmaty::Move;

use super::Workspace;
use super::navigate_window::position_path_of;
use super::report_problems::{analyse_problem, prompt_problem, store_write_problem};
use super::restore_session::engines_choice;
use super::start_environment::AnalysisControl;
use crate::analyse_position::{
    AnalysisAccess, AnalysisAction, AnalysisEvent, AnalysisView, EvalBar, build_board_arrows,
    top_score,
};
use crate::translate_text::{Language, tr};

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
    fn engine_configs(&self) -> Vec<EngineConfig> {
        let mut used = HashSet::new();
        self.engines
            .iter()
            .enumerate()
            .map(|(index, binary)| {
                let stem = binary
                    .path
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .filter(|name| !name.is_empty())
                    .unwrap_or("engine")
                    .to_owned();
                let mut id = stem;
                if !used.insert(id.clone()) {
                    id = format!("{id} {}", index.saturating_add(1));
                    used.insert(id.clone());
                }
                EngineConfig::new(EngineId::new(id), binary.clone(), SearchSettings::default())
            })
            .collect()
    }

    pub(super) fn start_active_analysis(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        if self.active_analysis.is_some() {
            return;
        }
        let Some((view_id, game_view)) = self.active_view.clone() else {
            return;
        };
        if view_id != tab_id {
            return;
        }
        let Some(position) = self.active_position_path() else {
            self.report_analysis_error(&AnalyseError::IllegalMove, cx);
            return;
        };
        let control: Rc<dyn crate::open_window::AnalysisControl> = match self
            .services
            .analysis
            .start(position, self.engine_configs())
        {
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
        self.active_analysis = Some(ActiveAnalysis {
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
        self.emit_problem(analyse_problem(language, error), cx);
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
        let action_slot = Rc::clone(slot);
        let access = AnalysisAccess::new(
            move |_| read_slot.borrow().clone(),
            move |cx, action| match action_weak.update(cx, |workspace, cx| {
                workspace.apply_analysis_action(tab_id, action, cx)
            }) {
                Ok(result) => {
                    if let Ok(Some(snapshot)) = &result {
                        *action_slot.borrow_mut() = Some(snapshot.clone());
                    }
                    result
                }
                Err(_) => Ok(None),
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
        let Some(active) = self.active_analysis.as_ref() else {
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

    pub(super) fn refresh_analysis(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Some(active) = self.active_analysis.as_ref() else {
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

    fn apply_analysis_visuals(
        &mut self,
        tab_id: TabId,
        snapshot: &AnalysisSnapshot,
        cx: &mut Context<Self>,
    ) {
        let Some(active) = self.active_analysis.as_ref() else {
            return;
        };
        if active.tab_id != tab_id {
            return;
        }
        let eval = active.eval.clone();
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
        let mut lines_by_slot: BTreeMap<usize, &[kingfisher_app::run_engine::SearchLine]> =
            BTreeMap::new();
        for (slot, engine) in snapshot.engines.iter().enumerate() {
            if engine.enabled && !engine.lines.lines().is_empty() {
                lines_by_slot.insert(slot, engine.lines.lines());
            }
        }
        let arrows = build_board_arrows(&arrows_for_lines(&lines_by_slot, false));
        if let Some((id, view)) = self.active_view.clone()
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
        let Some(path) = self
            .tabs
            .tab(tab_id)
            .and_then(|tab| tab.content().as_game())
            .and_then(position_path_of)
        else {
            return;
        };
        if let Some(active) = self.active_analysis.as_ref()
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
        }
    }

    fn prompt_install_engine(&mut self, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        let title = tr!(language, "analysis.install.title");
        self.prompt_existing_paths(cx, title, |workspace, result, cx| match result {
            Ok(Some(paths)) if !paths.is_empty() => workspace.add_engines(paths, cx),
            Ok(_) => {}
            Err(error) => {
                let language = Language::current(cx);
                workspace.emit_problem(prompt_problem(language, &error), cx);
            }
        });
    }

    fn add_engines(&mut self, paths: Vec<std::path::PathBuf>, cx: &mut Context<Self>) {
        let mut changed = false;
        for path in paths {
            if path.as_os_str().is_empty() || self.engines.iter().any(|item| item.path == path) {
                continue;
            }
            self.engines.push(EngineBinary::new(path));
            changed = true;
        }
        if !changed {
            return;
        }
        self.persist_engines(cx);
        self.active_analysis = None;
        if let Some((tab_id, _)) = self.active_view.clone() {
            self.start_active_analysis(tab_id, cx);
        }
        cx.notify();
    }

    pub(super) fn persist_engines(&mut self, cx: &mut Context<Self>) {
        let engines = self.engines.clone();
        let choices = Arc::clone(&self.services.choices);
        self.spawn_job(
            cx,
            move || engines_choice().write(choices.as_ref(), &engines),
            |workspace, result, cx| {
                if let Err(error) = result {
                    let language = Language::current(cx);
                    workspace.emit_problem(store_write_problem(language, &error), cx);
                }
            },
        );
    }
}

fn play_analysis_moves(game: &mut kingfisher_app::edit_game::EditedGame, moves: &[Move]) -> bool {
    let mut applied = false;
    for mv in moves {
        if game.play_move(*mv, PlayChoice::NewMainLine).is_err() {
            break;
        }
        applied = true;
    }
    applied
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
