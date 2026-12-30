//! Constructing the workspace, its views and its background job pump.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, AppContext as _, Context, Task, WeakEntity};
use kingfisher_app::open_game::RecentFiles;
use kingfisher_app::restore_session::WriteSession;
use kingfisher_app::save_game::AutoSaveSetting;

use super::{Services, Workspace};
use crate::arrange_tabs::{TabBarItem, TabBarState, TabBarView, TabEvent};
use crate::open_game::{StartEvent, StartPageView, StartRecent, StartState};
use crate::save_game::DecisionDialogView;
use crate::translate_text::{Language, tr};

pub(super) fn defer_update(
    cx: &mut App,
    weak: WeakEntity<Workspace>,
    update: impl FnOnce(&mut Workspace, &mut Context<Workspace>) + 'static,
) {
    cx.defer(move |cx| {
        drop(weak.update(cx, |workspace, cx| update(workspace, cx)));
    });
}

pub(super) fn defer_start_event(weak: WeakEntity<Workspace>, event: StartEvent, cx: &mut App) {
    defer_update(cx, weak, move |workspace, cx| {
        workspace.on_start_event(event, cx);
    });
}

fn defer_tab_event(weak: WeakEntity<Workspace>, event: TabEvent, cx: &mut App) {
    defer_update(cx, weak, move |workspace, cx| {
        workspace.on_tab_event(event, cx);
    });
}

fn defer_dialog_choice(weak: WeakEntity<Workspace>, id: &'static str, cx: &mut App) {
    defer_update(cx, weak, move |workspace, cx| {
        workspace.handle_dialog_choice(id, cx);
    });
}

impl Workspace {
    pub(super) fn new(cx: &mut Context<Self>, services: Services) -> Self {
        let focus_handle = cx.focus_handle();
        let start_page = cx.new(StartPageView::new);
        let tab_bar = cx.new(TabBarView::new);
        let decision_dialog = cx.new(DecisionDialogView::new);
        let launch_paths = services.launch.paths.clone();
        let launch_errors = launch_error_texts(&services);
        let startup_problems = services.startup_problems.clone();
        let mut workspace = Self {
            services,
            tabs: kingfisher_app::arrange_tabs::Tabs::new(),
            focus_handle,
            start_page,
            tab_bar,
            decision_dialog,
            chooser: None,
            dialog: None,
            active_view: None,
            active_slot: None,
            active_analysis: None,
            activating: HashSet::new(),
            saving: HashMap::new(),
            pending_closes: VecDeque::new(),
            quit_queue: VecDeque::new(),
            quit_running: false,
            auto_savers: HashMap::new(),
            auto_save_setting: AutoSaveSetting::default(),
            auto_inflight: HashMap::new(),
            recent: RecentFiles::default(),
            recent_entries: Vec::new(),
            engines: Vec::new(),
            init_done: false,
            launch_paths,
            session: WriteSession::new(),
            flush_after_quit: false,
            window_handle: None,
            problems: VecDeque::new(),
            next_job: 0,
            timer_task: Task::ready(()),
        };
        workspace.wire_views(cx);
        workspace.report_launch_messages(&launch_errors, &startup_problems, cx);
        workspace.sync_tabs(cx);
        workspace.sync_start_page(cx);
        workspace.start_restore(cx);
        workspace.start_timer(cx);
        workspace
    }

    fn wire_views(&mut self, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        self.start_page.update(cx, |view, cx| {
            let weak = weak.clone();
            view.set_event_handler(move |event, cx| defer_start_event(weak.clone(), event, cx));
            cx.notify();
        });
        let weak = cx.weak_entity();
        self.tab_bar.update(cx, |view, cx| {
            let weak = weak.clone();
            view.set_event_handler(move |event, cx| defer_tab_event(weak.clone(), event, cx));
            cx.notify();
        });
        let weak = cx.weak_entity();
        self.decision_dialog.update(cx, |view, cx| {
            let weak = weak.clone();
            view.set_event_handler(move |id, cx| defer_dialog_choice(weak.clone(), id, cx));
            cx.notify();
        });
    }

