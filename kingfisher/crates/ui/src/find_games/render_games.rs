use std::sync::Arc;

use gpui::{
    AnyElement, ClickEvent, Context, Pixels, Role, Stateful, Window, div, list, prelude::*, px,
};
use kingfisher_app::find_games::{FindGamesState, GameRow, GameSort};

mod format_game_labels;

use self::format_game_labels::{append_footer, column_label, sort_column, sort_direction};
use super::describe_chips::{chips, outcome_label, player_text};
use super::{FindGamesEvent, FindGamesView, ROW_HEIGHT};
use crate::apply_theme::{Button, ButtonKind, EmptyState, Theme};
use crate::translate_text::{Language, format_integer, tr, tr_args};

struct GameItem<'a> {
    state: &'a FindGamesState,
    row: &'a GameRow,
    index: usize,
    selected: bool,
}

#[derive(Clone, Copy)]
struct ColumnSpec {
    id: &'static str,
    width: Pixels,
    sort: Option<GameSort>,
}

struct GameRowBox {
    debug_id: String,
    aria: String,
    selected: bool,
    theme: Theme,
}

impl FindGamesView {
    fn sort_header(
        &self,
        sort: GameSort,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let active = state.order().sort == sort;
        let (marker, next) = sort_direction(active, state.order().direction);
        let label = column_label(language, sort_column(sort));
        let id = format!("find-sort-{sort:?}");
        Button::new(
            id,
            format!("{label} {marker}").trim().to_owned(),
            ButtonKind::Quiet,
        )
        .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
            view.emit(FindGamesEvent::Sort(sort, next), cx);
        }))
        .render(cx)
        .text_size(px(theme.text.xs))
    }

    fn render_games_table_header(
        &self,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let columns = column_specs();
        let mut header = div()
            .id("find-games-header")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .px(px(theme.spacing.xs));
        for spec in columns {
            header = header.child(self.header_cell(state, spec, cx));
        }
        header
    }

    fn header_cell(
        &self,
        state: &FindGamesState,
        spec: ColumnSpec,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let cell = if spec.width > px(0.0) {
            div().w(spec.width).flex_none()
        } else {
            div().flex_1().min_w_0()
        };
        if let Some(sort) = spec.sort {
            cell.child(self.sort_header(sort, state, cx))
        } else {
            cell.text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(column_label(language, spec.id))
        }
    }

    fn game_rows(
        &mut self,
        state: Arc<FindGamesState>,
        selected: Option<usize>,
        cx: &mut Context<Self>,
    ) -> impl Fn(usize, &mut Window, &mut gpui::App) -> AnyElement + 'static {
        cx.processor(move |view, index: usize, _, cx| {
            let Some(row) = state.row(index) else {
                return div().id("find-row-missing").into_any_element();
            };
            view.render_game_item(
                &GameItem {
                    state: &state,
                    row,
                    index,
                    selected: selected == Some(index),
                },
                cx,
            )
        })
    }

    fn render_game_item(&mut self, item: &GameItem<'_>, cx: &mut Context<Self>) -> AnyElement {
        let language = Language::current(cx);
        if item.index + 3 >= item.state.rows().len()
            && item.state.has_more_games()
            && !item.state.loading()
        {
            self.emit(FindGamesEvent::LoadMore, cx);
        }
        let row = item.row;
        let white = player_text(&row.white, &row.white_title, &row.white_rating);
        let black = player_text(&row.black, &row.black_title, &row.black_rating);
        let date = row.date.clone().unwrap_or_default();
        let result = outcome_label(row.result, language);
        let plies = format_integer(language, i64::from(row.ply_count));
        let aria = tr_args!(
            language, "find.row.games_aria",
            "white" => white, "black" => black,
            "result" => result, "date" => date
        );
        let id = row.id;
        let debug_id = format!("find-game-row-{}", item.index);
        let row_box = game_row_box(GameRowBox {
            debug_id,
            aria,
            selected: item.selected,
            theme: Theme::current(cx),
        });
        row_box
            .on_click(cx.listener(move |view, event: &ClickEvent, _, cx| {
                view.emit(FindGamesEvent::Select(id), cx);
                if event.click_count() >= 2 {
                    view.emit(FindGamesEvent::OpenGame(id), cx);
                }
            }))
            .children(game_cells(GameCellText {
                language,
                row,
                white,
                black,
                result: result.to_owned(),
                date,
                plies,
            }))
            .into_any_element()
    }

    pub(super) fn render_games(
        &mut self,
        language: Language,
        state: &Arc<FindGamesState>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::current(cx);
        let selected = state.selected();
        let rows = self.game_rows(Arc::clone(state), selected, cx);
        let mut body = div()
            .id("find-games-page")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .flex_1()
            .min_h_0()
            .w_full()
            .child(self.render_games_table_header(state, cx));
        if state.rows().len() == 0 && !state.loading() {
            body = body.child(self.empty_games(language, state, cx));
        } else {
            body = body.child(self.games_list(state, rows, cx));
        }
        append_footer(language, state, theme, body).into_any_element()
    }

    fn empty_games(
        &self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let active = chips(state, language);
        let (title, description) = if let Some(chip) = active.first() {
            (
                tr!(language, "find.empty.filtered.title"),
                tr_args!(
                    language, "find.empty.filtered.description", "filter" => chip.label.clone()
                ),
            )
        } else {
            (
                tr!(language, "find.empty.title"),
                tr!(language, "find.empty.description").to_owned(),
            )
        };
        div()
            .id("find-games-empty-wrap")
            .debug_selector(|| "find-games-empty".to_owned())
            .child(EmptyState::new("find-games-empty", title, description).render(cx))
    }

    fn games_list(
        &self,
        state: &FindGamesState,
        rows: impl Fn(usize, &mut Window, &mut gpui::App) -> AnyElement + 'static,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let list_box = div()
            .id("find-games-list-box")
            .debug_selector(|| "find-games-list-box".to_owned())
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .w_full()
            .track_focus(&self.list_focus)
            .tab_index(0)
            .role(Role::List)
            .aria_label(tr!(language, "find.games.label"))
            .focus(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_key_down(cx.listener(Self::game_key))
            .child(list(self.list_state.clone(), rows).size_full());
        if state.is_stale() {
            list_box.opacity(0.65)
        } else {
            list_box
        }
    }
}

