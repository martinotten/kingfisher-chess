use gpui::{
    AnyElement, ClickEvent, Context, Div, Role, div, list, prelude::*, px, transparent_black,
};
use kingfisher_app::browse_databases::{DatabaseEntry, ManageDatabasesState};

use crate::apply_theme::{EmptyState, Theme, surround_rows};
use crate::translate_text::{
    Language, format_bytes, format_integer, format_plain_integer, tr, tr_args,
};

use super::{ManageDatabasesEvent, ManageDatabasesView, ROW_HEIGHT};

struct EntryCells {
    title: String,
    detail: String,
    size: String,
    games: String,
    players: String,
    dates: String,
}

impl ManageDatabasesView {
    pub(super) fn render_entries(
        &mut self,
        language: Language,
        state: &ManageDatabasesState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::current(cx);
        if state.entries().is_empty() && !state.loading() {
            return div()
                .id("manage-empty-wrap")
                .debug_selector(|| "manage-empty".to_owned())
                .track_focus(&self.focus_handle)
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
        let rows = cx.processor(|view, index: usize, _, cx| view.render_entry_item(index, cx));
        let list_box = surround_rows(div())
            .id("manage-list-box")
            .debug_selector(|| "manage-list-box".to_owned())
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .track_focus(&self.focus_handle)
            .tab_index(0)
            .role(Role::List)
            .aria_label(tr!(language, "manage.list.label"))
            .focus_visible(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_key_down(cx.listener(Self::on_game_key))
            .child(list(self.list_state.clone(), rows).size_full());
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
            .child(header_row(language, theme))
            .child(list_box)
            .into_any_element()
    }

    pub(super) fn render_entry_item(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let Some(snapshot) = self.state.clone() else {
            return div().id("manage-row-missing").into_any_element();
        };
        let state = &snapshot.catalog;
        let Some(entry) = state.entries().get(index).cloned() else {
            return div().id("manage-row-missing").into_any_element();
        };
        let selected = state
            .selected()
            .is_some_and(|selected| selected == entry.path.as_path());
        let cells = entry_cells(language, &entry);
        let aria = spoken_row(language, &entry, &cells);
        let path = entry.path.clone();
        let path_for_open = path.clone();
        let usable = entry.is_usable();
        let debug_id = format!("manage-row-{index}");
        entry_row_box(EntryRowSpec {
            debug_id,
            aria,
            selected,
            usable,
            theme,
        })
        .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
            view.selected_index = Some(index);
            view.emit(ManageDatabasesEvent::Select(path.clone()), cx);
            if event.click_count() >= 2 && usable {
                view.emit(
                    ManageDatabasesEvent::OpenDatabase(path_for_open.clone()),
                    cx,
                );
            }
        }))
        .children(
            row_cells(language, theme, &entry, cells)
                .into_iter()
                .enumerate()
                .map(|(cell_index, cell)| {
                    let debug_id = format!("manage-cell-{index}-{cell_index}");
                    cell.debug_selector(move || debug_id)
                }),
        )
        .into_any_element()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Align {
    Text,
    Numeric,
}

fn cell_box(width: f32, align: Align) -> Div {
    let cell = if width > 0.0 {
        div().w(px(width)).flex_none()
    } else {
        div().flex_1().min_w_0()
    };
    match align {
        Align::Text => cell.truncate(),
        Align::Numeric => cell.flex().justify_end(),
    }
}

fn header_columns(language: Language) -> [(&'static str, String, f32, Align); 5] {
    [
        (
            "database",
            tr!(language, "manage.column.database").to_owned(),
            0.0,
            Align::Text,
        ),
        (
            "size",
            tr!(language, "manage.column.size").to_owned(),
            88.0,
            Align::Numeric,
        ),
        (
            "games",
            tr!(language, "manage.column.games").to_owned(),
            88.0,
            Align::Numeric,
        ),
        (
            "players",
            tr!(language, "manage.column.players").to_owned(),
            88.0,
            Align::Numeric,
        ),
        (
            "dates",
            tr!(language, "manage.column.dates").to_owned(),
            96.0,
            Align::Numeric,
        ),
    ]
}

fn header_row(language: Language, theme: Theme) -> gpui::Stateful<gpui::Div> {
    let mut row = div()
        .id("manage-list-header")
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.sm))
        .w_full()
        .min_w_0()
        .px(px(theme.spacing.sm))
        .border_1()
        .border_color(transparent_black())
        .text_size(px(theme.text.xs))
        .text_color(theme.palette.muted_text);
    for (column, label, width, align) in header_columns(language) {
        let debug_id = format!("manage-head-{column}");
        row = row.child(
            cell_box(theme.grow(width), align)
                .debug_selector(move || debug_id)
                .child(label),
        );
    }
    row
}

