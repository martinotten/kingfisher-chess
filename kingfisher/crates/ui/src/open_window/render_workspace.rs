//! Rendering the workspace shell, toolbar, content and modal overlays.

use gpui::{
    AnyElement, Context, Div, ExternalPaths, IntoElement, Role, Stateful, Window, div, prelude::*,
    px,
};

use super::Workspace;
use crate::apply_theme::{Button, ButtonKind, Checkbox, EmptyState, Theme};
use crate::report_problem::{Notice, render_notice};
use crate::translate_text::{Language, tr};

const WINDOW_TITLE: &str = "Kingfisher";

impl Workspace {
    pub(super) fn render_workspace(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let toolbar = self.render_toolbar(language, theme, cx);
        let notice = self.render_problem(theme, cx);
        let content = self.render_content(language, cx);
        let mut root = div()
            .id("kingfisher")
            .debug_selector(|| "workspace".to_owned())
            .role(Role::Application)
            .aria_label(WINDOW_TITLE)
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .bg(theme.palette.background)
            .text_color(theme.palette.text)
            .track_focus(&self.focus_handle)
            .capture_key_down(cx.listener(Self::on_key_capture))
            .on_drop(cx.listener(Self::handle_drop))
            .child(self.tab_bar.clone())
            .child(toolbar)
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
        if let Some(chooser) = &self.chooser {
            root = root.child(div().absolute().inset_0().child(chooser.view.clone()));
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
        let has_game = self.active_game_present();
        let open = Button::new(
            "toolbar-open",
            tr!(language, "toolbar.open"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.prompt_open_files(cx)))
        .render(cx);
        let save = Button::new(
            "toolbar-save",
            tr!(language, "toolbar.save"),
            ButtonKind::Secondary,
        )
        .disabled(!has_game)
        .on_click(cx.listener(|view, _, _, cx| view.save_active(false, cx)))
        .render(cx);
        let save_as = Button::new(
            "toolbar-save-as",
            tr!(language, "toolbar.save_as"),
            ButtonKind::Quiet,
        )
        .disabled(!has_game)
        .on_click(cx.listener(|view, _, _, cx| view.save_active(true, cx)))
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
            .items_center()
            .gap(px(theme.spacing.sm))
            .w_full()
            .px(px(theme.spacing.sm))
            .py(px(theme.spacing.xs))
            .border_b_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .child(open)
            .child(save)
            .child(save_as)
            .child(auto_save)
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
        if let Some((_, view)) = &self.active.view {
            let view = view.clone();
            return div().size_full().child(view).into_any_element();
        }
        if self.tabs.active_tab().is_some_and(|tab| {
            matches!(
                tab.content(),
                kingfisher_app::arrange_tabs::TabContent::Start
            )
        }) {
            let page = self.start_page.clone();
            return div().size_full().child(page).into_any_element();
        }
        let loading = self.tabs.active_tab().is_some_and(|tab| tab.is_pending());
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
