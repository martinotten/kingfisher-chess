//! The explorer panel beside a game: a database, Lichess or master games, and the tablebase.

mod render_explorer;

use gpui::{App, AppContext as _, Context, Entity, WeakEntity};
use kingfisher_app::arrange_tabs::{Page, TabId};
use kingfisher_app::remember_choice::ChoiceStore;
use shakmaty::{Chess, Move};

pub(super) use self::render_explorer::{ExplorerPanel, ExplorerParts};
use super::Workspace;
use super::explore_online::OnlineExplorer;
use super::probe_tablebase::TablebaseQuestion;
use super::request_online::Question;
use super::start_workspace::defer_update;
use crate::edit_game::GamePanel;
use crate::explore_online::ExploreOnlineView;
use crate::probe_tablebase::TablebaseView;

/// The explorer of the game tab that shows it.
pub(super) struct ShownExplorer {
    tab_id: TabId,
    panel: Entity<ExplorerPanel>,
    visible: bool,
}

/// The explorers and the panel that shows one of them.
pub(super) struct Explorers {
    shown: Option<ShownExplorer>,
    pub(super) online: OnlineExplorer,
    pub(super) tablebase: TablebaseQuestion,
}

impl Explorers {
    pub(super) fn load(choices: &dyn ChoiceStore) -> Self {
        Self {
            shown: None,
            online: OnlineExplorer::load(choices),
            tablebase: Question::new(),
        }
    }
}

/// Lets `take` handle events of a view once the view is no longer in use.
fn hand_over<E: 'static>(
    weak: WeakEntity<Workspace>,
    take: impl Fn(&mut Workspace, E, &mut Context<Workspace>) + Copy + 'static,
) -> impl Fn(E, &mut App) + 'static {
    move |event, cx| {
        defer_update(cx, weak.clone(), move |workspace, cx| {
            take(workspace, event, cx)
        });
    }
}

impl Workspace {
    pub(super) fn ensure_explorer_panel(
        &mut self,
        tab_id: TabId,
        cx: &mut Context<Self>,
    ) -> Entity<ExplorerPanel> {
        if let Some(shown) = self
            .explorer
            .shown
            .as_ref()
            .filter(|shown| shown.tab_id == tab_id)
        {
            return shown.panel.clone();
        }
        self.explorer.online.question = Question::new();
        self.explorer.tablebase = Question::new();
        let parts = ExplorerParts {
            database: self.create_database_explorer(tab_id, cx),
            online: self.create_online_view(tab_id, cx),
            tablebase: Self::create_tablebase_view(tab_id, cx),
        };
        let source = self.explorer.online.settings.source;
        let choose = hand_over(cx.weak_entity(), Self::choose_online_source);
        let panel = cx.new(|_| ExplorerPanel::new(source, parts, choose));
        self.explorer.shown = Some(ShownExplorer {
            tab_id,
            panel: panel.clone(),
            visible: false,
        });
        panel
    }

    fn create_online_view(
        &self,
        tab_id: TabId,
        cx: &mut Context<Self>,
    ) -> Entity<ExploreOnlineView> {
        let filter = self.explorer.online.settings.filter.clone();
        let decide = hand_over(cx.weak_entity(), move |workspace, event, cx| {
            workspace.on_online_event(tab_id, event, cx);
        });
        cx.new(|cx| ExploreOnlineView::new(filter, decide, cx))
    }

    fn create_tablebase_view(tab_id: TabId, cx: &mut Context<Self>) -> Entity<TablebaseView> {
        let decide = hand_over(cx.weak_entity(), move |workspace, event, cx| {
            workspace.on_tablebase_event(tab_id, event, cx);
        });
        cx.new(|cx| TablebaseView::new(decide, cx))
    }

    pub(super) fn update_explorer_panel(
        &self,
        cx: &mut Context<Self>,
        update: impl FnOnce(&mut ExplorerPanel, &mut Context<ExplorerPanel>),
    ) {
        if let Some(shown) = &self.explorer.shown {
            shown.panel.update(cx, update);
        }
    }

    /// The position to explore, or `None` while no explorer is visible.
    pub(super) fn explorer_position(&self) -> Option<Chess> {
        let shown = self.explorer.shown.as_ref().filter(|shown| shown.visible)?;
        if self.pages.page() != Page::Board || self.tabs.active() != Some(shown.tab_id) {
            return None;
        }
        let game = self.tabs.active_tab()?.content().as_game()?;
        Some(game.position().clone())
    }

    /// Asks about the visible position whatever is not known yet; stops everything else.
    pub(super) fn refresh_explorer(&mut self, cx: &mut Context<Self>) {
        self.refresh_database_explorer(cx);
        self.refresh_online(cx);
        self.refresh_tablebase(cx);
    }

    pub(super) fn forget_explorer_tab(&mut self, tab_id: TabId, cx: &mut Context<Self>) {
        if self
            .explorer
            .shown
            .as_ref()
            .is_some_and(|shown| shown.tab_id == tab_id)
        {
            self.explorer.shown = None;
            self.refresh_explorer(cx);
        }
    }

    pub(super) fn on_game_panel_changed(
        &mut self,
        tab_id: TabId,
        panel: GamePanel,
        cx: &mut Context<Self>,
    ) {
        if let Some(shown) = self
            .explorer
            .shown
            .as_mut()
            .filter(|shown| shown.tab_id == tab_id)
        {
            shown.visible = panel == GamePanel::Explorer;
            self.refresh_explorer(cx);
        }
    }

    pub(super) fn play_explorer_move(&mut self, tab_id: TabId, mv: Move, cx: &mut Context<Self>) {
        if self.tabs.active() != Some(tab_id) {
            return;
        }
        let Some(game) = self
            .tabs
            .tab(tab_id)
            .and_then(|tab| tab.content().as_game())
        else {
            return;
        };
        let tree = game.tree();
        let next_step = tree
            .children(game.selected())
            .and_then(|children| children.first().copied())
            .and_then(|node| tree.node(node))
            .and_then(|node| node.step());
        let choice =
            if next_step.is_some_and(|step| step != kingfisher_domain::game_tree::Step::Move(mv)) {
                kingfisher_app::edit_game::PlayChoice::NewVariation
            } else {
                kingfisher_app::edit_game::PlayChoice::NewMainLine
            };
        let mut applied = false;
        self.apply_game_update(
            tab_id,
            &mut |game| {
                applied = game
                    .play_move(mv, choice)
                    .is_ok_and(|result| result.changed);
            },
            cx,
        );
        if applied {
            self.reload_active_game_view(cx);
            self.on_position_changed(tab_id, cx);
        }
    }
}
