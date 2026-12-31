//! The left bar: one table of its entries with their names, icons and keys.

use gpui::{Context, KeyDownEvent, Role, SharedString, Stateful, div, prelude::*, px};
use kingfisher_app::arrange_tabs::{ActivityKind, Page, TabContent, TabId};

use super::Workspace;
use crate::apply_theme::{TextTooltip, Theme};
use crate::assign_keys::{KeyCommand, NamedCommand, WINDOW_AREA};
use crate::translate_text::{Language, tr};

/// What an entry of the left bar shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Section {
    Page(Page),
    Activity(ActivityKind),
}

/// One entry of the left bar.
struct SidebarEntry {
    section: Section,
    slug: &'static str,
    icon: &'static str,
    keys: &'static str,
    title: fn(Language) -> &'static str,
}

/// The width of the bar on the left in multiples of its text size.
const SIDEBAR_WIDTH: f32 = 104.0 / 12.0;

/// All entries from top to bottom.
const SIDEBAR: [SidebarEntry; 9] = [
    SidebarEntry {
        section: Section::Page(Page::Board),
        slug: "board",
        icon: "♜",
        keys: "Main+Shift+G",
        title: |language| tr!(language, "page.board"),
    },
    SidebarEntry {
        section: Section::Activity(ActivityKind::PlayEngine),
        slug: "play",
        icon: "♟",
        keys: "Main+Shift+P",
        title: |language| tr!(language, "page.play"),
    },
    SidebarEntry {
        section: Section::Activity(ActivityKind::SolvePuzzles),
        slug: "puzzles",
        icon: "♞",
        keys: "Main+Shift+U",
        title: |language| tr!(language, "page.puzzles"),
    },
    SidebarEntry {
        section: Section::Activity(ActivityKind::PracticeOpenings),
        slug: "practice",
        icon: "♝",
        keys: "Main+Shift+O",
        title: |language| tr!(language, "page.practice"),
    },
    SidebarEntry {
        section: Section::Page(Page::Files),
        slug: "files",
        icon: "▤",
        keys: "Main+Shift+F",
        title: |language| tr!(language, "page.files"),
    },
    SidebarEntry {
        section: Section::Page(Page::Databases),
        slug: "databases",
        icon: "▦",
        keys: "Main+Shift+D",
        title: |language| tr!(language, "page.databases"),
    },
    SidebarEntry {
        section: Section::Page(Page::Accounts),
        slug: "accounts",
        icon: "☺",
        keys: "Main+Shift+A",
        title: |language| tr!(language, "page.accounts"),
    },
    SidebarEntry {
        section: Section::Page(Page::Engines),
        slug: "engines",
        icon: "⚙",
        keys: "Main+Shift+E",
        title: |language| tr!(language, "page.engines"),
    },
    SidebarEntry {
        section: Section::Page(Page::Settings),
        slug: "settings",
        icon: "☰",
        keys: "Main+,",
        title: |language| tr!(language, "page.settings"),
    },
];

impl SidebarEntry {
    fn command(&self) -> KeyCommand {
        KeyCommand {
            area: WINDOW_AREA,
            slug: self.slug,
            keys: self.keys,
        }
    }
}

