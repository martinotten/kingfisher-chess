//! Drawing the explorer: which games to look at, the tablebase, and the chosen explorer.

use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Context, Div, Entity, IntoElement, Render, Role, Stateful, Window, div, prelude::*, px,
};
use kingfisher_app::explore_online::{OnlineSource, OnlineState};
use kingfisher_app::probe_tablebase::TablebaseState;

use crate::apply_theme::{Button, ButtonKind, Theme};
use crate::explore_online::ExploreOnlineView;
use crate::explore_position::ExplorePositionView;
use crate::probe_tablebase::TablebaseView;
use crate::translate_text::{Language, tr};

/// The views that share the panel.
pub(in super::super) struct ExplorerParts {
    pub(in super::super) database: Entity<ExplorePositionView>,
    pub(in super::super) online: Entity<ExploreOnlineView>,
    pub(in super::super) tablebase: Entity<TablebaseView>,
}

type ChooseSource = Rc<dyn Fn(Option<OnlineSource>, &mut App)>;

/// The panel beside a game.
pub(in super::super) struct ExplorerPanel {
    source: Option<OnlineSource>,
    parts: ExplorerParts,
    tablebase_shown: bool,
    choose: ChooseSource,
}

impl ExplorerPanel {
    pub(super) fn new(
        source: Option<OnlineSource>,
        parts: ExplorerParts,
        choose: impl Fn(Option<OnlineSource>, &mut App) + 'static,
    ) -> Self {
        Self {
            source,
            parts,
            tablebase_shown: false,
            choose: Rc::new(choose),
        }
    }

    pub(in super::super) fn refresh_database(&self, cx: &mut Context<Self>) {
        self.parts.database.update(cx, |view, cx| view.refresh(cx));
    }

    pub(in super::super) fn show_online(
        &mut self,
        source: Option<OnlineSource>,
        state: Arc<OnlineState>,
        cx: &mut Context<Self>,
    ) {
        self.source = source;
        if let Some(source) = source {
            let online = &self.parts.online;
            online.update(cx, |view, cx| view.show(source, state, cx));
        }
        cx.notify();
    }

    /// Shows what the tablebase knows; `None` hides it.
    pub(in super::super) fn show_tablebase(
        &mut self,
        state: Option<Arc<TablebaseState>>,
        cx: &mut Context<Self>,
    ) {
        self.tablebase_shown = state.is_some();
        if let Some(state) = state {
            let tablebase = &self.parts.tablebase;
            tablebase.update(cx, |view, cx| view.show(state, cx));
        }
        cx.notify();
    }

    fn render_sources(&self, language: Language, cx: &mut Context<Self>) -> Stateful<Div> {
        let source = |id, label, source: Option<OnlineSource>| {
            let chosen = self.source == source;
            let kind = if chosen {
                ButtonKind::Primary
            } else {
                ButtonKind::Secondary
            };
            Button::new(id, label, kind)
                .on_click(cx.listener(move |panel, _, _, cx| (panel.choose)(source, cx)))
                .render(cx)
                .aria_selected(chosen)
        };
        let database = tr!(language, "explore.source.database");
        let masters = tr!(language, "explore.source.masters");
        let lichess = tr!(language, "explore.source.lichess");
        let sources = [
            source("explorer-database", database, None),
            source("explorer-masters", masters, Some(OnlineSource::Masters)),
            source("explorer-lichess", lichess, Some(OnlineSource::Lichess)),
        ];
        div()
            .id("explorer-sources")
            .role(Role::Group)
            .aria_label(tr!(language, "explore.source.label"))
            .flex()
            .flex_wrap()
            .flex_none()
            .gap(px(Theme::current(cx).spacing.xs))
            .children(sources)
    }
}

impl Render for ExplorerPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let sources = self.render_sources(Language::current(cx), cx);
        let panel = div()
            .id("explorer-panel")
            .debug_selector(|| "explorer-panel".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(theme.palette.background)
            .p(px(theme.spacing.sm))
            .overflow_y_scroll()
            .child(sources)
            .when(self.tablebase_shown, |panel| {
                panel.child(self.parts.tablebase.clone())
            });
        match self.source {
            None => panel.child(self.parts.database.clone()),
            Some(_) => panel.child(self.parts.online.clone()),
        }
    }
}
