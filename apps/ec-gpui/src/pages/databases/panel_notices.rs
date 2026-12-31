//! What the Database panel shows until its source is set up.

use crate::i18n::text as t;
use crate::theme;
use crate::ui::icon;
use crate::{Page, Workspace};
use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};

pub(super) fn panel_no_database_warning(cx: &mut Context<Workspace>) -> Stateful<Div> {
    div()
        .id("db-panel-no-database")
        .debug_selector(|| "db-panel-no-database".into())
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(theme::scaled_font(theme::FONT_SM)))
                .text_color(theme::text())
                .child(t("No reference database selected.")),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(4.))
                .text_size(px(theme::scaled_font(theme::FONT_SM)))
                .text_color(theme::text())
                .child(t("Please"))
                .child(
                    div()
                        .id("db-panel-add")
                        .debug_selector(|| "db-panel-add".into())
                        .role(Role::Button)
                        .aria_label(t("add a database"))
                        .tab_index(0)
                        .cursor_pointer()
                        .text_color(theme::primary_light_text())
                        .hover(|s| s.text_color(theme::text_bright()))
                        .child(t("add a database"))
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.focus.focus(window, cx);
                            view.navigate_sidebar(Page::Databases, cx);
                        })),
                )
                .child(t("first and mark it as the reference.")),
        )
}

pub(super) fn panel_auth_warning(cx: &mut Context<Workspace>) -> Stateful<Div> {
    let color = theme::warning();
    div()
        .id("db-panel-auth-warning")
        .debug_selector(|| "db-panel-auth-warning".into())
        .flex()
        .items_start()
        .gap(px(8.))
        .p(px(8.))
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .border_color(color.opacity(0.5))
        .bg(color.opacity(0.1))
        .text_size(px(theme::scaled_font(theme::FONT_XS)))
        .text_color(color)
        .child(icon("alert-triangle", 16., color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(4.))
                .child(t(
                    "Lichess Explorer now requires authentication. Add a Lichess account with OAuth in the",
                ))
                .child(
                    div()
                        .id("db-panel-auth-link")
                        .debug_selector(|| "db-panel-auth-link".into())
                        .role(Role::Link)
                        .tab_index(0)
                        .cursor_pointer()
                        .text_color(theme::primary_light_text())
                        .hover(|s| s.text_color(theme::text_bright()))
                        .child(t("Users"))
                        .on_click(cx.listener(|view, _, window, cx| {
                            view.focus.focus(window, cx);
                            view.navigate_sidebar(Page::Accounts, cx);
                        })),
                )
                .child(t("page to continue.")),
        )
}
