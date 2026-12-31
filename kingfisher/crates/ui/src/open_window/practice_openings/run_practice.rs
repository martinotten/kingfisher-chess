//! Opening repertoires, applying practice actions and running their background work.

use std::path::PathBuf;
use std::sync::Arc;

use gpui::Context;
use kingfisher_app::play_sound::SoundChoice;
use kingfisher_app::practice_openings::{
    PracticeAction, PracticeError, PracticeOpenRequest, PracticeSettings, PracticeViewState,
    RepertoireResult,
};

use super::super::Workspace;
use super::super::report_problems::prompt_problem;
use super::super::start_workspace::defer_update;
use super::PracticeLink;
use crate::practice_openings::{ChooseRepertoireEvent, PracticeOpeningsEvent};
use crate::translate_text::{Language, tr};

const SETTINGS_KEY: &str = "practice_openings";

impl PracticeLink {
    /// Takes in an opened repertoire, `None` when its background work was lost.
    fn take_opened(&self, result: Option<RepertoireResult>) {
        let time = (self.now)();
        let mut state = self.lock();
        match result {
            Some(result) => state.tab.take_opened(result, &mut self.shared.lock(), time),
            None => state.tab.opening_stopped(),
        }
    }
}

impl Workspace {
    /// The repertoire practised last, unless another tab has it open.
    pub(in crate::open_window) fn last_repertoire(&self) -> Option<PathBuf> {
        let settings = self.practice.lock();
        let path = settings.recent().first()?.path().to_path_buf();
        drop(settings);
        self.activity_using(&path).is_none().then_some(path)
    }

