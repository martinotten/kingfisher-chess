//! Tabs, active views and editor updates inside the workspace.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{App, AppContext as _, Context, Focusable, WeakEntity};
use kingfisher_app::analyse_position::PositionPath;
use kingfisher_app::arrange_tabs::{TabContent, TabId};
use kingfisher_app::edit_game::{EditedGame, GameOrigin};
use kingfisher_app::locate_game::OpenedGame;
use kingfisher_app::restore_session::{apply_activation, apply_check, take_activation, take_check};
use kingfisher_domain::game_tree::Step;

use super::Workspace;
use super::report_problems::{issue_problem, path_text};
use crate::edit_game::{EditGameEvent, EditGameView, GameAccess, GameSnapshot};
use crate::translate_text::{Language, tr};

enum ActiveKind {
    Start,
    Game,
    Pending,
    Missing,
}

impl Workspace {
    pub(super) fn new_game(&mut self, cx: &mut Context<Self>) {
        self.tabs.open(TabContent::game(EditedGame::new()));
        self.after_tabs_changed(cx);
        self.refresh_active_view(cx);
        self.focus_active(cx);
    }

    pub(super) fn activate_tab(&mut self, id: TabId, cx: &mut Context<Self>) {
        if self.tabs.activate(id).is_ok() {
            self.sync_tabs(cx);
            self.refresh_active_view(cx);
            self.schedule_session(cx);
            self.focus_active(cx);
            cx.notify();
        }
    }

    pub(super) fn reorder_tab(&mut self, id: TabId, to: usize, cx: &mut Context<Self>) {
        if self.tabs.reorder(id, to).is_ok() {
            self.sync_tabs(cx);
            self.schedule_session(cx);
            cx.notify();
        }
    }

    pub(super) fn reopen_closed_tab(&mut self, cx: &mut Context<Self>) {
        if self.tabs.reopen_closed().is_some() {
            self.sync_tabs(cx);
            self.refresh_active_view(cx);
            self.schedule_session(cx);
            self.focus_active(cx);
        }
    }

    pub(super) fn close_active_tab(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.tabs.active() {
            self.request_close_tab(id, Some(id), cx);
        }
    }

    pub(super) fn nudge_active_tab(&mut self, offset: isize, cx: &mut Context<Self>) {
        let Some(id) = self.tabs.active() else {
            return;
        };
        let Some(current) = self.tabs.tabs().iter().position(|tab| tab.id() == id) else {
            return;
        };
        let count = self.tabs.tabs().len();
        if count == 0 {
            return;
        }
        let target =
            (current as isize + offset).clamp(0, count.saturating_sub(1) as isize) as usize;
        self.reorder_tab(id, target, cx);
    }

    pub(super) fn next_tab(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.tabs.next_tab() {
            self.activate_tab(id, cx);
        }
    }

    pub(super) fn previous_tab(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.tabs.previous_tab() {
            self.activate_tab(id, cx);
        }
    }

    pub(super) fn activate_position(&mut self, position: usize, cx: &mut Context<Self>) {
        if let Some(id) = self.tabs.tabs().get(position).map(|tab| tab.id()) {
            self.activate_tab(id, cx);
        }
    }

    pub(super) fn after_tabs_changed(&mut self, cx: &mut Context<Self>) {
        self.sync_tabs(cx);
        self.schedule_session(cx);
        cx.notify();
    }

    fn active_kind(&self) -> ActiveKind {
        let Some(id) = self.tabs.active() else {
            return ActiveKind::Missing;
        };
        match self.tabs.tab(id).map(|tab| tab.content()) {
            Some(TabContent::Start) => ActiveKind::Start,
            Some(TabContent::Game(_)) => ActiveKind::Game,
            Some(TabContent::Pending(_)) => ActiveKind::Pending,
            None => ActiveKind::Missing,
        }
    }

    pub(super) fn refresh_active_view(&mut self, cx: &mut Context<Self>) {
        let active = self.tabs.active();
        let same = self
            .active_view
            .as_ref()
            .is_some_and(|(id, _)| Some(*id) == active);
        if !same {
            self.active_view = None;
            self.active_slot = None;
            self.active_analysis = None;
        }
        match self.active_kind() {
            ActiveKind::Start => self.sync_start_page(cx),
            ActiveKind::Game => self.ensure_game_content(active, cx),
            ActiveKind::Pending => {
                if let Some(id) = active {
                    self.request_activation(id, cx);
                }
            }
            ActiveKind::Missing => {
                self.active_analysis = None;
            }
        }
        cx.notify();
    }

