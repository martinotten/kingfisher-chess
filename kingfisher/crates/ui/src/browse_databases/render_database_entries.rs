use gpui::{AnyElement, ClickEvent, Context, Role, div, list, prelude::*, px};
use kingfisher_app::browse_databases::ManageDatabasesState;

use crate::apply_theme::{EmptyState, Theme};
use crate::translate_text::{Language, format_integer, tr, tr_args};

use super::format_database_labels::format_bytes;
use super::{ManageDatabasesEvent, ManageDatabasesView, ROW_HEIGHT};

impl ManageDatabasesView {
    pub(super) fn render_entries(
        &mut self,
        language: Language,
        state: &ManageDatabasesState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::current(cx);
        let header = div()
            .id("manage-list-header")
            .flex()
            .flex_row()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .px(px(theme.spacing.sm))
            .text_size(px(theme.text.xs))
            .text_color(theme.palette.muted_text)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(tr!(language, "manage.column.database")),
            )
            .child(
                div()
                    .w(px(88.0))
                    .flex_none()
                    .child(tr!(language, "manage.column.size")),
            )
            .child(
                div()
                    .w(px(88.0))
                    .flex_none()
                    .child(tr!(language, "manage.column.games")),
            )
            .child(
                div()
                    .w(px(88.0))
                    .flex_none()
                    .child(tr!(language, "manage.column.players")),
            )
            .child(
                div()
                    .w(px(96.0))
                    .flex_none()
                    .child(tr!(language, "manage.column.dates")),
            );
        let rows = cx.processor(|view, index: usize, _, cx| view.render_entry_item(index, cx));
        let list_box = div()
            .id("manage-list-box")
            .debug_selector(|| "manage-list-box".to_owned())
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .track_focus(&self.focus_handle)
            .tab_index(0)
            .role(Role::List)
            .aria_label(tr!(language, "manage.list.label"))
            .focus(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_key_down(cx.listener(Self::on_game_key))
            .child(list(self.list_state.clone(), rows).size_full());
        if state.entries().is_empty() && !state.loading() {
            return div()
                .id("manage-empty-wrap")
                .debug_selector(|| "manage-empty".to_owned())
                .child(
                    EmptyState::new(
                        "manage-empty",
                        tr!(language, "manage.empty.title"),
                        tr!(language, "manage.empty.description"),
                    )
                    .render(cx),
                )
                .into_any_element();
        }
        div()
            .id("manage-list")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .flex_1()
            .min_h_0()
            .w_full()
            .when(state.is_stale() && !state.entries().is_empty(), |list| {
                list.opacity(0.7)
            })
            .child(header)
            .child(list_box)
            .into_any_element()
    }

    pub(super) fn render_entry_item(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let Some(state) = self.state.clone() else {
            return div().id("manage-row-missing").into_any_element();
        };
        let Some(entry) = state.entries().get(index).cloned() else {
            return div().id("manage-row-missing").into_any_element();
        };
        let selected = state
            .selected()
            .is_some_and(|selected| selected == entry.path.as_path());
        let title = if entry.title.trim().is_empty() {
            entry
                .path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            entry.title.clone()
        };
        let path_text = entry.path.to_string_lossy().to_string();
        let date_text = match (entry.first_year, entry.last_year) {
            (Some(first), Some(last)) if first == last => {
                format_integer(language, i64::from(first))
            }
            (Some(first), Some(last)) => format!(
                "{}–{}",
                format_integer(language, i64::from(first)),
                format_integer(language, i64::from(last))
            ),
            (Some(first), None) | (None, Some(first)) => format_integer(language, i64::from(first)),
            (None, None) => tr!(language, "explore.unknown").to_owned(),
        };
        let aria = tr_args!(
            language,
            "manage.row.aria",
            "title" => title,
            "games" => format_integer(language, entry.games.min(i64::MAX as u64) as i64),
            "players" => format_integer(language, entry.players.min(i64::MAX as u64) as i64),
            "size" => format_bytes(language, entry.bytes)
        );
        let path = entry.path.clone();
        let path_for_open = path.clone();
        let debug_id = format!("manage-row-{index}");
        div()
            .id(debug_id.clone())
            .debug_selector(move || debug_id)
            .role(Role::ListItem)
            .aria_label(aria)
            .aria_selected(selected)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(theme.spacing.sm))
            .w_full()
            .h(px(ROW_HEIGHT))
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
            .text_size(px(theme.text.sm))
            .text_color(theme.palette.text)
            .cursor_pointer()
            .hover(move |style| style.bg(theme.palette.panel_hover))
            .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                view.selected_index = Some(index);
                view.emit(ManageDatabasesEvent::Select(path.clone()), cx);
                if event.click_count() >= 2 {
                    view.emit(
                        ManageDatabasesEvent::OpenDatabase(path_for_open.clone()),
                        cx,
                    );
                }
            }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(1.0))
                    .flex_1()
                    .min_w_0()
                    .child(div().truncate().child(title))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(theme.text.xs))
                            .text_color(theme.palette.muted_text)
                            .child(path_text),
                    ),
            )
            .child(
                div()
                    .w(px(88.0))
                    .flex_none()
                    .child(format_bytes(language, entry.bytes)),
            )
            .child(div().w(px(88.0)).flex_none().child(format_integer(
                language,
                entry.games.min(i64::MAX as u64) as i64,
            )))
            .child(div().w(px(88.0)).flex_none().child(format_integer(
                language,
                entry.players.min(i64::MAX as u64) as i64,
            )))
            .child(div().w(px(96.0)).flex_none().child(date_text))
            .into_any_element()
    }
}