    /// Opens `path` here, or shows the tab that already practises it.
    ///
    /// Two tabs on one repertoire would overwrite each other's progress.
    pub(super) fn open_repertoire(
        &mut self,
        link: &PracticeLink,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab_id) = self.activity_using(&path).filter(|id| *id != link.tab_id) {
            self.reveal_activity(tab_id, cx);
            return;
        }
        let request = link
            .lock()
            .tab
            .open(path, &link.shared.lock(), (link.now)());
        let store = Arc::clone(&link.store);
        let link = link.clone();
        self.spawn_job(
            cx,
            move || request.run(store.as_ref()),
            move |workspace, result, cx| {
                link.take_opened(result.ok());
                workspace.save_practice_settings(&link, cx);
                workspace.show_practice(&link, cx);
            },
        );
    }

    fn save_practice_settings(&mut self, link: &PracticeLink, cx: &mut Context<Self>) {
        let settings: PracticeSettings = link.shared.lock().clone();
        self.save_setting_in_order(SETTINGS_KEY, move |store| settings.save(store), cx);
    }

    /// Shows the tab after it changed between the choice and the practice.
    fn show_practice(&mut self, link: &PracticeLink, cx: &mut Context<Self>) {
        self.reload_practice_later(link, cx);
        if self.tabs_shown() && self.tabs.active() == Some(link.tab_id) {
            self.focus_active(cx);
        }
        cx.notify();
    }

    pub(super) fn reload_practice_later(&self, link: &PracticeLink, cx: &mut Context<Self>) {
        if !link.lock().visible {
            return;
        }
        let tab_id = link.tab_id;
        defer_update(cx, link.workspace.clone(), move |workspace, cx| {
            if let Some(activity) = workspace.activities.get_mut(&tab_id) {
                activity.reload(cx);
            }
        });
    }

    pub(super) fn on_choose_repertoire_event(
        &mut self,
        link: &PracticeLink,
        event: ChooseRepertoireEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            ChooseRepertoireEvent::ChooseFile => self.choose_repertoire_file(link, cx),
            ChooseRepertoireEvent::Open(path) => {
                self.open_repertoire(link, path, cx);
                self.reload_practice_later(link, cx);
            }
            ChooseRepertoireEvent::Forget(path) => {
                link.shared.lock().forget(&path);
                self.save_practice_settings(link, cx);
                self.show_practice(link, cx);
            }
        }
    }

    fn choose_repertoire_file(&mut self, link: &PracticeLink, cx: &mut Context<Self>) {
        let title = tr!(Language::current(cx), "practice.choose.title");
        let link = link.clone();
        self.prompt_existing_paths(cx, title, move |workspace, result, cx| match result {
            Ok(paths) => {
                if let Some(path) = paths.and_then(|paths| paths.into_iter().next()) {
                    workspace.open_repertoire(&link, path, cx);
                    workspace.reload_practice_later(&link, cx);
                }
            }
            Err(error) => {
                workspace.emit_problem(prompt_problem(Language::current(cx), &error), cx);
            }
        });
    }

    pub(super) fn on_practice_event(
        &mut self,
        link: &PracticeLink,
        event: PracticeOpeningsEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            PracticeOpeningsEvent::MovePlayed { san } => {
                self.play_sound(SoundChoice::for_move(&san));
            }
            PracticeOpeningsEvent::ChooseRepertoire => {
                {
                    let mut state = link.lock();
                    state.comparing.cancel();
                    state.tab.choose_another();
                }
                self.show_practice(link, cx);
            }
            PracticeOpeningsEvent::CompareGames => self.compare_repertoire(link, cx),
            PracticeOpeningsEvent::StopComparing => self.stop_comparing(link, cx),
            PracticeOpeningsEvent::OpenPosition(position) => {
                self.open_repertoire_position(link, position, cx);
            }
        }
    }

    pub(super) fn apply_practice_action(
        &mut self,
        link: &PracticeLink,
        action: PracticeAction,
        cx: &mut Context<Self>,
    ) -> Result<Option<PracticeViewState>, PracticeError> {
        let (now, clock) = ((link.now)(), (link.clock)());
        {
            let Some(mut state) = link.open_state() else {
                return Ok(None);
            };
            let visible = state.visible;
            if let Some(flow) = state.tab.flow_mut() {
                flow.apply(action, now)?;
            }
            state.tab.plan_next(clock, visible);
        }
        self.continue_practice(link, cx);
        Ok(link.snapshot())
    }

    /// Goes on to the next card when it is time and shows newly due cards.
    pub(super) fn tick_practice(&mut self, link: &PracticeLink, cx: &mut Context<Self>) {
        let next = link.lock().tab.take_next((link.clock)());
        if next {
            drop(self.apply_practice_action(link, PracticeAction::Next, cx));
        }
        self.reload_practice_later(link, cx);
    }

    /// Remembers the options and starts the reads and writes that are due.
    pub(super) fn continue_practice(&mut self, link: &PracticeLink, cx: &mut Context<Self>) {
        let (open, options_changed) = {
            let mut state = link.lock();
            let open = state
                .tab
                .flow_mut()
                .and_then(|flow| flow.take_open_request((link.now)()));
            let mut settings = link.shared.lock();
            let before = settings.clone();
            if let Some(flow) = state.tab.flow() {
                settings.adopt(flow);
            }
            (open, *settings != before)
        };
        if options_changed {
            self.save_practice_settings(link, cx);
        }
        if let Some(request) = open {
            self.read_repertoire(link, request, cx);
        }
        self.write_practice(link, cx);
        self.arm_timer(cx);
    }

    fn read_repertoire(
        &mut self,
        link: &PracticeLink,
        request: PracticeOpenRequest,
        cx: &mut Context<Self>,
    ) {
        let store = Arc::clone(&link.store);
        let link = link.clone();
        self.spawn_job(
            cx,
            move || request.run(store.as_ref()),
            move |workspace, result, cx| {
                if let Some(flow) = link.lock().tab.flow_mut() {
                    match result {
                        // The overview shows what went wrong.
                        Ok(result) => drop(flow.take_open_result(result, (link.now)())),
                        Err(_) => flow.open_stopped(),
                    }
                }
                workspace.continue_practice(&link, cx);
                workspace.reload_practice_later(&link, cx);
            },
        );
    }

    fn write_practice(&mut self, link: &PracticeLink, cx: &mut Context<Self>) {
        let due = link
            .lock()
            .tab
            .flow()
            .is_some_and(|flow| flow.is_save_due());
        if !due {
            return;
        }
        let link = link.clone();
        cx.spawn(async move |weak, cx| {
            link.write_due_progress().await;
            drop(weak.update(cx, |workspace, cx| {
                workspace.continue_practice(&link, cx);
                workspace.reload_practice_later(&link, cx);
            }));
        })
        .detach();
    }

    /// Follows a renamed file or folder with the list and the open tabs.
    pub(in crate::open_window) fn rename_practised(
        &mut self,
        from: &std::path::Path,
        to: &std::path::Path,
        cx: &mut Context<Self>,
    ) {
        let settings = {
            let mut settings = self.practice.lock();
            let before = settings.clone();
            settings.rename_path(from, to);
            (*settings != before).then(|| settings.clone())
        };
        for activity in self.activities.values_mut() {
            activity.file_renamed(from, to, cx);
        }
        if let Some(settings) = settings {
            self.save_setting_in_order(SETTINGS_KEY, move |store| settings.save(store), cx);
        }
    }
}
