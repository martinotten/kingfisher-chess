//! The left bar and switching between Board, Files, Engines and Play.

use gpui::{Context, KeyDownEvent, Role, Stateful, div, prelude::*, px};
use kingfisher_app::arrange_tabs::{ActivityKind, Page, TabContent};

use super::Workspace;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr};

fn page_title(page: Page, language: Language) -> &'static str {
    match page {
        Page::Board => tr!(language, "page.board"),
        Page::Files => tr!(language, "page.files"),
        Page::Engines => tr!(language, "page.engines"),
    }
}

fn page_icon(page: Page) -> &'static str {
    match page {
        Page::Board => "♜",
        Page::Files => "▤",
        Page::Engines => "⚙",
    }
}

fn page_key(page: Page) -> &'static str {
    match page {
        Page::Board => "Shift+B",
        Page::Files => "Shift+F",
        Page::Engines => "Shift+E",
    }
}

fn page_debug_id(page: Page) -> &'static str {
    match page {
        Page::Board => "sidebar-board",
        Page::Files => "sidebar-files",
        Page::Engines => "sidebar-engines",
    }
}

fn sidebar_colour(theme: Theme, active: bool, border: bool) -> gpui::Rgba {
    match (active, border) {
        (true, true) => theme.palette.accent,
        (true, false) => theme.palette.panel_hover,
        (false, _) => theme.palette.background,
    }
}

fn sidebar_text_colour(theme: Theme, active: bool) -> gpui::Rgba {
    if active {
        theme.palette.text
    } else {
        theme.palette.muted_text
    }
}

#[derive(Clone, Copy)]
enum SidebarPlace {
    Page(Page),
    Play,
    Puzzles,
}

impl SidebarPlace {
    fn active(self, workspace: &Workspace) -> bool {
        match self {
            Self::Page(page) => workspace.pages.page() == page,
            Self::Play => {
                workspace.pages.page() == Page::Board
                    && workspace.tabs.active_tab().is_some_and(|tab| {
                        matches!(
                            tab.content(),
                            TabContent::Activity(ActivityKind::PlayEngine)
                        )
                    })
            }
            Self::Puzzles => {
                workspace.pages.page() == Page::Board
                    && workspace.tabs.active_tab().is_some_and(|tab| {
                        matches!(
                            tab.content(),
                            TabContent::Activity(ActivityKind::SolvePuzzles)
                        )
                    })
            }
        }
    }

    fn title(self, language: Language) -> &'static str {
        match self {
            Self::Page(page) => page_title(page, language),
            Self::Play => tr!(language, "page.play"),
            Self::Puzzles => tr!(language, "page.puzzles"),
        }
    }

    fn icon(self) -> &'static str {
        match self {
            Self::Page(page) => page_icon(page),
            Self::Play => "♟",
            Self::Puzzles => "♞",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Page(page) => page_key(page),
            Self::Play => "Shift+P",
            Self::Puzzles => "Shift+U",
        }
    }

    fn debug_id(self) -> &'static str {
        match self {
            Self::Page(page) => page_debug_id(page),
            Self::Play => "sidebar-play",
            Self::Puzzles => "sidebar-puzzles",
        }
    }

    fn activate(self, workspace: &mut Workspace, cx: &mut Context<Workspace>) {
        match self {
            Self::Page(page) => workspace.show_page(page, cx),
            Self::Play => workspace.show_play_engine(cx),
            Self::Puzzles => workspace.show_solve_puzzles(cx),
        }
    }
}

fn sidebar_content(icon: &str, title: &str, key: &str, theme: Theme) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(2.0))
        .child(div().text_size(px(theme.text.lg)).child(icon.to_owned()))
        .child(
            div()
                .whitespace_nowrap()
                .text_size(px(theme.text.xs))
                .child(title.to_owned()),
        )
        .child(
            div()
                .whitespace_nowrap()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(key.to_owned()),
        )
}

impl Workspace {
    /// The page currently shown.
    pub fn page(&self) -> Page {
        self.pages.page()
    }

    /// Whether the left bar is visible.
    pub fn sidebar_visible(&self) -> bool {
        self.pages.sidebar_visible()
    }

    /// Shows one place, stopping or starting analysis when Board is left or entered.
    pub(super) fn show_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.pages.page() == page {
            self.focus_active(cx);
            return;
        }
        if self.pages.page() == Page::Board && page != Page::Board {
            self.hide_activities(cx);
        }
        if self.pages.page() == Page::Board {
            self.finish_active_comment(cx);
            self.stop_current_analysis();
            if let Some((_, view)) = self.active.view.clone() {
                view.update(cx, |view, cx| view.clear_analysis(cx));
            }
        }
        self.pages.show(page);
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
        self.pages.toggle_sidebar();
        self.save_sidebar_in_order(self.pages.sidebar_visible(), cx);
        self.focus_active(cx);
        cx.notify();
    }

    fn sidebar_entry(
        &self,
        place: SidebarPlace,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let language = Language::current(cx);
        let active = place.active(self);
        let title = place.title(language);
        let key = crate::translate_text::shortcut_text(
            language,
            cx.platform_info().is_mac(),
            place.key(),
        );
        let debug_id = place.debug_id();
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
            .border_color(sidebar_colour(theme, active, true))
            .bg(sidebar_colour(theme, active, false))
            .text_color(sidebar_text_colour(theme, active))
            .cursor_pointer()
            .focus(move |style| crate::apply_theme::apply_focus(style, &theme))
            .hover(move |style| style.bg(theme.palette.panel_hover))
            .on_click(cx.listener(move |workspace, _, _, cx| {
                place.activate(workspace, cx);
            }))
            .on_key_down(cx.listener(move |workspace, event, _, cx| match place {
                SidebarPlace::Page(page) => workspace.sidebar_key(page, event, cx),
                SidebarPlace::Play => workspace.sidebar_play_key(event, cx),
                SidebarPlace::Puzzles => workspace.sidebar_puzzles_key(event, cx),
            }))
            .child(sidebar_content(place.icon(), title, &key, theme))
    }

    fn sidebar_play_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let activation = matches!(event.keystroke.key.as_str(), "enter" | "space")
            && !event.keystroke.modifiers.modified();
        if activation {
            self.show_play_engine(cx);
        }
    }

    pub(super) fn sidebar_puzzles_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let activation = matches!(event.keystroke.key.as_str(), "enter" | "space")
            && !event.keystroke.modifiers.modified();
        if activation {
            self.show_solve_puzzles(cx);
        }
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
            bar = bar.child(self.sidebar_entry(SidebarPlace::Page(page), theme, cx));
            if page == Page::Board {
                bar = bar.child(self.sidebar_entry(SidebarPlace::Play, theme, cx));
                bar = bar.child(self.sidebar_entry(SidebarPlace::Puzzles, theme, cx));
            }
        }
        bar
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_colours_distinguish_active_items_from_inactive_ones() {
        let theme = Theme::default();
        assert_eq!(sidebar_colour(theme, true, true), theme.palette.accent);
        assert_eq!(
            sidebar_colour(theme, true, false),
            theme.palette.panel_hover
        );
        assert_eq!(sidebar_colour(theme, false, true), theme.palette.background);
        assert_eq!(
            sidebar_colour(theme, false, false),
            theme.palette.background
        );
        assert_eq!(sidebar_text_colour(theme, true), theme.palette.text);
        assert_eq!(sidebar_text_colour(theme, false), theme.palette.muted_text);
    }
}