    fn ensure_game_content(&mut self, active: Option<TabId>, cx: &mut Context<Self>) {
        let Some(id) = active else {
            return;
        };
        if self.active_view.is_none() {
            self.create_game_view(id, cx);
        }
        if self.active_analysis.is_none() {
            self.start_active_analysis(id, cx);
        }
    }

    pub(super) fn create_game_view(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let weak = cx.weak_entity();
        let slot = Rc::new(RefCell::new(self.game_snapshot(tab_id)));
        self.active_slot = Some(Rc::clone(&slot));
        let read_slot = Rc::clone(&slot);
        let read = move |_: &App| read_slot.borrow().clone();
        let update_slot = Rc::clone(&slot);
        let update_weak = weak.clone();
        let update = move |cx: &mut App, change: &mut dyn FnMut(&mut EditedGame)| {
            let result = update_weak
                .update(cx, |workspace, cx| {
                    workspace.apply_game_update(tab_id, change, cx)
                })
                .ok()
                .flatten();
            if let Some(snapshot) = &result {
                *update_slot.borrow_mut() = Some(snapshot.clone());
            }
            result
        };
        let access = GameAccess::new(read, update);
        let event_weak = weak;
        let view = cx.new(|cx| {
            let mut view = EditGameView::new(access, cx);
            view.set_event_handler(move |event, cx| {
                defer_edit_event(event_weak.clone(), tab_id, event, cx);
            });
            view
        });
        self.active_view = Some((tab_id, view));
    }

    fn game_snapshot(&self, tab_id: TabId) -> Option<GameSnapshot> {
        self.tabs
            .tab(tab_id)?
            .content()
            .as_game()
            .map(GameSnapshot::capture)
    }

    pub(super) fn apply_game_update(
        &mut self,
        tab_id: TabId,
        change: &mut dyn FnMut(&mut EditedGame),
        cx: &mut Context<Self>,
    ) -> Option<GameSnapshot> {
        let (snapshot, content_changed, is_file) = {
            let tab = self.tabs.tab_mut(tab_id)?;
            let game = tab.content_mut().as_game_mut()?;
            let before = game.revision();
            change(game);
            let changed = game.revision() != before;
            let file = matches!(game.origin(), GameOrigin::File(_));
            (GameSnapshot::capture(game), changed, file)
        };
        if self
            .active_view
            .as_ref()
            .is_some_and(|(id, _)| *id == tab_id)
            && let Some(slot) = &self.active_slot
        {
            *slot.borrow_mut() = Some(snapshot.clone());
        }
        self.sync_tabs(cx);
        self.schedule_session(cx);
        if content_changed && is_file {
            self.schedule_auto_save(tab_id, cx);
        }
        Some(snapshot)
    }

    fn on_edit_event(&mut self, tab_id: TabId, event: EditGameEvent, cx: &mut Context<Self>) {
        match event {
            EditGameEvent::PositionChanged => self.on_position_changed(tab_id, cx),
            EditGameEvent::ContentChanged => {
                if self.tabs.active() == Some(tab_id) {
                    self.refresh_analysis_at_active(cx);
                }
            }
        }
    }

    pub(super) fn active_position_path(&self) -> Option<PositionPath> {
        let id = self.tabs.active()?;
        let game = self.tabs.tab(id)?.content().as_game()?;
        position_path_of(game)
    }

    pub(super) fn active_game_present(&self) -> bool {
        self.tabs
            .active_tab()
            .is_some_and(|tab| tab.content().as_game().is_some())
    }

    pub(super) fn reload_active_game_view(&mut self, cx: &mut Context<Self>) {
        if let Some((id, view)) = self.active_view.clone()
            && self.tabs.active() == Some(id)
        {
            cx.defer(move |cx| {
                view.update(cx, |view, cx| view.reload(cx));
            });
        }
    }

    pub(super) fn focus_active(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self.window_handle else {
            return;
        };
        let focus = if self.decision_dialog.read(cx).is_visible() {
            self.decision_dialog.read(cx).focus_handle(cx)
        } else if let Some(chooser) = &self.chooser {
            chooser.view.read(cx).focus_handle(cx)
        } else if let Some((_, view)) = &self.active_view {
            view.read(cx).focus_handle(cx)
        } else {
            self.focus_handle.clone()
        };
        cx.defer(move |cx| {
            drop(handle.update(cx, |_, window, cx| window.focus(&focus, cx)));
        });
    }

