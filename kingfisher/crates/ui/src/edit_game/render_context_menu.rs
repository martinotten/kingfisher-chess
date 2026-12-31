//! The menu of a move with the commands that apply to it.

use gpui::{AppContext as _, Context, DismissEvent, Entity, Pixels, Point, Subscription, Window};
use kingfisher_domain::game_tree::NodeId;

use super::build_commands::command_slug;
use super::{CommandId, EditGameView};
use crate::apply_theme::{ActionMenu, MenuAction, MenuPlace};
use crate::translate_text::{Language, tr};

const MENU_ITEMS: [CommandId; 14] = [
    CommandId::Promote,
    CommandId::MakeMain,
    CommandId::Delete,
    CommandId::Comment,
    CommandId::Glyph1,
    CommandId::Glyph2,
    CommandId::Glyph3,
    CommandId::Glyph4,
    CommandId::Glyph5,
    CommandId::Glyph6,
    CommandId::ClearShapes,
    CommandId::CopyPgn,
    CommandId::CopyFen,
    CommandId::SaveImage,
];

/// The open menu of a move.
pub(super) struct ContextMenu {
    pub(super) view: Entity<ActionMenu>,
    _dismissed: Subscription,
}

/// Where a new move menu opens.
#[derive(Clone, Copy)]
pub(crate) struct ContextMenuRequest {
    pub(crate) node: NodeId,
    /// Point of the window.
    pub(crate) at: Point<Pixels>,
}

impl EditGameView {
    fn run_entry(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = MENU_ITEMS.get(index) {
            self.execute_command(*id, window, cx);
        }
    }

    pub(crate) fn selected_row_menu_request(&self) -> Option<ContextMenuRequest> {
        let snapshot = self.snapshot.as_ref()?;
        let row = self.row_index.get(&snapshot.selected).copied()?;
        let bounds = self.list_state.bounds_for_item(row)?;
        Some(ContextMenuRequest {
            node: snapshot.selected,
            at: bounds.origin,
        })
    }

    /// Selects the move and offers what can be done with it.
    pub(crate) fn open_context_menu(
        &mut self,
        request: ContextMenuRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.select_node(request.node, window, cx);
        let language = Language::current(cx);
        let actions = MENU_ITEMS.map(|id| {
            let entry = self.command_entry(id, language);
            MenuAction {
                slug: command_slug(id),
                label: entry.name,
                key: entry.key.label(cx),
                enabled: entry.enabled,
            }
        });
        let place = MenuPlace {
            prefix: "edit",
            label: tr!(language, "edit.menu.label"),
            at: request.at,
        };
        let weak = cx.weak_entity();
        let menu = cx.new(|cx| {
            ActionMenu::open(place, Vec::from(actions), window, cx).on_choose(
                move |index, window, cx| {
                    drop(weak.update(cx, |view, cx| view.run_entry(index, window, cx)));
                },
            )
        });
        let dismissed = cx.subscribe(&menu, |view, _, _: &DismissEvent, cx| {
            view.context_menu = None;
            cx.notify();
        });
        self.context_menu = Some(ContextMenu {
            view: menu,
            _dismissed: dismissed,
        });
        cx.notify();
    }
}
