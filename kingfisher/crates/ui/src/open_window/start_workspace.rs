//! Constructing the workspace, its views and its background job pump.

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, AppContext as _, Context, Task, WeakEntity};
use kingfisher_app::browse_files::FilesSession;
use kingfisher_app::install_engine::{InstallEngineFlow, InstalledEngines};
use kingfisher_app::remember_window::WindowPlacement;
use kingfisher_app::restore_session::WriteSession;

use super::arrange_workspace::{ActivePanel, Dialogs, RecentState, SaveState};
use super::change_settings::SettingsState;
use super::connect_account::AccountsPage;
use super::practice_openings::PracticeShared;
use super::review_game::Reviews;
use super::show_databases::DatabasePage;
use super::show_explorer::Explorers;
use super::{JobFailure, Services, Workspace};
use crate::arrange_tabs::{TabBarItem, TabBarState, TabBarView, TabEvent};
use crate::browse_files::BrowseFilesEvent;
use crate::install_engine::InstallEngineEvent;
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

fn defer_browse_event(weak: WeakEntity<Workspace>, event: BrowseFilesEvent, cx: &mut App) {
    defer_update(cx, weak, move |workspace, cx| {
        workspace.on_browse_files_event(event, cx);
    });
}

fn defer_install_event(weak: WeakEntity<Workspace>, event: InstallEngineEvent, cx: &mut App) {
    defer_update(cx, weak, move |workspace, cx| {
        workspace.on_install_engine_event(event, cx);
    });
}

impl Workspace {
    pub(super) fn new(cx: &mut Context<Self>, services: Services) -> Self {
        let settings = SettingsState::load(&services, cx);
        let start_page = cx.new(StartPageView::new);
        let tab_bar = cx.new(TabBarView::new);
        let decision_dialog = cx.new(DecisionDialogView::new);
        let browse_view = cx.new(crate::browse_files::BrowseFilesView::new);
        let install_view = cx.new(crate::install_engine::InstallEngineView::new);
        let choices = services.workspace.choices.as_ref();
        let weak = cx.weak_entity();
        let databases = DatabasePage::new(&services.databases, choices, &weak, cx);
        Self {
            accounts: AccountsPage::load(choices, cx),
            update: Default::default(),
            explorer: Explorers::load(choices),
            practice: PracticeShared::load(choices),
            reviews: Reviews::load(choices),
            files: files_session(&services),
            launch_paths: services.workspace.launch.paths.clone(),
            services,
            tabs: kingfisher_app::arrange_tabs::Tabs::new(),
            focus_handle: cx.focus_handle(),
            start_page,
            tab_bar,
            decision_dialog,
            browse_view,
            databases,
            install_view,
            settings,
            pages: kingfisher_app::arrange_tabs::Pages::new(),
            install_flow: InstallEngineFlow::new(InstalledEngines::default()),
            overlay: None,
            dialogs: Dialogs::new(),
            active: ActivePanel::new(),
            activities: std::collections::HashMap::new(),
            setups: std::collections::HashMap::new(),
            moves_hidden: false,
            panels: std::collections::HashMap::new(),
            activating: HashSet::new(),
            saving: SaveState::new(),
            saves: super::save_ordered::OrderedSaves::new(),
            activity_flushing: false,
            recent: RecentState::new(),
            init_done: false,
            session: WriteSession::new(),
            window_handle: None,
            window_placement: None,
            _subscriptions: Vec::new(),
            problems: std::collections::VecDeque::new(),
            timer_task: Task::ready(()),
        }
        .finish_new(cx)
    }

    fn finish_new(mut self, cx: &mut Context<Self>) -> Self {
        let launch_errors = launch_error_texts(&self.services);
        let startup_problems = self.services.workspace.startup_problems.clone();
        self.wire_views(cx);
        self.report_launch_messages(&launch_errors, &startup_problems, cx);
        self.report_replaced_settings(cx);
        self.sync_tabs(cx);
        self.sync_start_page(cx);
        self.publish_accounts(cx);
        self.load_stored_tokens(cx);
        self.start_restore(cx);
        self
    }

