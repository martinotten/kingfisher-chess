//! Row rendering and file-kind labels for the virtualised file tree.

use gpui::{Context, Stateful, div, prelude::*, px};
use kingfisher_app::browse_files::{EntryStatus, FileKind};

use super::{BrowseFilesView, ViewPaint, VisibleRow};
use crate::translate_text::{DateParts, Language, format_date, tr, tr_args};

pub(super) fn kind_label(language: Language, kind: FileKind) -> &'static str {
    match kind {
        FileKind::Folder => tr!(language, "files.kind.folder"),
        FileKind::Game => tr!(language, "files.kind.game"),
        FileKind::Repertoire => tr!(language, "files.kind.repertoire"),
        FileKind::Tournament => tr!(language, "files.kind.tournament"),
        FileKind::Puzzle => tr!(language, "files.kind.puzzle"),
        FileKind::Other => tr!(language, "files.kind.other"),
    }
}

fn kind_icon(kind: FileKind, expanded: bool) -> &'static str {
    match kind {
        FileKind::Folder if expanded => "▾",
        FileKind::Folder => "▸",
        FileKind::Game => "♟",
        FileKind::Repertoire => "♜",
        FileKind::Tournament => "♞",
        FileKind::Puzzle => "◆",
        FileKind::Other => "·",
    }
}

fn date_text(language: Language, row: &VisibleRow) -> String {
    row.modified
        .and_then(|time| DateParts::new(time.year(), time.month(), time.day()).ok())
        .map_or_else(
            || tr!(language, "files.row.no_date").to_owned(),
            |date| format_date(language, date),
        )
}

fn count_text(language: Language, count: u64) -> String {
    if count == 1 {
        tr_args!(language, "files.row.games.one", "count" => count.to_string())
    } else {
        tr_args!(language, "files.row.games", "count" => count.to_string())
    }
}

fn row_aria(language: Language, row: &VisibleRow) -> String {
    let base = tr_args!(
        language,
        "files.row.label",
        "name" => row.name.clone(),
        "kind" => kind_label(language, row.kind),
        "date" => date_text(language, row)
    );
    match (row.status, row.game_count) {
        (EntryStatus::Unreadable, _) => {
            tr_args!(language, "files.row.unreadable", "name" => base)
        }
        (_, Some(count)) => tr_args!(
            language,
            "files.row.count",
            "name" => base,
            "games" => count_text(language, count)
        ),
        _ => base,
    }
}

fn row_badge(row: &VisibleRow, paint: ViewPaint, selected: bool) -> Option<gpui::Div> {
    let theme = paint.theme;
    let selected_text = theme.palette.selection_text;
    match (row.status, row.game_count) {
        (EntryStatus::Unreadable, _) => Some(
            div()
                .flex_none()
                .text_size(px(theme.text.xs))
                .text_color(if selected {
                    selected_text
                } else {
                    theme.palette.danger
                })
                .child(tr!(paint.language, "files.row.unreadable_mark")),
        ),
        (_, Some(count)) => Some(
            div()
                .flex_none()
                .text_size(px(theme.text.xs))
                .text_color(if selected {
                    selected_text
                } else {
                    theme.palette.muted_text
                })
                .child(count_text(paint.language, count)),
        ),
        _ => None,
    }
}

fn row_shell(
    row: &VisibleRow,
    index: usize,
    paint: ViewPaint,
    cx: &mut Context<BrowseFilesView>,
) -> Stateful<gpui::Div> {
    let theme = paint.theme;
    let debug_id = format!("file-row-{index}");
    let background = if row.selected {
        theme.palette.selection
    } else {
        theme.palette.panel
    };
    let text = if row.selected {
        theme.palette.selection_text
    } else {
        theme.palette.text
    };
    div()
        .id(debug_id.clone())
        .debug_selector(move || debug_id)
        .role(gpui::Role::Button)
        .aria_label(row_aria(paint.language, row))
        .aria_selected(row.selected)
        .tab_index(0)
        .flex()
        .items_center()
        .gap(px(theme.spacing.sm))
        .h(px(super::ROW_HEIGHT))
        .w_full()
        .flex_none()
        .pl(px(theme.spacing.sm + row.depth as f32 * theme.spacing.lg))
        .pr(px(theme.spacing.sm))
        .rounded(px(theme.radius.xs))
        .bg(background)
        .text_color(text)
        .text_size(px(theme.text.sm))
        .cursor_pointer()
        .focus(move |style| crate::apply_theme::apply_focus(style, &theme))
        .hover(move |style| style.bg(theme.palette.panel_hover))
        .on_click(
            cx.listener(move |view, event: &gpui::ClickEvent, window, cx| {
                window.focus(&view.focus_handle, cx);
                view.click_row(index, event.click_count(), cx);
            }),
        )
}

impl BrowseFilesView {
    pub(super) fn render_row(
        &self,
        index: usize,
        paint: ViewPaint,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let Some(row) = self.visible.get(index) else {
            return div()
                .id("file-row-missing")
                .debug_selector(|| "file-row-missing".to_owned());
        };
        let theme = paint.theme;
        let secondary = if row.selected {
            theme.palette.selection_text
        } else {
            theme.palette.muted_text
        };
        let date = date_text(paint.language, row);
        let mut element = row_shell(row, index, paint, cx)
            .child(
                div()
                    .flex_none()
                    .w(px(16.0))
                    .text_color(secondary)
                    .child(kind_icon(row.kind, row.expanded)),
            )
            .child(div().flex_1().min_w_0().truncate().child(row.name.clone()))
            .child(
                div()
                    .flex_none()
                    .text_size(px(theme.text.xs))
                    .text_color(secondary)
                    .child(kind_label(paint.language, row.kind)),
            )
            .child(
                div()
                    .flex_none()
                    .text_size(px(theme.text.xs))
                    .text_color(secondary)
                    .child(date),
            );
        if let Some(badge) = row_badge(row, paint, row.selected) {
            element = element.child(badge);
        }
        element
    }
}
