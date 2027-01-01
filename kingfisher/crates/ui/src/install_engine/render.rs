//! Page layout and installed-engine list of the Engines page.

use gpui::{Context, Stateful, div, prelude::*, px};

use super::view_state::EnginePaint;
use super::{EngineRow, InstallEngineEvent, InstallEngineView};
use crate::apply_theme::{Button, ButtonKind, EmptyState, Theme};
use crate::translate_text::{tr, tr_args};

fn engine_aria(paint: EnginePaint, row: &EngineRow) -> String {
    let name = row.engine.name().to_owned();
    let path = row.engine.binary().path.display().to_string();
    if row.missing {
        tr_args!(
            paint.language,
            "engines.row.missing",
            "name" => name,
            "path" => path
        )
    } else {
        tr_args!(
            paint.language,
            "engines.row.label",
            "name" => name,
            "path" => path
        )
    }
}

fn row_secondary_colour(theme: Theme, selected: bool) -> gpui::Rgba {
    if selected {
        theme.palette.selection_text
    } else {
        theme.palette.muted_text
    }
}

fn row_missing_colour(theme: Theme, selected: bool) -> gpui::Rgba {
    if selected {
        theme.palette.selection_text
    } else {
        theme.palette.danger
    }
}

fn row_shell(
    view: &InstallEngineView,
    row: &EngineRow,
    paint: EnginePaint,
    cx: &mut Context<InstallEngineView>,
) -> Stateful<gpui::Div> {
    let theme = paint.theme;
    let id = row.engine.id().clone();
    let selected = view.selected.as_ref() == Some(&id);
    let debug_id = format!("engine-row-{}", id.as_str());
    div()
        .id(debug_id.clone())
        .debug_selector(move || debug_id)
        .role(gpui::Role::ListItem)
        .aria_label(engine_aria(paint, row))
        .aria_selected(selected)
        .tab_index(0)
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .p(px(theme.spacing.sm))
        .rounded(px(theme.radius.sm))
        .border_1()
        .border_color(if selected {
            theme.palette.accent
        } else {
            theme.palette.border
        })
        .bg(if selected {
            theme.palette.selection
        } else {
            theme.palette.panel
        })
        .text_color(if selected {
            theme.palette.selection_text
        } else {
            theme.palette.text
        })
        .cursor_pointer()
        .focus_visible(move |style| crate::apply_theme::apply_focus(style, &theme))
        .hover(crate::apply_theme::hover_choice(theme, selected))
        .on_click(cx.listener(move |view, _, _, cx| {
            view.select_engine(id.clone(), cx);
        }))
}

fn render_engine_row(
    view: &InstallEngineView,
    row: &EngineRow,
    paint: EnginePaint,
    cx: &mut Context<InstallEngineView>,
) -> Stateful<gpui::Div> {
    let theme = paint.theme;
    let selected = view.selected.as_ref() == Some(row.engine.id());
    let name = row.engine.name().to_owned();
    let path = row.engine.binary().path.display().to_string();
    let mut element = row_shell(view, row, paint, cx)
        .child(
            div()
                .w_full()
                .min_w_0()
                .truncate()
                .text_size(px(theme.text.sm))
                .child(name),
        )
        .child(
            div()
                .w_full()
                .min_w_0()
                .truncate()
                .text_size(px(theme.text.xs))
                .text_color(row_secondary_colour(theme, selected))
                .child(path),
        );
    if row.missing {
        element = element.child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(row_missing_colour(theme, selected))
                .child(tr!(paint.language, "engines.missing.badge")),
        );
    }
    element
}

