use gpui::{Role, Stateful, div, prelude::*, px};
use kingfisher_app::find_games::{FindGamesState, GameSort, SortDirection};

use crate::apply_theme::Theme;
use crate::translate_text::{Language, format_integer, tr, tr_args};

pub(super) fn append_footer(
    language: Language,
    state: &FindGamesState,
    theme: Theme,
    mut body: Stateful<gpui::Div>,
) -> Stateful<gpui::Div> {
    if state.is_stale() {
        body = body.child(
            div()
                .id("find-stale")
                .debug_selector(|| "find-stale".to_owned())
                .role(Role::Status)
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(tr!(language, "find.stale")),
        );
    }
    if !state.is_limited() {
        return body;
    }
    let shown = format_integer(language, state.loaded_rows().min(i64::MAX as usize) as i64);
    let total = format_integer(
        language,
        state.total().unwrap_or(0).min(i64::MAX as u64) as i64,
    );
    body.child(
        div()
            .id("find-limit-footer")
            .debug_selector(|| "find-limit-footer".to_owned())
            .role(Role::Status)
            .text_size(px(theme.text.xs))
            .text_color(theme.palette.muted_text)
            .child(tr_args!(
                language,
                "find.limit.footer",
                "shown" => shown,
                "total" => total
            )),
    )
}

pub(super) fn sort_column(sort: GameSort) -> &'static str {
    match sort {
        GameSort::Id => "id",
        GameSort::WhiteElo => "white",
        GameSort::BlackElo => "black",
        GameSort::Date => "date",
        GameSort::PlyCount => "plies",
        GameSort::AverageElo => "average",
    }
}

pub(super) fn column_label(language: Language, column: &'static str) -> &'static str {
    match column {
        "id" => tr!(language, "find.column.id"),
        "white" => tr!(language, "find.column.white"),
        "black" => tr!(language, "find.column.black"),
        "event" => tr!(language, "find.column.event"),
        "result" => tr!(language, "find.column.result"),
        "date" => tr!(language, "find.column.date"),
        "average" => tr!(language, "find.column.average_elo"),
        _ => tr!(language, "find.column.plies"),
    }
}

pub(super) fn sort_direction(
    active: bool,
    direction: SortDirection,
) -> (&'static str, SortDirection) {
    if !active {
        return ("", SortDirection::Descending);
    }
    match direction {
        SortDirection::Ascending => ("↑", SortDirection::Descending),
        SortDirection::Descending => ("↓", SortDirection::Ascending),
    }
}
