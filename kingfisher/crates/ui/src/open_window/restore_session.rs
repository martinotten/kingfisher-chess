//! Restoring the stored session and writing it back with debounce.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{App, Context};
use kingfisher_app::arrange_tabs::TabContent;
use kingfisher_app::install_engine::InstalledEngines;
use kingfisher_app::open_game::{RecentEntry, RecentFiles};
use kingfisher_app::restore_session::{
    RestoreSessionError, RestoredTabs, SessionWriteResult, restore,
};
use kingfisher_app::run_engine::EngineError;
use kingfisher_app::save_game::AutoSaveSetting;
use kingfisher_domain::write_pgn::{PgnOptions, write_pgn};

use super::report_problems::{
    job_failure_problem, restore_notice_problem, restore_problem, restore_report_problem,
    session_write_problem, store_reset_problem,
};
use super::{JobFailure, Workspace};
use crate::translate_text::{Language, tr};

#[derive(Clone, Copy)]
struct ReplaceFlags {
    recent: bool,
    auto_save: bool,
    engines: bool,
    sidebar: bool,
}

struct InitData {
    restore: Result<RestoredTabs, RestoreSessionError>,
    recent: RecentFiles,
    recent_replaced: bool,
    entries: Vec<RecentEntry>,
    auto_save: AutoSaveSetting,
    auto_save_replaced: bool,
    engines: InstalledEngines,
    engines_replaced: bool,
    sidebar_visible: bool,
    sidebar_replaced: bool,
}

impl Workspace {
    pub(super) fn start_restore(&mut self, cx: &mut Context<Self>) {
        let reader = Arc::clone(&self.services.game.reader);
        let session_port = Arc::clone(&self.services.game.session_port);
        let choices = Arc::clone(&self.services.workspace.choices);
        self.spawn_job(
            cx,
            move || {
                let restore = restore(session_port.as_ref());
                let (recent, recent_replaced) = RecentFiles::load(choices.as_ref());
                let entries = recent.entries(reader.as_ref());
                let (auto_save, auto_save_replaced) = AutoSaveSetting::load(choices.as_ref());
                let (engines, engines_replaced) = InstalledEngines::load(choices.as_ref());
                let (sidebar_visible, sidebar_replaced) =
                    kingfisher_app::remember_window::load_sidebar_visible(choices.as_ref());
                InitData {
                    restore,
                    recent,
                    recent_replaced,
                    entries,
                    auto_save,
                    auto_save_replaced,
                    engines,
                    engines_replaced,
                    sidebar_visible,
                    sidebar_replaced,
                }
            },
            |workspace, data, cx| match data {
                Ok(data) => workspace.finish_restore(data, cx),
                Err(failure) => workspace.finish_restore_failed(failure, cx),
            },
        );
    }

    fn finish_restore_failed(&mut self, failure: JobFailure, cx: &mut Context<Self>) {
        self.init_done = true;
        let language = Language::current(cx);
        self.emit_problem(job_failure_problem(language, failure), cx);
        self.after_restore(cx);
    }

    fn finish_restore(&mut self, data: InitData, cx: &mut Context<Self>) {
        let InitData {
            restore,
            recent,
            recent_replaced,
            entries,
            auto_save,
            auto_save_replaced,
            engines,
            engines_replaced,
            sidebar_visible,
            sidebar_replaced,
        } = data;
        self.init_done = true;
        self.saving.auto_save_setting = auto_save;
        self.recent.restore(recent, entries);
        self.install_flow.replace_engines(engines);
        self.pages.set_sidebar_visible(sidebar_visible);
        self.report_restored_choices(
            ReplaceFlags {
                recent: recent_replaced,
                auto_save: auto_save_replaced,
                engines: engines_replaced,
                sidebar: sidebar_replaced,
            },
            cx,
        );
        self.sync_start_page(cx);
        self.sync_install_engine(cx);
        self.finish_restored_tabs(restore, cx);
        self.after_restore(cx);
    }

