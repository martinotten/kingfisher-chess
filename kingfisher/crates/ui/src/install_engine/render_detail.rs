//! Detail panel of the selected engine: name, missing program and options.

use gpui::{Context, Stateful, div, prelude::*, px};

use super::view_state::EnginePaint;
use super::{EngineRow, InstallEngineView};
use crate::apply_theme::{Button, ButtonKind, EmptyState};
use crate::translate_text::{tr, tr_args};

impl InstallEngineView {
    fn render_detail_header(
        &self,
        row: &EngineRow,
        paint: EnginePaint,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let theme = paint.theme;
        let id = row.engine.id().clone();
        let path = row.engine.binary().path.display().to_string();
        div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(theme.spacing.sm))
                    .w_full()
                    .min_w_0()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(theme.text.md))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(row.engine.name().to_owned()),
                    )
                    .child(
                        Button::new(
                            "engine-remove",
                            tr!(paint.language, "engines.remove"),
                            ButtonKind::DangerQuiet,
                        )
                        .on_click(cx.listener(move |view, _, window, cx| {
                            view.open_remove(id.clone(), window, cx);
                        }))
                        .render(cx),
                    ),
            )
            .child(
                div()
                    .id("engine-path")
                    .debug_selector(|| "engine-path".to_owned())
                    .w_full()
                    .min_w_0()
                    .truncate()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(path),
            )
    }

    fn render_missing(row: &EngineRow, paint: EnginePaint) -> Stateful<gpui::Div> {
        let theme = paint.theme;
        let path = row.engine.binary().path.display().to_string();
        let message = tr_args!(
            paint.language,
            "engines.missing.message",
            "path" => path
        );
        div()
            .id("engine-missing")
            .debug_selector(|| "engine-missing".to_owned())
            .role(gpui::Role::Alert)
            .aria_label(message.clone())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .p(px(theme.spacing.sm))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.danger)
            .bg(theme.palette.danger_surface)
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.danger)
                    .child(message),
            )
            .child(
                div()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.text)
                    .child(tr!(paint.language, "engines.missing.action")),
            )
    }

    fn render_name_field(&self, paint: EnginePaint) -> Stateful<gpui::Div> {
        let theme = paint.theme;
        div()
            .id("engine-name-field")
            .debug_selector(|| "engine-name-field".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.text)
                    .child(tr!(paint.language, "engines.name.label")),
            )
            .child(self.name_input.clone())
    }

    fn render_detail_empty(
        &self,
        paint: EnginePaint,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        div()
            .id("engine-detail-empty")
            .debug_selector(|| "engine-detail-empty".to_owned())
            .child(
                EmptyState::new(
                    "engine-detail-empty",
                    tr!(paint.language, "engines.select.title"),
                    tr!(paint.language, "engines.select.description"),
                )
                .render(cx),
            )
    }

    pub(super) fn render_detail(
        &self,
        paint: EnginePaint,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = paint.theme;
        let mut detail = div()
            .id("engine-detail")
            .debug_selector(|| "engine-detail".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
            .w_full()
            .min_w_0();
        let Some(row) = self.selected_engine() else {
            return detail.child(self.render_detail_empty(paint, cx));
        };
        detail = detail.child(self.render_detail_header(row, paint, cx));
        if row.missing {
            detail = detail.child(Self::render_missing(row, paint));
        }
        detail
            .child(self.render_name_field(paint))
            .child(self.render_options(row, paint, cx))
    }
}