fn spoken_row(language: Language, entry: &DatabaseEntry, cells: &EntryCells) -> String {
    if is_reading(entry) {
        let title = cells.title.clone();
        return tr_args!(language, "manage.row.loading", "title" => title);
    }
    tr_args!(
        language, "manage.row.aria",
        "title" => cells.title.clone(), "games" => cells.games.clone(),
        "players" => cells.players.clone(), "size" => cells.size.clone()
    )
}

/// What the file holds is not known yet.
fn is_reading(entry: &DatabaseEntry) -> bool {
    entry.info.is_none() && entry.problem.is_none()
}

fn entry_cells(language: Language, entry: &DatabaseEntry) -> EntryCells {
    let title = entry.title();
    // The folder is shown once above the list.
    let file = entry.path.file_name().unwrap_or_default();
    let file = file.to_string_lossy();
    let description = entry
        .info
        .as_ref()
        .map_or("", |info| info.description.trim());
    let detail = if description.is_empty() {
        file.into_owned()
    } else {
        format!("{description} · {file}")
    };
    let size = format_bytes(language, entry.bytes);
    match &entry.info {
        Some(info) => EntryCells {
            title,
            detail,
            size,
            games: format_integer(language, info.games.min(i64::MAX as u64) as i64),
            players: format_integer(language, info.players.min(i64::MAX as u64) as i64),
            dates: date_text(language, info.first_year, info.last_year),
        },
        None => EntryCells {
            title,
            detail,
            size,
            games: if is_reading(entry) { "…" } else { "—" }.to_owned(),
            players: String::new(),
            dates: String::new(),
        },
    }
}

pub(super) fn date_text(language: Language, first: Option<u16>, last: Option<u16>) -> String {
    match (first, last) {
        (Some(first), Some(last)) if first == last => format_plain_integer(i64::from(first)),
        (Some(first), Some(last)) => format!(
            "{}–{}",
            format_plain_integer(i64::from(first)),
            format_plain_integer(i64::from(last))
        ),
        (Some(year), None) | (None, Some(year)) => format_plain_integer(i64::from(year)),
        (None, None) => tr!(language, "explore.unknown").to_owned(),
    }
}

struct EntryRowSpec {
    debug_id: String,
    aria: String,
    selected: bool,
    usable: bool,
    theme: Theme,
}

fn entry_row_box(spec: EntryRowSpec) -> gpui::Stateful<gpui::Div> {
    let theme = spec.theme;
    div()
        .id(spec.debug_id.clone())
        .debug_selector(move || spec.debug_id)
        .role(Role::ListItem)
        .aria_label(spec.aria)
        .aria_selected(spec.selected)
        .flex()
        .flex_row()
        .items_center()
        .gap(px(theme.spacing.sm))
        .w_full()
        .h(px(theme.grow(ROW_HEIGHT)))
        .px(px(theme.spacing.sm))
        .rounded(px(theme.radius.xs))
        .border_1()
        .border_color(if spec.selected {
            theme.palette.accent
        } else {
            theme.palette.panel
        })
        .bg(if spec.selected {
            theme.palette.panel_hover
        } else {
            theme.palette.panel
        })
        .text_size(px(theme.text.sm))
        .text_color(if spec.usable {
            theme.palette.text
        } else {
            theme.palette.muted_text
        })
        .cursor_pointer()
        .hover(move |style| style.bg(theme.palette.panel_hover))
}

fn row_cells(
    language: Language,
    theme: Theme,
    entry: &DatabaseEntry,
    cells: EntryCells,
) -> Vec<Div> {
    let detail = if let Some(error) = &entry.problem {
        let problem = super::translate_errors::error_problem(language, error);
        format!("{} {}", problem.message, problem.action)
    } else {
        cells.detail.clone()
    };
    let detail_color = if entry.problem.is_some() {
        theme.palette.danger
    } else {
        theme.palette.muted_text
    };
    vec![
        div()
            .flex()
            .flex_col()
            .gap(px(1.0))
            .flex_1()
            .min_w_0()
            .child(div().truncate().child(cells.title))
            .child(
                div()
                    .truncate()
                    .text_size(px(theme.text.xs))
                    .text_color(detail_color)
                    .child(detail),
            ),
        cell_box(theme.grow(88.0), Align::Numeric).child(cells.size),
        cell_box(theme.grow(88.0), Align::Numeric).child(cells.games),
        cell_box(theme.grow(88.0), Align::Numeric).child(cells.players),
        cell_box(theme.grow(96.0), Align::Numeric).child(cells.dates),
    ]
}