    pub(super) fn show_loaded_game(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        self.sync_tabs(cx);
        if self.tabs.active() == Some(tab_id) {
            self.refresh_active_view(cx);
            self.focus_active(cx);
        }
        self.schedule_session(cx);
        cx.notify();
    }

    pub(super) fn open_loaded_game(&mut self, opened: OpenedGame, cx: &mut Context<Self>) -> TabId {
        let id = self
            .tabs
            .open(TabContent::game(EditedGame::from_opened(opened)));
        self.show_loaded_game(id, cx);
        self.start_check_tab(id, cx);
        id
    }

    fn request_activation(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        if self.activating.contains(&tab_id) {
            return;
        }
        if let Ok(Some(request)) = take_activation(&mut self.tabs, tab_id) {
            self.activating.insert(tab_id);
            self.spawn_job(
                cx,
                move || request.run(),
                move |workspace, activated, cx| {
                    workspace.activation_finished(tab_id, activated, cx);
                },
            );
        }
        cx.notify();
    }

    fn activation_finished(
        &mut self,
        tab_id: TabId,
        activated: kingfisher_app::restore_session::ActivatedTab,
        cx: &mut Context<Self>,
    ) {
        self.activating.remove(&activated.tab_id());
        if !matches!(apply_activation(&mut self.tabs, activated), Ok(true)) {
            return;
        }
        self.sync_tabs(cx);
        if self.tabs.active() != Some(tab_id) {
            return;
        }
        self.refresh_active_view(cx);
        self.focus_active(cx);
        if self.tab_issue(tab_id).is_none() {
            self.start_check_tab(tab_id, cx);
        }
        self.schedule_session(cx);
    }

    fn start_check_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        let Ok(Some(check)) = take_check(&self.tabs, tab_id) else {
            return;
        };
        let port = std::sync::Arc::clone(&self.services.session_port);
        self.spawn_job(
            cx,
            move || check.run(port.as_ref()),
            |workspace, checked, cx| workspace.check_finished(checked, cx),
        );
    }

    fn check_finished(
        &mut self,
        checked: kingfisher_app::restore_session::CheckedTab,
        cx: &mut Context<Self>,
    ) {
        let issue = checked.issue().cloned();
        if !matches!(apply_check(&mut self.tabs, checked), Ok(true)) {
            return;
        }
        if let Some(issue) = issue {
            let language = Language::current(cx);
            self.emit_problem(issue_problem(language, &issue), cx);
        }
        self.schedule_session(cx);
        cx.notify();
    }
}

fn defer_edit_event(
    weak: WeakEntity<Workspace>,
    tab_id: TabId,
    event: EditGameEvent,
    cx: &mut App,
) {
    super::start_workspace::defer_update(cx, weak, move |workspace, cx| {
        workspace.on_edit_event(tab_id, event, cx);
    });
}

pub(super) fn position_path_of(game: &EditedGame) -> Option<PositionPath> {
    let tree = game.tree();
    let mut moves = Vec::new();
    let mut node = game.selected();
    while let Some(item) = tree.node(node) {
        if let Some(parent) = item.parent() {
            match item.step()? {
                Step::Move(mv) => moves.push(mv),
                Step::Null => return None,
            }
            node = parent;
        } else {
            break;
        }
    }
    moves.reverse();
    let start = tree.start().position().clone();
    PositionPath::new(start, moves).ok()
}

pub(super) fn tab_display_name(workspace: &Workspace, tab_id: TabId, language: Language) -> String {
    let Some(tab) = workspace.tabs.tab(tab_id) else {
        return String::new();
    };
    match tab.title() {
        kingfisher_app::arrange_tabs::TabTitle::Start => tr!(language, "tabs.start").to_owned(),
        kingfisher_app::arrange_tabs::TabTitle::NewGame => {
            tr!(language, "tabs.new_game").to_owned()
        }
        kingfisher_app::arrange_tabs::TabTitle::File { path, index } => {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_owned();
            format!(
                "{} {} {}",
                name,
                tr!(language, "tabs.game_word"),
                index.saturating_add(1)
            )
        }
        kingfisher_app::arrange_tabs::TabTitle::Database { path, .. } => path_text(&path),
    }
}