fn column_specs() -> [ColumnSpec; 7] {
    [
        ColumnSpec {
            id: "id",
            width: px(56.0),
            sort: Some(GameSort::Id),
        },
        ColumnSpec {
            id: "white",
            width: px(0.0),
            sort: Some(GameSort::WhiteElo),
        },
        ColumnSpec {
            id: "black",
            width: px(0.0),
            sort: Some(GameSort::BlackElo),
        },
        ColumnSpec {
            id: "event",
            width: px(0.0),
            sort: None,
        },
        ColumnSpec {
            id: "result",
            width: px(64.0),
            sort: None,
        },
        ColumnSpec {
            id: "date",
            width: px(96.0),
            sort: Some(GameSort::Date),
        },
        ColumnSpec {
            id: "plies",
            width: px(56.0),
            sort: Some(GameSort::PlyCount),
        },
    ]
}

fn game_row_box(spec: GameRowBox) -> Stateful<gpui::Div> {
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
        .gap(px(theme.spacing.xs))
        .w_full()
        .h(px(ROW_HEIGHT))
        .px(px(theme.spacing.xs))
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
        .text_color(theme.palette.text)
        .cursor_pointer()
        .hover(move |style| style.bg(theme.palette.panel_hover))
}

struct GameCellText<'a> {
    language: Language,
    row: &'a GameRow,
    white: String,
    black: String,
    result: String,
    date: String,
    plies: String,
}

fn game_cells(parts: GameCellText<'_>) -> Vec<gpui::Div> {
    let GameCellText {
        language,
        row,
        white,
        black,
        result,
        date,
        plies,
    } = parts;
    vec![
        div().w(px(56.0)).flex_none().child(format_integer(
            language,
            row.id.0.min(i64::MAX as u64) as i64,
        )),
        div().flex_1().min_w_0().truncate().child(white),
        div().flex_1().min_w_0().truncate().child(black),
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .child(row.event.clone().unwrap_or_default()),
        div().w(px(64.0)).flex_none().child(result),
        div().w(px(96.0)).flex_none().truncate().child(date),
        div().w(px(56.0)).flex_none().child(plies),
    ]
}
