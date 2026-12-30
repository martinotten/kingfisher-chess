//! The left bar and switching between Board, Files and Engines.

use gpui::{Context, KeyDownEvent, Role, Stateful, div, prelude::*, px};

use super::Workspace;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr};

/// A place in the window chosen from the left bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    /// The tabs, including the board and start page.
    Board,
    /// The Files page.
    Files,
    /// The Engines page.
    Engines,
}

impl Page {
    /// All places shown in the left bar in display order.
    pub const ALL: [Self; 3] = [Self::Board, Self::Files, Self::Engines];

    /// Translated name shown in the bar.
    pub fn title(self, language: Language) -> &'static str {
        match self {
            Self::Board => tr!(language, "page.board"),
            Self::Files => tr!(language, "page.files"),
            Self::Engines => tr!(language, "page.engines"),
        }
    }

    /// Icon glyph shown above the name.
    pub fn icon(self) -> &'static str {
        match self {
            Self::Board => "♜",
            Self::Files => "▤",
            Self::Engines => "⚙",
        }
    }

    /// Shortcut displayed next to the name.
    pub fn key(self) -> &'static str {
        match self {
            Self::Board => "Shift+B",
            Self::Files => "Shift+F",
            Self::Engines => "Shift+E",
        }
    }

    /// Stable element id used in debug selectors and accessibility.
    pub fn debug_id(self) -> &'static str {
        match self {
            Self::Board => "sidebar-board",
            Self::Files => "sidebar-files",
            Self::Engines => "sidebar-engines",
        }
    }
}

fn sidebar_content(page: Page, title: &str, key: &str, theme: Theme) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(2.0))
        .child(div().text_size(px(theme.text.lg)).child(page.icon()))
        .child(
            div()
                .whitespace_nowrap()
                .text_size(px(theme.text.xs))
                .child(title.to_owned()),
        )
        .child(
            div()
                .whitespace_nowrap()
                .text_size(px(9.0))
                .text_color(theme.palette.muted_text)
                .child(key.to_owned()),
        )
}

impl Workspace {
    /// The page currently shown.
    pub fn page(&self) -> Page {
        self.page
    }

    /// Whether the left bar is visible.
    pub fn sidebar_visible(&self) -> bool {
        self.sidebar_visible
    }

    /// Shows one place, stopping or starting analysis when Board is left or entered.
    pub(super) fn show_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page == page {
            self.focus_active(cx);
            return;
        }
        if self.page == Page::Board {
            self.finish_active_comment(cx);
            self.active.analysis = None;
            if let Some((_, view)) = self.active.view.clone() {
                view.update(cx, |view, cx| view.clear_analysis(cx));
            }
        }
        self.page = page;
        match page {
            Page::Board => {
                self.refresh_active_view(cx);
            }
            Page::Files => {
                self.refresh_files(cx);
            }
            Page::Engines => {
                self.sync_install_engine(cx);
            }
        }
        self.focus_active(cx);
        cx.notify();
    }

    /// Hides or shows the left bar.
    pub(super) fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.sidebar_visible = !self.sidebar_visible;
        self.focus_active(cx);
        cx.notify();
    }

    pub(super) fn sidebar_item(
        &self,
        page: Page,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let language = Language::current(cx);
        let active = self.page == page;
        let title = page.title(language);
        let key =
            crate::translate_text::shortcut_text(language, cx.platform_info().is_mac(), page.key());
        let debug_id = page.debug_id();
        let aria = format!("{title} ({key})");
        div()
            .id(debug_id)
            .debug_selector(move || debug_id.to_owned())
            .role(Role::Button)
            .aria_label(aria)
            .aria_selected(active)
            .tab_index(0)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(2.0))
            .w_full()
            .min_h(px(56.0))
            .px(px(theme.spacing.xs))
            .py(px(theme.spacing.xs))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(if active {
                theme.palette.accent
            } else {
                theme.palette.background
            })
            .bg(if active {
                theme.palette.panel_hover
            } else {
                theme.palette.background
            })
            .text_color(if active {
                theme.palette.text
            } else {
                theme.palette.muted_text
            })
            .cursor_pointer()
            .focus(move |style| crate::apply_theme::apply_focus(style, &theme))
            .hover(move |style| style.bg(theme.palette.panel_hover))
            .on_click(cx.listener(move |workspace, _, _, cx| {
                workspace.show_page(page, cx);
            }))
            .on_key_down(cx.listener(move |workspace, event, _, cx| {
                workspace.sidebar_key(page, event, cx);
            }))
            .child(sidebar_content(page, title, &key, theme))
    }

    pub(super) fn sidebar_key(&mut self, page: Page, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let activation = matches!(event.keystroke.key.as_str(), "enter" | "space")
            && !event.keystroke.modifiers.modified();
        if activation {
            self.show_page(page, cx);
        }
    }

    pub(super) fn render_sidebar(
        &self,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let mut bar = div()
            .id("sidebar")
            .debug_selector(|| "sidebar".to_owned())
            .role(Role::Navigation)
            .aria_label(tr!(Language::current(cx), "page.navigation"))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w(px(84.0))
            .flex_none()
            .h_full()
            .p(px(theme.spacing.xs))
            .border_r_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.background);
        for page in Page::ALL {
            bar = bar.child(self.sidebar_item(page, theme, cx));
        }
        bar
    }
}