    fn wire_views(&mut self, cx: &mut Context<Self>) {
        self.wire_settings_view(cx);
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
        let weak = cx.weak_entity();
        self.browse_view.update(cx, |view, cx| {
            let weak = weak.clone();
            view.set_event_handler(move |event, cx| defer_browse_event(weak.clone(), event, cx));
            cx.notify();
        });
        let weak = cx.weak_entity();
        self.install_view.update(cx, |view, cx| {
            let weak = weak.clone();
            view.set_event_handler(move |event, cx| defer_install_event(weak.clone(), event, cx));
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

    pub(super) fn attach_window(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let placement = super::resolve_window::capture(window);
        self.window_placement = Some(placement);
        self.persist_window_placement(placement, cx);
        self._subscriptions = vec![
            cx.observe_window_bounds(window, |workspace, window, cx| {
                workspace.window_bounds_changed(window, cx);
            }),
            cx.observe_window_activation(window, |workspace, window, cx| {
                workspace.window_activation_changed(window, cx);
            }),
            cx.observe_window_appearance(window, |workspace, _, cx| {
                workspace.settings.follow_system(cx);
            }),
            // A closed dialog takes the focused control with it.
            cx.on_focus_lost(window, |workspace, _, cx| workspace.focus_active(cx)),
        ];
        let root = self.files.root().to_path_buf();
        self.browse_view
            .update(cx, |view, cx| view.set_root(root, cx));
    }

    pub(super) fn window_activation_changed(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) {
        if window.is_window_active() && self.pages.page() == super::Page::Files {
            self.refresh_files(cx);
        }
    }

    fn window_bounds_changed(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) {
        let placement = super::resolve_window::capture(window);
        if self.window_placement == Some(placement) {
            return;
        }
        self.window_placement = Some(placement);
        self.persist_window_placement(placement, cx);
    }

    fn persist_window_placement(&mut self, placement: WindowPlacement, cx: &mut Context<Self>) {
        self.save_placement_in_order(placement, cx);
    }

    fn next_deadline(&self, cx: &App) -> Option<Duration> {
        // An open question holds back auto-save, so its deadline must not wake the window.
        let asking = self.dialogs.dialog.is_some();
        let auto = self
            .saving
            .auto_savers
            .values()
            .filter(|_| !asking)
            .filter_map(kingfisher_app::save_game::AutoSave::deadline);
        let activities = self
            .activities
            .values()
            .filter_map(|activity| activity.next_deadline(cx));
        auto.chain(self.session.deadline()).chain(activities).min()
    }

    pub(super) fn arm_timer(&mut self, cx: &mut Context<Self>) {
        self.timer_task = Task::ready(());
        let Some(deadline) = self.next_deadline(cx) else {
            return;
        };
        let now = self.services.now();
        let delay = deadline.saturating_sub(now);
        self.timer_task = cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(delay).await;
            drop(weak.update(cx, |workspace, cx| workspace.tick(cx)));
        });
    }

    pub(super) fn tick(&mut self, cx: &mut Context<Self>) {
        self.tick_auto_save(cx);
        self.tick_session(cx);
        self.tick_activities(cx);
        self.arm_timer(cx);
    }

    fn tick_activities(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<kingfisher_app::arrange_tabs::TabId> =
            self.activities.keys().copied().collect();
        for id in ids {
            if let Some(activity) = self.activities.get_mut(&id) {
                activity.tick(cx);
            }
        }
    }

    pub(super) fn spawn_job<T, F, G>(&mut self, cx: &mut Context<Self>, work: F, done: G)
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
        G: FnOnce(&mut Self, Result<T, JobFailure>, &mut Context<Self>) + 'static,
    {
        let (sender, receiver) = futures_channel::oneshot::channel();
        let jobs = Arc::clone(&self.services.workspace.jobs);
        jobs.spawn_blocking(Box::new(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                .map_err(|_| JobFailure::Panicked);
            drop(sender.send(result));
        }));
        cx.spawn(async move |weak, cx| {
            let result = receiver.await.unwrap_or(Err(JobFailure::Cancelled));
            drop(weak.update(cx, |workspace, cx| done(workspace, result, cx)));
        })
        .detach();
    }

    pub(super) fn sync_tabs(&mut self, cx: &mut Context<Self>) {
        self.drop_orphaned_setups();
        let items = self
            .tabs
            .tabs()
            .iter()
            .map(|tab| TabBarItem {
                id: tab.id(),
                title: tab.title(),
                unsaved: tab.content().is_unsaved(),
                issue: tab.content().has_file_issue(),
                can_copy: tab.content().can_copy(),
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
                .recent
                .entries
                .iter()
                .map(|entry| StartRecent {
                    path: entry.path.clone(),
                    available: entry.available,
                })
                .collect(),
            auto_save: self.saving.auto_save_setting.enabled,
        };
        self.start_page
            .update(cx, |page, cx| page.set_state(state, cx));
    }

    fn on_start_event(&mut self, event: StartEvent, cx: &mut Context<Self>) {
        match event {
            StartEvent::PlayEngine => self.open_play_engine(cx),
            StartEvent::SolvePuzzles => self.open_solve_puzzles(cx),
            StartEvent::PracticeOpenings => self.open_practice(cx),
            StartEvent::NewGame => self.new_game(cx),
            StartEvent::SetUpPosition => self.set_up_new_game(cx),
            StartEvent::PasteGame => self.ask_for_pasted_game(cx),
            StartEvent::OpenFile => self.prompt_open_files(cx),
            StartEvent::OpenRecent(path) => self.open_paths(vec![path], cx),
            StartEvent::ToggleAutoSave(enabled) => self.set_auto_save(enabled, cx),
        }
    }

    fn on_tab_event(&mut self, event: TabEvent, cx: &mut Context<Self>) {
        match event {
            TabEvent::Activate(id) => self.activate_tab(id, cx),
            TabEvent::Close(id) => self.request_close_tab(id, Some(id), cx),
            TabEvent::CloseOthers(id) => self.close_other_tabs(id, cx),
            TabEvent::Rename(id) => self.ask_for_tab_name(id, cx),
            TabEvent::Duplicate(id) => self.duplicate_tab(id, cx),
            TabEvent::Reorder(id, to) => self.reorder_tab(id, to, cx),
            TabEvent::NewTab => self.new_tab(cx),
            TabEvent::ReopenClosed => self.reopen_closed_tab(cx),
        }
    }
}

fn files_session(services: &Services) -> FilesSession {
    let ports = &services.files;
    FilesSession::new(
        Arc::clone(&ports.shelf),
        ports.root.clone(),
        ports.root.clone(),
    )
}

fn launch_error_texts(services: &Services) -> Vec<String> {
    services
        .workspace
        .launch
        .errors
        .iter()
        .map(ToString::to_string)
        .collect()
}
