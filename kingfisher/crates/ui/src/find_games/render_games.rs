use gpui::{AnyElement, ClickEvent, Context, Role, Stateful, div, list, prelude::*, px};
use kingfisher_app::find_games::{FindGamesState, GameSort, SortDirection};

use super::describe_chips::{chips, outcome_label, player_text};
use super::{FindGamesEvent, FindGamesView, ROW_HEIGHT};
use crate::apply_theme::{Button, ButtonKind, EmptyState, Theme};
use crate::translate_text::{Language, format_integer, tr, tr_args};

impl FindGamesView {
    fn sort_header(
        &self,
        _language: Language,
        theme: Theme,
        label: &str,
        sort: GameSort,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let active = state.order().sort == sort;
        let direction = if active {
            match state.order().direction {
                SortDirection::Ascending => "↑",
                SortDirection::Descending => "↓",
            }
        } else {
            ""
        };
        let text = format!("{label} {direction}").trim().to_owned();
        let next = if active {
            match state.order().direction {
                SortDirection::Ascending => SortDirection::Descending,
                SortDirection::Descending => SortDirection::Ascending,
            }
        } else {
            SortDirection::Descending
        };
        let id = format!("find-sort-{:?}", sort);
        Button::new(id, text, ButtonKind::Quiet)
            .on_click(cx.listener(move |view, _: &ClickEvent, _, cx| {
                view.emit(FindGamesEvent::Sort(sort, next), cx);
            }))
            .render(cx)
            .text_size(px(theme.text.xs))
    }

    fn render_games_table_header(
        &self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        div()
            .id("find-games-header")
            .flex()
            .flex_row()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .px(px(theme.spacing.xs))
            .child(div().w(px(56.0)).flex_none().child(self.sort_header(
                language,
                theme,
                tr!(language, "find.column.id"),
                GameSort::Id,
                state,
                cx,
            )))
            .child(div().flex_1().min_w_0().child(self.sort_header(
                language,
                theme,
                tr!(language, "find.column.white"),
                GameSort::WhiteElo,
                state,
                cx,
            )))
            .child(div().flex_1().min_w_0().child(self.sort_header(
                language,
                theme,
                tr!(language, "find.column.black"),
                GameSort::BlackElo,
                state,
                cx,
            )))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "find.column.event")),
            )
            .child(
                div()
                    .w(px(64.0))
                    .flex_none()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "find.column.result")),
            )
            .child(div().w(px(96.0)).flex_none().child(self.sort_header(
                language,
                theme,
                tr!(language, "find.column.date"),
                GameSort::Date,
                state,
                cx,
            )))
            .child(div().w(px(56.0)).flex_none().child(self.sort_header(
                language,
                theme,
                tr!(language, "find.column.plies"),
                GameSort::PlyCount,
                state,
                cx,
            )))
    }

    fn render_game_item(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let Some(state) = self.state.clone() else {
            return div().id("find-row-missing").into_any_element();
        };
        let Some(row) = state.rows().nth(index).cloned() else {
            return div().id("find-row-missing").into_any_element();
        };
        if index + 3 >= state.rows().len()
            && state.has_more_games()
            && !state.loading()
            && self.last_load_more != state.rows().len()
        {
            self.last_load_more = state.rows().len();
            self.emit(FindGamesEvent::LoadMore, cx);
        }
        let selected = state.selected() == Some(index);
        let white = player_text(&row.white, &row.white_title, &row.white_rating);
        let black = player_text(&row.black, &row.black_title, &row.black_rating);
        let date = row.date.clone().unwrap_or_default();
        let result = outcome_label(row.result, language);
        let plies = format_integer(language, i64::from(row.ply_count));
        let aria = tr_args!(
            language,
            "find.row.games_aria",
            "white" => white,
            "black" => black,
            "result" => result,
            "date" => date
        );
        let id = row.id;
        let debug_id = format!("find-game-row-{index}");
        div()
            .id(debug_id.clone())
            .debug_selector(move || debug_id)
            .role(Role::ListItem)
            .aria_label(aria)
            .aria_selected(selected)
            .flex()
            .flex_row()
            .items_center()
            .gap(px(theme.spacing.xs))
            .w_full()
            .h(px(ROW_HEIGHT))
            .px(px(theme.spacing.xs))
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
                view.emit(FindGamesEvent::Select(id), cx);
                if event.click_count() >= 2 {
                    view.emit(FindGamesEvent::OpenGame(id), cx);
                }
            }))
            .child(div().w(px(56.0)).flex_none().child(format_integer(
                language,
                row.id.0.min(i64::MAX as u64) as i64,
            )))
            .child(div().flex_1().min_w_0().truncate().child(white))
            .child(div().flex_1().min_w_0().truncate().child(black))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(row.event.unwrap_or_default()),
            )
            .child(div().w(px(64.0)).flex_none().child(result))
            .child(div().w(px(96.0)).flex_none().truncate().child(date))
            .child(div().w(px(56.0)).flex_none().child(plies))
            .into_any_element()
    }

    pub(super) fn render_games(
        &mut self,
        language: Language,
        state: &FindGamesState,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = Theme::current(cx);
        let rows = cx.processor(|view, index: usize, _, cx| view.render_game_item(index, cx));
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
        let list_box = if state.is_stale() {
            list_box.opacity(0.65)
        } else {
            list_box
        };
        let mut body = div()
            .id("find-games-page")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .flex_1()
            .min_h_0()
            .w_full()
            .child(self.render_games_table_header(language, state, cx));
        if state.rows().len() == 0 && !state.loading() {
            let has_filter = !chips(state, language).is_empty();
            let (title, description) = if has_filter {
                let chip = chips(state, language)
                    .first()
                    .map(|chip| chip.label.clone())
                    .unwrap_or_default();
                (
                    tr!(language, "find.empty.filtered.title"),
                    tr_args!(language, "find.empty.filtered.description", "filter" => chip),
                )
            } else {
                (
                    tr!(language, "find.empty.title"),
                    tr!(language, "find.empty.description").to_owned(),
                )
            };
            body = body.child(
                div()
                    .id("find-games-empty-wrap")
                    .debug_selector(|| "find-games-empty".to_owned())
                    .child(EmptyState::new("find-games-empty", title, description).render(cx)),
            );
        } else {
            body = body.child(list_box);
        }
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
        if state.is_limited() {
            let shown = format_integer(language, state.loaded_rows().min(i64::MAX as usize) as i64);
            let total = format_integer(
                language,
                state.total().unwrap_or(0).min(i64::MAX as u64) as i64,
            );
            body = body.child(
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
            );
        }
        body.into_any_element()
    }
}
