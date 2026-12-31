//! One place that maps each `TabContent` kind to its view, checks and issue.

use kingfisher_app::arrange_tabs::{PendingGame, Tab, TabContent, TabId, Tabs};
use kingfisher_app::locate_game::TabIssue;

/// The view kind selected for the active tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ActiveKind {
    Start,
    Game(TabId),
    Pending(TabId),
    Activity(TabId),
    Missing,
}

pub(super) fn active_kind(tabs: &Tabs) -> ActiveKind {
    let Some(tab) = tabs.active_tab() else {
        return ActiveKind::Missing;
    };
    match tab.content() {
        TabContent::Start => ActiveKind::Start,
        TabContent::Game(_) => ActiveKind::Game(tab.id()),
        TabContent::Pending(_) => ActiveKind::Pending(tab.id()),
        TabContent::Activity(_) => ActiveKind::Activity(tab.id()),
    }
}

pub(super) fn tab_issue(tab: &Tab) -> Option<TabIssue> {
    match tab.content() {
        TabContent::Game(game) => game.file_issue().cloned(),
        TabContent::Pending(PendingGame { issue, .. }) => issue.clone(),
        TabContent::Start | TabContent::Activity(_) => None,
    }
}
