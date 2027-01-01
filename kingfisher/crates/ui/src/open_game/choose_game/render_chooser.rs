//! Rendering and filtering presentation of the game chooser.

use gpui::{
    AnyElement, Context, Div, IntoElement, ListSizingBehavior, Render, Role, Stateful, Window, div,
    list, prelude::*, px,
};

use super::{ChooserEvent, GameChooserView, ROW_HEIGHT};
use crate::apply_theme::{Button, ButtonKind, Theme, dialog_backdrop};
use crate::translate_text::{Language, tr};

struct RowItem<'a> {
    original: usize,
    row: &'a super::ChooserRow,
    selected: bool,
}

struct GroupItem<'a> {
    position: usize,
    row: &'a super::ChooserRow,
}

/// The facts the file states, without gaps for the ones it leaves out.
fn known_facts<const N: usize>(facts: [&str; N]) -> String {
    let known: Vec<&str> = facts.into_iter().filter(|fact| !fact.is_empty()).collect();
    known.join(" · ")
}

fn row_contents(row: &super::ChooserRow, theme: Theme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(theme.spacing.sm))
        .flex_1()
        .min_w_0()
        .child(div().flex_1().min_w_0().truncate().child(row.label.clone()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_right()
                .text_color(theme.palette.muted_text)
                .child(row.event.clone()),
        )
        .child(
            div()
                .flex_none()
                .child(known_facts([&row.date, &row.result])),
        )
}

impl GameChooserView {
    pub(super) fn render_row(
        &mut self,
        position: usize,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Some(&original) = self.visible.get(position) else {
            return div().id("chooser-row-missing");
        };
        let Some(row) = self.rows.get(original).cloned() else {
            return div().id("chooser-row-missing");
        };
        let selected = self.selected.contains(&original);
        let item = RowItem {
            original,
            row: &row,
            selected,
        };
        let row_element = self.render_row_item(&item, theme, cx);
        let show_header = position == 0
            || self
                .visible
                .get(position.saturating_sub(1))
                .and_then(|index| self.rows.get(*index))
                .is_none_or(|previous| previous.file_path != row.file_path);
        if !show_header {
            return row_element;
        }
        let group = GroupItem {
            position,
            row: &row,
        };
        let header = self.render_group_header(&group, theme, cx);
        div()
            .id(gpui::SharedString::from(format!(
                "chooser-group-row-{position}"
            )))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(header)
            .child(row_element)
    }

    fn render_row_item(
        &self,
        item: &RowItem<'_>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let RowItem {
            original,
            row,
            selected,
        } = *item;
        let debug_id = format!("chooser-row-{original}");
        let aria = known_facts([&row.label, &row.event, &row.date, &row.result]);
        div()
            .id(gpui::SharedString::from(debug_id.clone()))
            .debug_selector(move || debug_id)
            .role(Role::ListItem)
            .aria_label(aria)
            .aria_selected(selected)
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.md))
            .w_full()
            .h(px(theme.grow(ROW_HEIGHT)))
            .px(px(theme.spacing.sm))
            .rounded(px(theme.radius.xs))
            .border_1()
            .border_color(if selected {
                theme.palette.accent
            } else {
                theme.palette.panel
            })
            .bg(if selected {
                theme.palette.panel_hover
            } else {
                theme.palette.panel
            })
            .text_color(theme.palette.text)
            .text_size(px(theme.text.sm))
            .cursor_pointer()
            .on_click(cx.listener(move |view, event, _, cx| {
                view.click_row(original, event, cx);
            }))
            .child(row_contents(row, theme))
    }

    fn render_group_header(
        &self,
        item: &GroupItem<'_>,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let GroupItem { position, row } = *item;
        let path = row.file_path.clone();
        let header_id = format!("chooser-group-{position}");
        div()
            .id(gpui::SharedString::from(header_id.clone()))
            .debug_selector(move || header_id)
            .role(Role::Heading)
            .aria_label(row.file_name.clone())
            .aria_description(path.clone())
            .on_hover(cx.listener(move |view, hovered: &bool, _, cx| {
                if *hovered {
                    view.hovered = Some(path.clone());
                } else if view.hovered.as_deref() == Some(path.as_str()) {
                    view.hovered = None;
                }
                cx.notify();
            }))
            .flex()
            .items_center()
            .h(px(theme.grow(24.0)))
            .text_size(px(theme.text.xs))
            .text_color(theme.palette.muted_text)
            .child(row.file_name.clone())
    }

    fn render_list(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let rows = cx.processor(|view, index: usize, _, cx| {
            view.render_row(index, Theme::current(cx), cx)
                .into_any_element()
        });
        list(self.list_state.clone(), rows)
            .with_sizing_behavior(ListSizingBehavior::Infer)
            .size_full()
            .into_any_element()
    }
}

impl GameChooserView {
    fn render_header(&self, language: Language, theme: Theme) -> Stateful<Div> {
        div()
            .id("chooser-heading")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .child(
                div()
                    .text_size(px(theme.text.lg))
                    .text_color(theme.palette.text)
                    .child(tr!(language, "choose.title")),
            )
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "choose.description")),
            )
    }

    fn render_tooltip(&self, theme: Theme) -> Option<Stateful<Div>> {
        let path = self.hovered.clone()?;
        Some(
            div()
                .id("chooser-path-tooltip")
                .debug_selector(|| "chooser-path-tooltip".to_owned())
                .role(Role::Tooltip)
                .aria_label(path.clone())
                .absolute()
                .top(px(theme.spacing.xl))
                .left(px(theme.spacing.lg))
                .px(px(theme.spacing.sm))
                .py(px(theme.spacing.xs))
                .rounded(px(theme.radius.sm))
                .border_1()
                .border_color(theme.palette.border)
                .bg(theme.palette.panel)
                .text_size(px(theme.text.xs))
                .child(path),
        )
    }

    fn render_footer(
        &self,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let open = Button::new(
            "chooser-open",
            tr!(language, "choose.open"),
            ButtonKind::Primary,
        )
        .disabled(self.visible.is_empty())
        .on_click(cx.listener(|view, _, _, cx| view.open_selected(cx)))
        .render(cx);
        let cancel = Button::new(
            "chooser-cancel",
            tr!(language, "common.cancel"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.emit(ChooserEvent::Cancel, cx)))
        .render(cx);
        div()
            .id("chooser-footer")
            .flex()
            .justify_end()
            .gap(px(theme.spacing.sm))
            .child(cancel)
            .child(open)
    }

    fn render_panel(&mut self, theme: Theme, cx: &mut Context<Self>) -> Stateful<Div> {
        let language = Language::current(cx);
        let list = self.render_list(cx);
        let footer = self.render_footer(language, theme, cx);
        let tooltip = self.render_tooltip(theme);
        div()
            .id("game-chooser")
            .debug_selector(|| "game-chooser".to_owned())
            .role(Role::Dialog)
            .aria_label(tr!(language, "choose.title"))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .relative()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.md))
            .w(px(640.0))
            .max_w_full()
            .max_h(px(540.0))
            .p(px(theme.spacing.lg))
            .rounded(px(theme.radius.md))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.panel)
            .shadow_lg()
            .child(self.render_header(language, theme))
            .child(self.filter.clone())
            .child(
                div()
                    .debug_selector(|| "chooser-list".to_owned())
                    .h(px(280.0))
                    .min_h_0()
                    .min_w_0()
                    .child(list),
            )
            .child(footer)
            .children(tooltip)
    }
}

impl Render for GameChooserView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let panel = self.render_panel(theme, cx);
        dialog_backdrop("game-chooser-overlay", cx).child(panel)
    }
}