impl InstallEngineView {
    fn render_header(&self, paint: EnginePaint, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let theme = paint.theme;
        let add = Button::new(
            "engine-add",
            tr!(paint.language, "engines.add"),
            ButtonKind::Primary,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.emit(InstallEngineEvent::AddFromFile, cx);
        }))
        .render(cx);
        let refresh = Button::new(
            "engine-refresh",
            tr!(paint.language, "engines.refresh"),
            ButtonKind::Quiet,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.emit(InstallEngineEvent::Refresh, cx);
        }))
        .render(cx);
        div()
            .id("engines-header")
            .debug_selector(|| "engines-header".to_owned())
            .flex()
            .items_center()
            .gap(px(theme.spacing.sm))
            .w_full()
            .child(
                div()
                    .flex_1()
                    .text_size(px(theme.text.lg))
                    .text_color(theme.palette.text)
                    .child(tr!(paint.language, "engines.title")),
            )
            .child(refresh)
            .child(add)
    }

    fn render_list(&self, paint: EnginePaint, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let theme = paint.theme;
        let mut list = div()
            .id("engines-list")
            .debug_selector(|| "engines-list".to_owned())
            .role(gpui::Role::List)
            .aria_label(tr!(paint.language, "engines.list.label"))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w(px(theme.grow(250.0)))
            .flex_none()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(theme.spacing.sm))
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.background);
        if self.state.engines.is_empty() {
            return list.child(
                div()
                    .id("engines-empty")
                    .debug_selector(|| "engines-empty".to_owned())
                    .child(
                        EmptyState::new(
                            "engines-empty",
                            tr!(paint.language, "engines.empty.title"),
                            tr!(paint.language, "engines.empty.description"),
                        )
                        .render(cx),
                    ),
            );
        }
        for row in &self.state.engines {
            list = list.child(render_engine_row(self, row, paint, cx));
        }
        list
    }

    fn render_failure(&self, paint: EnginePaint) -> Option<Stateful<gpui::Div>> {
        let problem = self.state.failure.as_ref()?;
        let theme = paint.theme;
        Some(
            div()
                .id("engine-failure")
                .debug_selector(|| "engine-failure".to_owned())
                .role(gpui::Role::Alert)
                .aria_label(format!("{} {}", problem.message, problem.action))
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
                        .child(problem.message.clone()),
                )
                .child(
                    div()
                        .text_size(px(theme.text.xs))
                        .text_color(theme.palette.text)
                        .child(problem.action),
                ),
        )
    }
    fn render_right(&self, paint: EnginePaint, cx: &mut Context<Self>) -> Stateful<gpui::Div> {
        let theme = paint.theme;
        let mut right = div()
            .id("engine-right")
            .debug_selector(|| "engine-right".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .p(px(theme.spacing.sm))
            .child(self.render_detail(paint, cx))
            .child(self.render_catalogue(paint, cx));
        if let Some(notice) = &self.state.notice {
            right = right.child(
                div()
                    .id("engine-notice")
                    .debug_selector(|| "engine-notice".to_owned())
                    .role(gpui::Role::Status)
                    .aria_label(notice.clone())
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(notice.clone()),
            );
        }
        right
    }

    pub(super) fn render_page(&mut self, paint: EnginePaint, cx: &mut Context<Self>) -> gpui::Div {
        let theme = paint.theme;
        let header = self.render_header(paint, cx);
        let failure = self.render_failure(paint);
        let list = self.render_list(paint, cx);
        let right = self.render_right(paint, cx);
        let page = div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .size_full()
            .p(px(theme.spacing.lg))
            .bg(theme.palette.background)
            .text_color(theme.palette.text)
            .child(header)
            .children(failure);
        page.child(
            div()
                .flex()
                .gap(px(theme.spacing.md))
                .flex_1()
                .min_h_0()
                .w_full()
                .child(list)
                .child(right),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply_theme::{Accent, Theme, ThemeMode, ThemeSettings, contrast_ratio};

    #[test]
    fn selected_engine_row_secondary_text_meets_contrast() {
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            let theme = Theme::from_settings(
                ThemeSettings {
                    mode,
                    accent: Accent::Blue,
                    base_font_size: 14.0,
                    ..Default::default()
                },
                false,
            );
            assert_eq!(
                row_secondary_colour(theme, true),
                theme.palette.selection_text
            );
            assert!(
                contrast_ratio(row_secondary_colour(theme, true), theme.palette.selection) >= 4.5
            );
            assert!(
                contrast_ratio(row_missing_colour(theme, true), theme.palette.selection) >= 4.5
            );
            assert_eq!(row_secondary_colour(theme, false), theme.palette.muted_text);
            assert_eq!(row_missing_colour(theme, false), theme.palette.danger);
        }
    }
}
