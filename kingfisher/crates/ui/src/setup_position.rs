//! The position editor view: board, palette, fields, validation and confirmation.

mod build_inputs;
mod compute_layout;
mod connect_setup;
mod press_keys;
mod render_board;
mod render_controls;
mod render_palette;
mod resolve_pointer;
mod translate_setup;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Focusable, IntoElement, MouseButton, Pixels, Render,
    Stateful, Window, div, prelude::*, px,
};
use kingfisher_app::setup_position::{SetupAction, SetupSnapshot};
use shakmaty::Square;

use self::build_inputs::{FieldInputs, build_inputs, sync_inputs};
use self::compute_layout::SetupLayout;
use self::connect_setup::{SetupAccess, SetupEvent, SetupUpdate, build_opening};
use self::resolve_pointer::DragState;
use self::translate_setup::palette_index;
use crate::apply_theme::{EmptyState, Theme};
use crate::search_opening::OpeningSearchView;
use crate::translate_text::{Language, tr};

pub use self::connect_setup::{
    SetupEvent as SetupPositionEvent, SetupUpdate as SetupPositionUpdate,
};

type EventHandler = Rc<dyn Fn(SetupEvent, &mut App)>;

/// The position editor rendered for one setup session.
pub struct SetupPositionView {
    access: SetupAccess,
    snapshot: Option<SetupSnapshot>,
    event_handler: Option<EventHandler>,
    inputs: FieldInputs,
    opening: Entity<OpeningSearchView>,
    board_focus: FocusHandle,
    palette_focus: FocusHandle,
    root_focus: FocusHandle,
    cursor: Square,
    palette_index: usize,
    ep_open: bool,
    drag: Option<DragState>,
    board_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    board_side: f32,
}

impl SetupPositionView {
    /// Creates the editor from its tab access.
    pub fn new(access: SetupAccess, cx: &mut Context<Self>) -> Self {
        let language = Language::current(cx);
        let weak = cx.weak_entity();
        let inputs = build_inputs(cx, &weak, language);
        let opening = build_opening(cx, language);
        let initial = access.read(cx);
        let mut view = Self {
            access,
            snapshot: None,
            event_handler: None,
            inputs,
            opening,
            board_focus: cx.focus_handle().tab_stop(true).tab_index(0),
            palette_focus: cx.focus_handle().tab_stop(true).tab_index(0),
            root_focus: cx.focus_handle(),
            cursor: Square::A1,
            palette_index: 0,
            ep_open: false,
            drag: None,
            board_bounds: Rc::new(RefCell::new(None)),
            bounds: Rc::new(RefCell::new(None)),
            board_side: 480.0,
        };
        if let Some(snapshot) = initial {
            view.install_snapshot(snapshot, cx);
        }
        view
    }

    /// Sets the callback receiving view events.
    pub fn set_event_handler(&mut self, handler: impl Fn(SetupEvent, &mut App) + 'static) {
        self.event_handler = Some(Rc::new(handler));
    }

    /// Reads the access again and redraws when the owner changed the session.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        match self.access.read(cx) {
            Some(snapshot) => self.install_snapshot(snapshot, cx),
            None => {
                self.snapshot = None;
                self.drag = None;
                cx.notify();
            }
        }
    }

    /// The current snapshot, if the session still exists.
    pub fn snapshot(&self) -> Option<&SetupSnapshot> {
        self.snapshot.as_ref()
    }

    /// Gives keyboard focus to the board.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.board_focus, cx);
    }

    pub(super) fn install_snapshot(&mut self, next: SetupSnapshot, cx: &mut Context<Self>) {
        self.palette_index = palette_index(next.brush);
        if next.confirm_apply {
            self.ep_open = false;
            self.drag = None;
        }
        sync_inputs(&self.inputs, &next, cx);
        self.snapshot = Some(next);
        cx.notify();
    }

    pub(super) fn dispatch(&mut self, action: &SetupAction, cx: &mut Context<Self>) {
        let Some(update) = self.access.update(cx, action) else {
            self.snapshot = None;
            cx.notify();
            return;
        };
        let SetupUpdate { snapshot, effects } = update;
        self.install_snapshot(snapshot, cx);
        if let Some(applied) = effects.applied {
            self.emit_event(SetupEvent::Apply(applied), cx);
        }
        if effects.cancelled {
            self.emit_event(SetupEvent::Cancel, cx);
        }
    }

    fn emit_event(&self, event: SetupEvent, cx: &mut App) {
        if let Some(handler) = &self.event_handler {
            handler(event, cx);
        }
    }

    fn render_missing(&self, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let language = Language::current(cx);
        div()
            .id("setup-position-empty")
            .debug_selector(|| "setup-position-empty".to_owned())
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(
                EmptyState::new(
                    "setup-missing",
                    tr!(language, "setup.missing.title"),
                    tr!(language, "setup.missing.description"),
                )
                .render(cx),
            )
    }

    fn render_header(
        &self,
        snapshot: &SetupSnapshot,
        layout: SetupLayout,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let title = if snapshot.mode.is_edit() {
            tr!(language, "setup.title.edit")
        } else {
            tr!(language, "setup.title.new")
        };
        let mut header = div()
            .id("setup-header")
            .flex()
            .items_center()
            .gap(px(theme.spacing.sm))
            .px(px(layout.padding))
            .pt(px(layout.padding))
            .w_full()
            .child(
                div()
                    .id("setup-title")
                    .debug_selector(|| "setup-title".to_owned())
                    .role(gpui::Role::Heading)
                    .aria_level(2)
                    .text_size(px(theme.text.lg))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(theme.palette.text)
                    .child(title),
            );
        if snapshot.mode.is_edit() {
            header = header.child(
                div()
                    .id("setup-in-place-banner")
                    .debug_selector(|| "setup-in-place-banner".to_owned())
                    .role(gpui::Role::Status)
                    .aria_label(tr!(language, "setup.edit.banner"))
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.accent_foreground)
                    .child(tr!(language, "setup.edit.banner")),
            );
        }
        header
    }
}

