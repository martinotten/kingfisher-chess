//! Rendering the workspace shell, toolbar, content and modal overlays.

use gpui::{
    AnyElement, AnyView, Context, Div, ExternalPaths, IntoElement, Role, Stateful, Window, div,
    prelude::*, px,
};

use super::Workspace;
use crate::apply_theme::{Button, ButtonKind, Checkbox, EmptyState, Theme, move_focus};
use crate::report_problem::{Notice, render_notice};
use crate::translate_text::{Language, tr};

const WINDOW_TITLE: &str = "Kingfisher";

impl Workspace {
    pub(super) fn render_workspace(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let root = self.render_root(cx);
        if !self.init_done {
            return root;
        }
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let board_page = self.pages.page() == super::Page::Board;
        let toolbar =
            (board_page && self.shows_game()).then(|| self.render_toolbar(language, theme, cx));
        let notice = self.render_problem(theme, cx);
        let content = self.render_content(language, cx);
        let sidebar = self
            .pages
            .sidebar_visible()
            .then(|| self.render_sidebar(theme, cx));
        let main = div()
            .id("workspace-main")
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .when(board_page, |main| main.child(self.tab_bar.clone()))
            .when_some(toolbar, |main, toolbar| main.child(toolbar))
            .children(notice)
            .child(
                div()
                    .id("workspace-content")
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    .child(content),
            );
        let root = root
            .on_drop(cx.listener(Self::handle_drop))
            .children(sidebar)
            .child(main);
        self.attach_overlays(root, cx)
    }

    /// Whether the tab holds a game or will once it is loaded. Only then is there
    /// anything to save.
    fn shows_game(&self) -> bool {
        let kind = super::describe_tab::active_kind(&self.tabs);
        self.active_game_present() || matches!(kind, super::describe_tab::ActiveKind::Pending(_))
    }

    /// The empty window. It stays empty until the last session is read, because
    /// anything opened earlier would be replaced by the restored tabs.
    fn render_root(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        div()
            .id("kingfisher")
            .debug_selector(|| "workspace".to_owned())
            .role(Role::Application)
            .aria_label(WINDOW_TITLE)
            .size_full()
            .flex()
            .flex_row()
            .relative()
            .bg(theme.palette.background)
            .text_color(theme.palette.text)
            .text_size(px(theme.text.md))
            .track_focus(&self.focus_handle)
            .capture_key_down(cx.listener(Self::on_key_capture))
            .on_action(cx.listener(Self::on_command))
            .on_action(cx.listener(Self::on_menu_key))
            .on_key_down(move_focus)
    }

    fn attach_overlays(&self, root: Stateful<Div>, cx: &Context<Self>) -> Stateful<Div> {
        let mut root = root;
        if let Some(overlay) = &self.overlay {
            root = root.child(div().absolute().inset_0().child(overlay.view()));
        }
        if self.decision_dialog.read(cx).is_visible() {
            root = root.child(
                div()
                    .absolute()
                    .inset_0()
                    .child(self.decision_dialog.clone()),
            );
        }
        root
    }

    pub(super) fn handle_drop(
        &mut self,
        paths: &ExternalPaths,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.on_drop(paths, cx);
    }

    fn render_toolbar(
        &mut self,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let open = Button::new(
            "toolbar-open",
            tr!(language, "toolbar.open"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.prompt_open_files(cx)))
        .render(cx);
        let weak = cx.weak_entity();
        let auto_save = Checkbox::new(
            "toolbar-auto-save",
            tr!(language, "toolbar.auto_save"),
            self.saving.auto_save_setting.enabled,
        )
        .on_toggle(move |next, _, app| {
            drop(weak.update(app, |view, cx| view.set_auto_save(next, cx)));
        })
        .render(cx);
        div()
            .id("workspace-toolbar")
            .debug_selector(|| "workspace-toolbar".to_owned())
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(theme.spacing.sm))
            .w_full()
            .px(px(theme.spacing.sm))
            .py(px(theme.spacing.xs))
            .border_b_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(open)
            .children(self.render_save_buttons(language, cx))
            .child(auto_save)
    }

    fn render_save_buttons(
        &self,
        language: Language,
        cx: &mut Context<Self>,
    ) -> [Stateful<Div>; 4] {
        let disabled = !self.active_game_present();
        let save = Button::new(
            "toolbar-save",
            tr!(language, "toolbar.save"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.save_active(false, cx)));
        let save_as = Button::new(
            "toolbar-save-as",
            tr!(language, "toolbar.save_as"),
            ButtonKind::Quiet,
        )
        .on_click(cx.listener(|view, _, _, cx| view.save_active(true, cx)));
        let into_file = Button::new(
            "toolbar-save-into-file",
            tr!(language, "toolbar.save_into_file"),
            ButtonKind::Quiet,
        )
        .on_click(cx.listener(|view, _, _, cx| view.ask_for_collection(cx)));
        let into_database = Button::new(
            "toolbar-save-into-database",
            tr!(language, "toolbar.save_into_database"),
            ButtonKind::Quiet,
        )
        .on_click(cx.listener(|view, _, _, cx| view.ask_for_database(cx)));
        [save, save_as, into_file, into_database].map(|button| button.disabled(disabled).render(cx))
    }

    fn render_problem(&mut self, theme: Theme, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let problem = self.problems.front()?.clone();
        let notice = render_notice(
            cx,
            Notice {
                id: "workspace-problem",
                dismiss_id: "workspace-problem-dismiss",
                problem: &problem,
            },
            cx.listener(|view, _, _, cx| view.dismiss_problem(cx)),
        );
        Some(
            div()
                .id("workspace-problem-box")
                .w_full()
                .px(px(theme.spacing.sm))
                .py(px(theme.spacing.xs))
                .bg(theme.palette.background)
                .child(notice),
        )
    }

    fn render_content(&mut self, language: Language, cx: &mut Context<Self>) -> AnyElement {
        let page: AnyView = match self.pages.page() {
            super::Page::Board => return self.render_board_page(language, cx),
            super::Page::Files => self.browse_view.clone().into(),
            super::Page::Databases => return self.databases.render(cx),
            super::Page::Accounts => self.accounts.view.clone().into(),
            super::Page::Engines => self.install_view.clone().into(),
            super::Page::Settings => self.settings.view.clone().into(),
        };
        div().size_full().child(page).into_any_element()
    }

    fn render_board_page(&self, language: Language, cx: &mut Context<Self>) -> AnyElement {
        if let Some(setup) = self.active_setup() {
            return div().size_full().child(setup.clone()).into_any_element();
        }
        if let Some((_, view)) = &self.active.view {
            let view = view.clone();
            return div().size_full().child(view).into_any_element();
        }
        let active_kind = super::describe_tab::active_kind(&self.tabs);
        if matches!(active_kind, super::describe_tab::ActiveKind::Start) {
            let page = self.start_page.clone();
            return div().size_full().child(page).into_any_element();
        }
        if let super::describe_tab::ActiveKind::Activity(tab_id) = active_kind
            && let Some(activity) = self.activities.get(&tab_id)
        {
            return div().size_full().child(activity.view()).into_any_element();
        }
        let loading = matches!(active_kind, super::describe_tab::ActiveKind::Pending(_));
        let (title, description) = if loading {
            (
                tr!(language, "tabs.loading"),
                tr!(language, "tabs.loading_hint"),
            )
        } else {
            (
                tr!(language, "tabs.empty"),
                tr!(language, "tabs.empty_hint"),
            )
        };
        let empty = EmptyState::new("workspace-empty-state", title, description).render(cx);
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(empty)
            .into_any_element()
    }
}
