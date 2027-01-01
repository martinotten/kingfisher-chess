//! The title of the editor and what applying will do to an open game.

use gpui::{Context, Div, FontWeight, Role, Stateful, div, prelude::*, px};
use kingfisher_app::set_up_position::SetupSnapshot;

use super::SetupPositionView;
use super::compute_layout::SetupLayout;
use crate::apply_theme::Theme;
use crate::translate_text::{Language, tr};

impl SetupPositionView {
    pub(super) fn render_header(
        &self,
        snapshot: &SetupSnapshot,
        layout: SetupLayout,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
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
            .pb(px(theme.spacing.sm))
            .w_full()
            .child(
                div()
                    .id("setup-title")
                    .debug_selector(|| "setup-title".to_owned())
                    .role(Role::Heading)
                    .aria_level(2)
                    .text_size(px(theme.text.lg))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme.palette.text)
                    .child(title),
            );
        if snapshot.mode.is_edit() {
            header = header.child(
                div()
                    .id("setup-in-place-banner")
                    .debug_selector(|| "setup-in-place-banner".to_owned())
                    .role(Role::Status)
                    .aria_label(tr!(language, "setup.edit.banner"))
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "setup.edit.banner")),
            );
        }
        header
    }
}