    fn report_restored_choices(&mut self, replaced: ReplaceFlags, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        let missing: Vec<EngineError> = {
            let reader = self.services.game.reader.as_ref();
            let is_file = |path: &std::path::Path| reader.is_file(path);
            self.install_flow
                .engines()
                .missing(&is_file)
                .map(|engine| EngineError::NotFound(engine.binary().path.clone()))
                .collect()
        };
        for error in missing {
            let problem = crate::analyse_position::engine_error_problem(language, &error);
            self.emit_problem(problem, cx);
        }
        for (was_replaced, name) in [
            (replaced.recent, tr!(language, "store.name.recent")),
            (replaced.auto_save, tr!(language, "store.name.auto_save")),
            (replaced.engines, tr!(language, "store.name.engines")),
            (replaced.sidebar, tr!(language, "store.name.sidebar")),
        ] {
            if was_replaced {
                self.emit_problem(store_reset_problem(language, name), cx);
            }
        }
    }

    fn finish_restored_tabs(
        &mut self,
        restore: Result<
            kingfisher_app::restore_session::RestoredTabs,
            kingfisher_app::restore_session::RestoreSessionError,
        >,
        cx: &mut Context<Self>,
    ) {
        let language = Language::current(cx);
        match restore {
            Ok(restored) => {
                let notice = restored.notice().cloned();
                if let Some(notice) = notice {
                    self.emit_problem(restore_notice_problem(language, &notice), cx);
                }
                for report in restored.reports() {
                    self.emit_problem(restore_report_problem(language, &report), cx);
                }
                drop(restored.install(&mut self.tabs));
                let ids: Vec<kingfisher_app::arrange_tabs::TabId> = self
                    .tabs
                    .tabs()
                    .iter()
                    .filter(|tab| matches!(tab.content(), TabContent::Activity(_)))
                    .map(|tab| tab.id())
                    .collect();
                for tab_id in ids {
                    self.ensure_activity(tab_id, cx);
                }
            }
            Err(error) => {
                self.emit_problem(restore_problem(language, &error), cx);
            }
        }
    }

    fn after_restore(&mut self, cx: &mut Context<Self>) {
        self.sync_tabs(cx);
        self.refresh_active_view(cx);
        self.focus_active(cx);
        let paths = std::mem::take(&mut self.launch_paths);
        if !paths.is_empty() {
            self.open_paths(paths, cx);
        }
        cx.notify();
    }

    pub(super) fn schedule_session(&mut self, cx: &mut Context<Self>) {
        if !self.init_done || self.dialogs.flush_after_quit {
            return;
        }
        let now = self.services.now();
        self.session.schedule_save(now);
        self.arm_timer(cx);
        cx.notify();
    }

    pub(super) fn activity_games(
        &self,
        cx: &App,
    ) -> HashMap<kingfisher_app::arrange_tabs::TabId, String> {
        let mut games = HashMap::new();
        for tab in self.tabs.tabs() {
            if !matches!(tab.content(), TabContent::Activity(_)) {
                continue;
            }
            if let Some(activity) = self.activities.get(&tab.id())
                && let Some(tree) = activity.unfinished_game(cx)
            {
                games.insert(tab.id(), write_pgn(&tree, PgnOptions::default()));
            }
        }
        games
    }

    pub(super) fn tick_session(&mut self, cx: &mut Context<Self>) {
        if !self.init_done || self.dialogs.flush_after_quit {
            return;
        }
        let now = self.services.now();
        let games = self.activity_games(cx);
        let request = match self
            .session
            .take_write_request_with(&self.tabs, now, &games)
        {
            Ok(Some(request)) => request,
            Ok(None) => return,
            Err(error) => {
                let language = Language::current(cx);
                self.emit_problem(session_write_problem(language, &error), cx);
                return;
            }
        };
        let port = Arc::clone(&self.services.game.session_port);
        self.spawn_job(
            cx,
            move || request.run(port.as_ref()),
            |workspace, result, cx| match result {
                Ok(result) => workspace.session_write_finished(result, cx),
                Err(failure) => workspace.session_write_job_failed(failure, cx),
            },
        );
    }

    fn session_write_job_failed(&mut self, failure: JobFailure, cx: &mut Context<Self>) {
        self.session.abandon_in_flight();
        let language = Language::current(cx);
        self.emit_problem(job_failure_problem(language, failure), cx);
        self.arm_timer(cx);
        cx.notify();
    }

    fn session_write_finished(&mut self, result: SessionWriteResult, cx: &mut Context<Self>) {
        let now = self.services.now();
        if let Err(error) = self.session.take_write_result(result, now) {
            let language = Language::current(cx);
            self.emit_problem(session_write_problem(language, &error), cx);
        }
        self.arm_timer(cx);
    }
}