/// All sections with their commands.
pub(super) fn section_commands(
    language: Language,
) -> impl Iterator<Item = (Section, NamedCommand)> {
    SIDEBAR.iter().map(move |entry| {
        let command = NamedCommand {
            name: (entry.title)(language),
            command: entry.command(),
        };
        (entry.section, command)
    })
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

fn sidebar_content(entry: &SidebarEntry, title: &'static str, theme: Theme) -> gpui::Div {
    let title_id = format!("sidebar-title-{}", entry.slug);
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(2.0))
        .child(div().text_size(px(theme.text.md)).child(entry.icon))
        .child(
            div()
                .id(title_id.clone())
                .debug_selector(move || title_id)
                .whitespace_nowrap()
                .text_size(px(theme.text.xs))
                .child(title),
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
        if self.pages.page() == Page::Board {
            self.finish_active_comment(cx);
            self.hide_activities(cx);
            self.stop_current_analysis();
            if let Some((_, view)) = self.active.view.clone() {
                view.update(cx, |view, cx| view.clear_analysis(cx));
            }
        }
        self.stop_recording(cx);
        self.pages.show(page);
        self.refresh_explorer(cx);
        match page {
            Page::Board => {
                self.refresh_active_view(cx);
            }
            Page::Files => {
                self.refresh_files(cx);
            }
            Page::Databases => {
                self.show_databases_page(cx);
            }
            Page::Accounts => self.publish_accounts(cx),
            Page::Engines => {
                self.sync_install_engine(cx);
            }
            Page::Settings => {
                self.sync_settings_page(cx);
            }
        }
        self.focus_active(cx);
        cx.notify();
    }

    /// Whether the tabs are visible, not another page.
    pub(super) fn tabs_shown(&self) -> bool {
        self.pages.page() == Page::Board
    }

    /// Brings the tabs back when another page covers them.
    pub(super) fn show_tabs(&mut self, cx: &mut Context<Self>) {
        if !self.tabs_shown() {
            self.show_page(Page::Board, cx);
        }
    }

    /// Hides or shows the left bar.
    pub(super) fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.pages.toggle_sidebar();
        self.save_sidebar_in_order(self.pages.sidebar_visible(), cx);
        self.focus_active(cx);
        cx.notify();
    }

    /// Shows a section of the left bar.
    pub(super) fn show_section(&mut self, section: Section, cx: &mut Context<Self>) {
        match section {
            Section::Activity(kind) => self.show_activity(kind, cx),
            Section::Page(Page::Board) if self.pages.page() == Page::Board => {
                self.leave_activity_tab(cx);
            }
            Section::Page(page) => self.show_page(page, cx),
        }
    }

    /// From another page the board comes back as it was left. Chosen while an
    /// activity is shown, it goes on to the last game or start tab.
    fn leave_activity_tab(&mut self, cx: &mut Context<Self>) {
        if self.shown_activity().is_none() {
            self.focus_active(cx);
            return;
        }
        match self.last_board_tab() {
            Some(id) => self.activate_tab(id, cx),
            None => self.new_tab(cx),
        }
    }

    fn last_board_tab(&self) -> Option<TabId> {
        self.tabs
            .tabs()
            .iter()
            .rev()
            .find(|tab| !matches!(tab.content(), TabContent::Activity(_)))
            .map(|tab| tab.id())
    }

    fn shown_activity(&self) -> Option<ActivityKind> {
        match self.tabs.active_tab()?.content() {
            TabContent::Activity(kind) => Some(*kind),
            _ => None,
        }
    }

    fn current_section(&self) -> Section {
        match (self.pages.page(), self.shown_activity()) {
            (Page::Board, Some(kind)) => Section::Activity(kind),
            (page, _) => Section::Page(page),
        }
    }

    fn sidebar_entry(
        &self,
        entry: &'static SidebarEntry,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let language = Language::current(cx);
        let section = entry.section;
        let active = self.current_section() == section;
        let title = (entry.title)(language);
        let tip = SharedString::from(entry.command().label(cx));
        let id = format!("sidebar-{}", entry.slug);
        div()
            .id(id.clone())
            .debug_selector(move || id)
            .role(Role::Button)
            .aria_label(title)
            .aria_description(tip.clone())
            .aria_selected(active)
            .tab_index(0)
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(2.0))
            .w_full()
            .min_h(px(44.0))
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
            .tooltip(move |_window, cx| cx.new(|_| TextTooltip::new(tip.clone())).into())
            .on_click(cx.listener(move |workspace, _, _, cx| {
                workspace.show_section(section, cx);
            }))
            .on_key_down(cx.listener(move |workspace, event, _, cx| {
                workspace.sidebar_key(section, event, cx);
            }))
            .child(sidebar_content(entry, title, theme))
    }

    pub(super) fn sidebar_key(
        &mut self,
        section: Section,
        event: &KeyDownEvent,
        cx: &mut Context<Self>,
    ) {
        let activation = matches!(event.keystroke.key.as_str(), "enter" | "space")
            && !event.keystroke.modifiers.modified();
        if activation {
            self.show_section(section, cx);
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
            // Wide enough for the longest page name at every text size.
            .w(px(theme.text.xs * SIDEBAR_WIDTH))
            .flex_none()
            .h_full()
            .p(px(theme.spacing.xs))
            .border_r_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.background);
        for entry in &SIDEBAR {
            bar = bar.child(self.sidebar_entry(entry, theme, cx));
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

    #[test]
    fn every_page_has_one_entry_and_no_name_is_used_twice() {
        for page in Page::ALL {
            let count = SIDEBAR
                .iter()
                .filter(|entry| entry.section == Section::Page(page))
                .count();
            assert_eq!(count, 1, "{page:?}");
        }
        for (index, entry) in SIDEBAR.iter().enumerate() {
            for other in &SIDEBAR[index + 1..] {
                assert_ne!(entry.slug, other.slug);
            }
        }
    }
}