fn arrange_body(
    board: Stateful<gpui::Div>,
    controls: Stateful<gpui::Div>,
    layout: SetupLayout,
) -> Stateful<gpui::Div> {
    let board_box = div()
        .id("setup-board-panel")
        .debug_selector(|| "setup-board-panel".to_owned())
        .flex()
        .justify_center()
        .items_start()
        .flex_none()
        .child(board);
    if layout.stacked {
        stacked_body(board_box, controls, layout)
    } else {
        wide_body(board_box, controls, layout)
    }
}

fn stacked_body(
    board: Stateful<gpui::Div>,
    controls: Stateful<gpui::Div>,
    layout: SetupLayout,
) -> Stateful<gpui::Div> {
    div()
        .id("setup-body")
        .debug_selector(|| "setup-body".to_owned())
        .flex()
        .flex_col()
        .gap(px(layout.gap))
        .w_full()
        .px(px(layout.padding))
        .pb(px(layout.padding))
        .child(board)
        .child(
            div()
                .id("setup-controls")
                .debug_selector(|| "setup-controls".to_owned())
                .flex()
                .flex_col()
                .w_full()
                .min_w(px(0.0))
                .child(controls),
        )
}

fn wide_body(
    board: Stateful<gpui::Div>,
    controls: Stateful<gpui::Div>,
    layout: SetupLayout,
) -> Stateful<gpui::Div> {
    div()
        .id("setup-body")
        .debug_selector(|| "setup-body".to_owned())
        .flex()
        .flex_row()
        .flex_1()
        .gap(px(layout.gap))
        .min_h(px(0.0))
        .w_full()
        .px(px(layout.padding))
        .pb(px(layout.padding))
        .child(
            div()
                .flex()
                .flex_1()
                .min_w(px(0.0))
                .justify_center()
                .items_start()
                .child(board),
        )
        .child(
            div()
                .id("setup-controls")
                .debug_selector(|| "setup-controls".to_owned())
                .flex()
                .flex_col()
                .flex_none()
                .w(px(layout.controls_width))
                .h_full()
                .min_h(px(0.0))
                .overflow_y_scroll()
                .child(controls),
        )
}

impl Focusable for SetupPositionView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.board_focus.clone()
    }
}

impl SetupPositionView {
    fn render_empty(&self, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        div()
            .id("setup-position")
            .debug_selector(|| "setup-position".to_owned())
            .size_full()
            .bg(theme.palette.background)
            .text_color(theme.palette.text)
            .child(
                div()
                    .id("setup-position-missing")
                    .role(gpui::Role::Group)
                    .aria_label(tr!(language, "setup.title.new"))
                    .child(self.render_missing(cx)),
            )
    }
}

impl Render for SetupPositionView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(snapshot) = self.snapshot.clone() else {
            return self.render_empty(cx);
        };
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let layout = self.own_layout();
        self.board_side = layout.board_side;
        let header = self.render_header(&snapshot, layout, cx);
        let board = self.render_board(&snapshot, window, cx);
        let controls = self.render_controls(&snapshot, cx);
        let body = arrange_body(board, controls, layout);
        let title = if snapshot.mode.is_edit() {
            tr!(language, "setup.title.edit")
        } else {
            tr!(language, "setup.title.new")
        };
        let mut root = div()
            .id("setup-position")
            .debug_selector(|| "setup-position".to_owned())
            .role(gpui::Role::Group)
            .aria_label(title)
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .bg(theme.palette.background)
            .text_color(theme.palette.text)
            .track_focus(&self.root_focus)
            .capture_key_down(cx.listener(Self::on_key_capture))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, _, _, cx| {
                    if view.ep_open {
                        view.ep_open = false;
                        cx.notify();
                    }
                }),
            )
            .when(layout.stacked, |root| root.overflow_y_scroll())
            .child(self.bounds_probe(cx.weak_entity()))
            .child(self.global_pointer_listener(cx))
            .child(header)
            .child(body);
        if let Some(confirm) = self.render_confirm(&snapshot, cx) {
            root = root.child(confirm);
        }
        root
    }
}
