//! Restoring the stored session and writing it back with debounce.

use std::sync::Arc;

use gpui::Context;
use kingfisher_app::open_game::{RecentEntry, RecentFiles};
use kingfisher_app::remember_choice::Choice;
use kingfisher_app::restore_session::{
    RestoreSessionError, RestoredTabs, SessionWriteResult, restore,
};
use kingfisher_app::run_engine::EngineBinary;
use kingfisher_app::save_game::AutoSaveSetting;

use super::Workspace;
use super::report_problems::{
    restore_notice_problem, restore_problem, restore_report_problem, session_write_problem,
    store_reset_problem,
};
use crate::translate_text::{Language, tr};

/// Key of the stored local engine list.
pub(super) const ENGINES_KEY: &str = "analyse_position.engines";

fn valid_engines(list: &[EngineBinary]) -> bool {
    list.iter().enumerate().all(|(index, engine)| {
        !engine.path.as_os_str().is_empty()
            && list
                .iter()
                .skip(index + 1)
                .all(|other| other.path != engine.path)
    })
}

pub(super) fn engines_choice() -> Choice<Vec<EngineBinary>> {
    Choice::new(ENGINES_KEY, |list: &Vec<EngineBinary>| valid_engines(list))
}

struct InitData {
    restore: Result<RestoredTabs, RestoreSessionError>,
    recent: RecentFiles,
    recent_replaced: bool,
    entries: Vec<RecentEntry>,
    auto_save: AutoSaveSetting,
    auto_save_replaced: bool,
    engines: Vec<EngineBinary>,
    engines_replaced: bool,
}

impl Workspace {
    pub(super) fn start_restore(&mut self, cx: &mut Context<Self>) {
        let reader = Arc::clone(&self.services.reader);
        let session_port = Arc::clone(&self.services.session_port);
        let choices = Arc::clone(&self.services.choices);
        self.spawn_job(
            cx,
            move || {
                let restore = restore(session_port.as_ref());
                let (recent, recent_replaced) = RecentFiles::load(choices.as_ref());
                let entries = recent.entries(reader.as_ref());
                let (auto_save, auto_save_replaced) = AutoSaveSetting::load(choices.as_ref());
                let (engines, engines_replaced) = engines_choice().read(choices.as_ref());
                InitData {
                    restore,
                    recent,
                    recent_replaced,
                    entries,
                    auto_save,
                    auto_save_replaced,
                    engines,
                    engines_replaced,
                }
            },
            |workspace, data, cx| workspace.finish_restore(data, cx),
        );
    }

    fn finish_restore(&mut self, data: InitData, cx: &mut Context<Self>) {
        let language = Language::current(cx);
        self.init_done = true;
        self.auto_save_setting = data.auto_save;
        self.recent = data.recent;
        self.recent_entries = data.entries;
        self.engines = data.engines;
        if data.recent_replaced {
            let name = tr!(language, "store.name.recent");
            self.emit_problem(store_reset_problem(language, name), cx);
        }
        if data.auto_save_replaced {
            let name = tr!(language, "store.name.auto_save");
            self.emit_problem(store_reset_problem(language, name), cx);
        }
        if data.engines_replaced {
            let name = tr!(language, "store.name.engines");
            self.emit_problem(store_reset_problem(language, name), cx);
        }
        self.sync_start_page(cx);
        match data.restore {
            Ok(restored) => {
                let notice = restored.notice().cloned();
                let reports = restored.reports();
                if let Some(notice) = notice {
                    self.emit_problem(restore_notice_problem(language, &notice), cx);
                }
                for report in &reports {
                    self.emit_problem(restore_report_problem(language, report), cx);
                }
                if let Err(error) = restored.install(&mut self.tabs) {
                    self.emit_problem(restore_problem(language, &error), cx);
                }
            }
            Err(error) => {
                self.emit_problem(restore_problem(language, &error), cx);
            }
        }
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
        if !self.init_done || self.flush_after_quit {
            return;
        }
        let now = self.services.now();
        self.session.schedule_save(now);
        cx.notify();
    }

    pub(super) fn tick_session(&mut self, cx: &mut Context<Self>) {
        if !self.init_done || self.flush_after_quit {
            return;
        }
        let now = self.services.now();
        let request = match self.session.take_write_request(&self.tabs, now) {
            Ok(Some(request)) => request,
            Ok(None) => return,
            Err(error) => {
                let language = Language::current(cx);
                self.emit_problem(session_write_problem(language, &error), cx);
                return;
            }
        };
        let port = Arc::clone(&self.services.session_port);
        self.spawn_job(
            cx,
            move || request.run(port.as_ref()),
            |workspace, result, cx| workspace.session_write_finished(result, cx),
        );
    }

    fn session_write_finished(&mut self, result: SessionWriteResult, cx: &mut Context<Self>) {
        let now = self.services.now();
        if let Err(error) = self.session.take_write_result(result, now) {
            let language = Language::current(cx);
            self.emit_problem(session_write_problem(language, &error), cx);
        }
    }
}
