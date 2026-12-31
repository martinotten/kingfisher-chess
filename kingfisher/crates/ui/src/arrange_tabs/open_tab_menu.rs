//! The menu of a tab in the tab bar.

use gpui::{
    App, AppContext as _, Context, DismissEvent, Entity, Pixels, Point, Subscription, Window,
};
use kingfisher_app::arrange_tabs::TabId;

use super::{TabBarItem, TabBarView, TabEvent};
use crate::apply_theme::{ActionMenu, MenuAction, MenuPlace};
use crate::assign_keys::{KeyCommand, WINDOW_AREA};
use crate::translate_text::{Language, tr};

/// Names the shown tab.
pub const RENAME_TAB: KeyCommand = KeyCommand {
    area: WINDOW_AREA,
    slug: "rename-tab",
    keys: "F2",
};

/// Closes the shown tab.
pub const CLOSE_TAB: KeyCommand = KeyCommand {
    area: WINDOW_AREA,
    slug: "close-tab",
    keys: "Main+W",
};

/// The open menu of a tab.
pub(super) struct TabMenu {
    pub(super) view: Entity<ActionMenu>,
    _dismissed: Subscription,
}

fn menu_entries(
    item: &TabBarItem,
    alone: bool,
    language: Language,
    cx: &App,
) -> [(MenuAction, TabEvent); 4] {
    let entry = |slug, label, key: String, enabled| MenuAction {
        slug,
        label,
        key,
        enabled,
    };
    [
        (
            entry(
                "rename",
                tr!(language, "tabs.rename"),
                RENAME_TAB.label(cx),
                true,
            ),
            TabEvent::Rename(item.id),
        ),
        (
            entry(
                "duplicate",
                tr!(language, "tabs.duplicate"),
                String::new(),
                item.can_copy,
            ),
            TabEvent::Duplicate(item.id),
        ),
        (
            entry(
                "close",
                tr!(language, "tabs.close"),
                CLOSE_TAB.label(cx),
                true,
            ),
            TabEvent::Close(item.id),
        ),
        (
            entry(
                "close-others",
                tr!(language, "tabs.close_others"),
                String::new(),
                !alone,
            ),
            TabEvent::CloseOthers(item.id),
        ),
    ]
}

impl TabBarView {
    fn run_entry(&self, event: Option<&TabEvent>, cx: &mut Context<Self>) {
        if let Some(event) = event {
            self.emit(*event, cx);
        }
    }

    pub(super) fn open_menu(
        &mut self,
        (id, at): (TabId, Point<Pixels>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(item) = self.items.iter().find(|item| item.id == id) else {
            return;
        };
        let language = Language::current(cx);
        let entries = menu_entries(item, self.items.len() == 1, language, cx);
        let events = entries.clone().map(|(_, event)| event);
        let actions = Vec::from(entries.map(|(action, _)| action));
        let place = MenuPlace {
            prefix: "tab",
            label: tr!(language, "tabs.menu"),
            at,
        };
        let weak = cx.weak_entity();
        let menu = cx.new(|cx| {
            ActionMenu::open(place, actions, window, cx).on_choose(move |index, _, cx| {
                drop(weak.update(cx, |bar, cx| bar.run_entry(events.get(index), cx)));
            })
        });
        let dismissed = cx.subscribe(&menu, |bar, _, _: &DismissEvent, cx| {
            bar.menu = None;
            cx.notify();
        });
        self.menu = Some(TabMenu {
            view: menu,
            _dismissed: dismissed,
        });
        cx.notify();
    }
}