    fn report_launch_messages(
        &mut self,
        raw_errors: &[String],
        startup: &[super::StartupProblem],
        cx: &mut Context<Self>,
    ) {
        let language = Language::current(cx);
        for message in raw_errors {
            let problem = crate::report_problem::Problem::new(
                format!("{} {message}", tr!(language, "open.error.launch")),
                tr!(language, "open.action.check_input"),
            );
            self.emit_problem(problem, cx);
        }
        for item in startup {
            let problem = super::report_problems::choice_problem(language, item);
            self.emit_problem(problem, cx);
        }
    }

    fn start_timer(&mut self, cx: &mut Context<Self>) {
        self.timer_task = cx.spawn(
            async move |weak, cx| {
                while tick_once(weak.clone(), cx).await {}
            },
        );
    }

    pub(super) fn tick(&mut self, cx: &mut Context<Self>) {
        self.tick_auto_save(cx);
        self.tick_session(cx);
    }

    pub(super) fn spawn_job<T, F, G>(&mut self, cx: &mut Context<Self>, work: F, done: G)
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
        G: FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    {
        let key = self.next_job;
        self.next_job = self.next_job.saturating_add(1);
        let (sender, receiver) = futures_channel::oneshot::channel();
        let jobs = Arc::clone(&self.services.jobs);
        jobs.spawn_blocking(
            key,
            Box::new(move || {
                drop(sender.send(work()));
            }),
        );
        cx.spawn(async move |weak, cx| {
            let Ok(value) = receiver.await else {
                return;
            };
            drop(weak.update(cx, |workspace, cx| done(workspace, value, cx)));
        })
        .detach();
    }

    pub(super) fn sync_tabs(&mut self, cx: &mut Context<Self>) {
        let items = self
            .tabs
            .tabs()
            .iter()
            .map(|tab| TabBarItem {
                id: tab.id(),
                title: tab.title(),
                unsaved: tab.content().is_unsaved(),
            })
            .collect();
        let state = TabBarState {
            items,
            active: self.tabs.active(),
            closed_count: self.tabs.closed_count(),
        };
        self.tab_bar.update(cx, |bar, cx| bar.set_state(state, cx));
    }

    pub(super) fn sync_start_page(&mut self, cx: &mut Context<Self>) {
        let state = StartState {
            recent: self
                .recent_entries
                .iter()
                .map(|entry| StartRecent {
                    path: entry.path.clone(),
                    available: entry.available,
                })
                .collect(),
            auto_save: self.auto_save_setting.enabled,
        };
        self.start_page
            .update(cx, |page, cx| page.set_state(state, cx));
    }

    fn on_start_event(&mut self, event: StartEvent, cx: &mut Context<Self>) {
        match event {
            StartEvent::NewGame => self.new_game(cx),
            StartEvent::OpenFile => self.prompt_open_files(cx),
            StartEvent::OpenRecent(path) => self.open_paths(vec![path], cx),
            StartEvent::ToggleAutoSave(enabled) => self.set_auto_save(enabled, cx),
        }
    }

    fn on_tab_event(&mut self, event: TabEvent, cx: &mut Context<Self>) {
        match event {
            TabEvent::Activate(id) => self.activate_tab(id, cx),
            TabEvent::Close(id) => self.request_close_tab(id, Some(id), cx),
            TabEvent::Reorder(id, to) => self.reorder_tab(id, to, cx),
            TabEvent::NewTab => self.new_game(cx),
            TabEvent::ReopenClosed => self.reopen_closed_tab(cx),
        }
    }
}

async fn tick_once(weak: WeakEntity<Workspace>, cx: &mut gpui::AsyncApp) -> bool {
    cx.background_executor()
        .timer(Duration::from_millis(super::TICK_MS))
        .await;
    weak.update(cx, |workspace, cx| workspace.tick(cx)).is_ok()
}

fn launch_error_texts(services: &Services) -> Vec<String> {
    services
        .launch
        .errors
        .iter()
        .map(ToString::to_string)
        .collect()
}
