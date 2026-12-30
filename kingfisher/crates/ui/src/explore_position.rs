#![allow(
    clippy::too_many_arguments,
    clippy::too_many_lines,
    reason = "the side panel composes its compact statistics rows in one view"
)]

//! The opening-explorer side panel for the position shown on the board.

#[cfg(test)]
mod tests;

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, Context, FocusHandle, Focusable, IntoElement, KeyDownEvent, Render, Role, Stateful, Task,
    Window, div, prelude::*, px, relative,
};
use kingfisher_app::explore_position::ExplorePositionState;
use kingfisher_app::find_games::{GameId, GameRow};
use shakmaty::Move;

use crate::apply_theme::{Button, ButtonKind, EmptyState, Theme};
use crate::report_problem::{Notice, Problem, render_notice};
use crate::translate_text::{Language, format_integer, format_number, tr, tr_args, tr_plural};

/// Delay between two visible explorer updates.
pub const UPDATE_DELAY: Duration = Duration::from_millis(80);

/// Closure that reads the explorer state from its owner.
pub(crate) type ExploreReader = Rc<dyn Fn(&App) -> Option<ExplorePositionState>>;

/// Read access from the view to the app flow's explorer state.
pub struct ExploreAccess {
    read: ExploreReader,
}

impl ExploreAccess {
    /// Creates an access from a reader closure.
    pub fn new(read: impl Fn(&App) -> Option<ExplorePositionState> + 'static) -> Self {
        Self {
            read: Rc::new(read),
        }
    }

    fn read(&self, cx: &App) -> Option<ExplorePositionState> {
        (self.read)(cx)
    }
}

/// Events the explorer reports to its owner.
#[derive(Clone, Debug, PartialEq)]
pub enum ExplorePositionEvent {
    /// The user chose a move from the list.
    PlayMove(Move),
    /// The user opened one of the games below.
    OpenGame {
        /// Database game id.
        id: GameId,
        /// First ply where the explored position appeared.
        matched_ply: Option<u32>,
    },
    /// The user cancelled the running search.
    Cancel,
    /// The user dismissed the error notice.
    DismissError,
}

type EventHandler = Rc<dyn Fn(ExplorePositionEvent, &mut App)>;

/// Side panel view for one position.
pub struct ExplorePositionView {
    access: ExploreAccess,
    displayed: Option<ExplorePositionState>,
    pending: Option<ExplorePositionState>,
    cooldown: bool,
    cooldown_task: Option<Task<()>>,
    moves_focus: FocusHandle,
    games_focus: FocusHandle,
    active_move: usize,
    active_game: usize,
    handler: Option<EventHandler>,
}

impl ExplorePositionView {
    /// Creates the view from its tab access.
    pub fn new(access: ExploreAccess, cx: &mut Context<Self>) -> Self {
        let displayed = access.read(cx);
        Self {
            access,
            displayed,
            pending: None,
            cooldown: false,
            cooldown_task: None,
            moves_focus: cx.focus_handle().tab_stop(true),
            games_focus: cx.focus_handle().tab_stop(true),
            active_move: 0,
            active_game: 0,
            handler: None,
        }
    }

    /// Sets the callback receiving view events.
    pub fn set_event_handler(
        &mut self,
        handler: impl Fn(ExplorePositionEvent, &mut App) + 'static,
    ) {
        self.handler = Some(Rc::new(handler));
    }

    /// Reads the state again and updates at most once per [`UPDATE_DELAY`].
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let next = self.access.read(cx);
        match next {
            Some(next) => self.receive(next, cx),
            None => self.clear(cx),
        }
    }

    /// The state currently drawn by the view.
    pub fn displayed_state(&self) -> Option<&ExplorePositionState> {
        self.displayed.as_ref()
    }

    /// The move row highlighted by keyboard navigation.
    pub fn active_move(&self) -> usize {
        self.active_move
    }

    fn receive(&mut self, next: ExplorePositionState, cx: &mut Context<Self>) {
        if self.displayed.as_ref() == Some(&next) {
            self.pending = None;
            return;
        }
        if self.cooldown {
            self.pending = Some(next);
            return;
        }
        self.show(next, cx);
    }

    fn show(&mut self, next: ExplorePositionState, cx: &mut Context<Self>) {
        self.active_move = self.active_move.min(
            next.stats()
                .map_or(0, |stats| stats.moves.len().saturating_sub(1)),
        );
        self.displayed = Some(next);
        self.start_cooldown(cx);
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        self.pending = None;
        if self.displayed.take().is_some() {
            cx.notify();
        }
    }

    fn start_cooldown(&mut self, cx: &mut Context<Self>) {
        if self.cooldown_task.is_some() {
            return;
        }
        self.cooldown = true;
        let task = cx.spawn(async move |weak, cx| {
            cx.background_executor().timer(UPDATE_DELAY).await;
            drop(weak.update(cx, |view, cx| view.finish_cooldown(cx)));
        });
        self.cooldown_task = Some(task);
        cx.notify();
    }

    fn finish_cooldown(&mut self, cx: &mut Context<Self>) {
        self.cooldown_task = None;
        self.cooldown = false;
        if let Some(next) = self.pending.take() {
            self.show(next, cx);
        }
    }

    fn emit(&self, event: ExplorePositionEvent, cx: &mut App) {
        if let Some(handler) = &self.handler {
            handler(event, cx);
        }
    }

    fn on_panel_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let len = self
            .displayed
            .as_ref()
            .and_then(ExplorePositionState::stats)
            .map_or(0, |stats| stats.moves.len());
        match event.keystroke.key.as_str() {
            "down" => self.set_active_move((self.active_move + 1).min(len.saturating_sub(1)), cx),
            "up" => self.set_active_move(self.active_move.saturating_sub(1), cx),
            "home" => self.set_active_move(0, cx),
            "end" => self.set_active_move(len.saturating_sub(1), cx),
            "enter" => self.play_active(cx),
            _ => {}
        }
    }

    fn set_active_move(&mut self, index: usize, cx: &mut Context<Self>) {
        self.active_move = index;
        cx.notify();
    }

    fn play_active(&mut self, cx: &mut Context<Self>) {
        let Some(mv) = self
            .displayed
            .as_ref()
            .and_then(ExplorePositionState::stats)
            .and_then(|stats| stats.moves.get(self.active_move))
            .map(|stats| stats.chess_move)
        else {
            return;
        };
        self.emit(ExplorePositionEvent::PlayMove(mv), cx);
    }

    fn on_games_key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let len = self
            .displayed
            .as_ref()
            .map_or(0, |state| state.games().len());
        match event.keystroke.key.as_str() {
            "down" => self.set_active_game((self.active_game + 1).min(len.saturating_sub(1)), cx),
            "up" => self.set_active_game(self.active_game.saturating_sub(1), cx),
            "home" => self.set_active_game(0, cx),
            "end" => self.set_active_game(len.saturating_sub(1), cx),
            "enter" => self.open_active_game(cx),
            _ => {}
        }
    }

    fn set_active_game(&mut self, index: usize, cx: &mut Context<Self>) {
        self.active_game = index;
        cx.notify();
    }

    fn open_active_game(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self
            .displayed
            .as_ref()
            .and_then(|state| state.games().get(self.active_game))
            .cloned()
        else {
            return;
        };
        self.emit(
            ExplorePositionEvent::OpenGame {
                id: row.id,
                matched_ply: Some(0),
            },
            cx,
        );
    }

    fn error_problem(language: Language, state: &ExplorePositionState) -> Option<Problem> {
        let error = state.error()?;
        Some(Problem::new(
            tr_args!(
                language,
                "explore.error.message",
                "detail" => error.to_string()
            ),
            tr!(language, "explore.error.action"),
        ))
    }
}

struct Shares {
    total: u64,
    white: u64,
    draws: u64,
    black: u64,
}

impl Shares {
    fn new(white: u64, draws: u64, black: u64) -> Self {
        Self {
            total: white.saturating_add(draws).saturating_add(black),
            white,
            draws,
            black,
        }
    }
}

fn segment(theme: Theme, color: gpui::Rgba, share: f32) -> gpui::Div {
    div()
        .h_full()
        .w(relative(share.clamp(0.0, 1.0)))
        .bg(color)
        .border_color(theme.palette.panel)
        .border_0()
}

fn share_bar(
    language: Language,
    shares: &Shares,
    theme: Theme,
    dimmed: bool,
) -> Stateful<gpui::Div> {
    let label = tr_args!(
        language,
        "explore.share.aria",
        "total" => format_integer(language, shares.total.min(i64::MAX as u64) as i64),
        "white" => format_integer(language, shares.white.min(i64::MAX as u64) as i64),
        "draws" => format_integer(language, shares.draws.min(i64::MAX as u64) as i64),
        "black" => format_integer(language, shares.black.min(i64::MAX as u64) as i64)
    );
    let total = shares.total.max(1) as f32;
    div()
        .id((
            "explore-share",
            shares
                .total
                .wrapping_mul(31)
                .wrapping_add(shares.white)
                .wrapping_mul(31)
                .wrapping_add(shares.draws)
                .wrapping_mul(31)
                .wrapping_add(shares.black),
        ))
        .aria_label(label)
        .flex()
        .flex_row()
        .w_full()
        .h(px(10.0))
        .rounded(px(theme.radius.full))
        .overflow_hidden()
        .bg(theme.palette.panel_hover)
        .when(!dimmed, |bar| bar)
        .opacity(if dimmed { 0.5 } else { 1.0 })
        .child(segment(
            theme,
            theme.palette.text,
            shares.white as f32 / total,
        ))
        .child(segment(
            theme,
            theme.palette.muted_text,
            shares.draws as f32 / total,
        ))
        .child(segment(
            theme,
            theme.palette.accent,
            shares.black as f32 / total,
        ))
}

fn result_counts(theme: Theme, shares: &Shares, language: Language, dimmed: bool) -> gpui::Div {
    let text_color = if dimmed {
        theme.palette.muted_text
    } else {
        theme.palette.text
    };
    let white = format_integer(language, shares.white.min(i64::MAX as u64) as i64);
    let draws = format_integer(language, shares.draws.min(i64::MAX as u64) as i64);
    let black = format_integer(language, shares.black.min(i64::MAX as u64) as i64);
    div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(theme.spacing.sm))
        .text_size(px(theme.text.xs))
        .text_color(text_color)
        .child(tr_args!(language, "explore.result.white", "count" => white))
        .child(tr_args!(language, "explore.result.draw", "count" => draws))
        .child(tr_args!(language, "explore.result.black", "count" => black))
}

impl ExplorePositionView {
    fn render_moves(
        &mut self,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let Some(state) = self.displayed.clone() else {
            return div().id("explore-moves-missing");
        };
        let stats = state.visible_stats().cloned().unwrap_or_default();
        let stale = state.is_stale();
        let total_shares = Shares::new(
            stats.moves.iter().map(|item| item.white_wins).sum(),
            stats.moves.iter().map(|item| item.draws).sum(),
            stats.moves.iter().map(|item| item.black_wins).sum(),
        );
        let total_rating = weighted_rating(&stats);
        let last_year = stats.moves.iter().filter_map(|item| item.last_year).max();
        let mut panel = div()
            .id("explore-moves")
            .debug_selector(|| "explore-moves".to_owned())
            .role(Role::List)
            .aria_label(tr!(language, "explore.moves.label"))
            .track_focus(&self.moves_focus)
            .tab_index(0)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .rounded(px(theme.radius.sm))
            .focus(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_key_down(cx.listener(Self::on_panel_key));
        for (index, item) in stats.moves.iter().enumerate() {
            let active = index == self.active_move;
            let mv = item.chess_move;
            let san = item.san.clone();
            let games_text = format_integer(language, item.games.min(i64::MAX as u64) as i64);
            let aria = tr_args!(
                language,
                "explore.move.aria",
                "move" => san,
                "games" => games_text
            );
            let shares = Shares::new(item.white_wins, item.draws, item.black_wins);
            let rating = item.average_rating.map_or_else(
                || tr!(language, "explore.unknown").to_owned(),
                |value| format_number(language, value, 0),
            );
            let year = item.last_year.map_or_else(
                || tr!(language, "explore.unknown").to_owned(),
                |value| format_integer(language, i64::from(value)),
            );
            let row_id = format!("explore-move-{index}");
            let row = div()
                .id(row_id.clone())
                .debug_selector(move || row_id)
                .role(Role::Button)
                .aria_label(aria)
                .aria_selected(active)
                .flex()
                .flex_col()
                .gap(px(theme.spacing.xs))
                .w_full()
                .min_w_0()
                .p(px(theme.spacing.sm))
                .rounded(px(theme.radius.xs))
                .bg(if active {
                    theme.palette.panel_hover
                } else {
                    theme.palette.panel
                })
                .border_1()
                .border_color(if active {
                    theme.palette.accent
                } else {
                    theme.palette.border
                })
                .cursor_pointer()
                .hover(move |style| style.bg(theme.palette.panel_hover))
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.active_move = index;
                    view.emit(ExplorePositionEvent::PlayMove(mv), cx);
                    cx.notify();
                }))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .gap(px(theme.spacing.sm))
                        .min_w_0()
                        .child(
                            div()
                                .flex_none()
                                .text_size(px(theme.text.md))
                                .text_color(theme.palette.text)
                                .child(san),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(theme.text.xs))
                                .text_color(theme.palette.muted_text)
                                .child(tr_args!(
                                    language,
                                    "explore.move.games",
                                    "count" => games_text
                                )),
                        ),
                )
                .child(share_bar(language, &shares, theme, stale))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(px(theme.spacing.sm))
                        .child(result_counts(theme, &shares, language, stale))
                        .child(
                            div()
                                .text_size(px(theme.text.xs))
                                .text_color(theme.palette.muted_text)
                                .child(tr_args!(
                                    language,
                                    "explore.move.meta",
                                    "rating" => rating,
                                    "year" => year
                                )),
                        ),
                );
            panel = panel.child(row);
        }
        if stats.moves.is_empty() {
            panel = panel.child(
                div()
                    .id("explore-moves-empty")
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "explore.moves.empty")),
            );
        }
        let summary_rating = total_rating.map_or_else(
            || tr!(language, "explore.unknown").to_owned(),
            |value| format_number(language, value, 0),
        );
        let summary_year = last_year.map_or_else(
            || tr!(language, "explore.unknown").to_owned(),
            |value| format_integer(language, i64::from(value)),
        );
        div()
            .id("explore-position-panel")
            .debug_selector(|| "explore-position-panel".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .id("explore-summary")
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.xs))
                    .w_full()
                    .min_w_0()
                    .opacity(if stale { 0.55 } else { 1.0 })
                    .child(
                        div()
                            .text_size(px(theme.text.md))
                            .text_color(theme.palette.text)
                            .child(tr_plural!(
                                language,
                                "explore.total.one",
                                "explore.total.other",
                                stats.total
                            )),
                    )
                    .child(share_bar(language, &total_shares, theme, stale))
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(px(theme.spacing.sm))
                            .child(result_counts(theme, &total_shares, language, stale))
                            .child(
                                div()
                                    .text_size(px(theme.text.xs))
                                    .text_color(theme.palette.muted_text)
                                    .child(tr_args!(
                                        language,
                                        "explore.move.meta",
                                        "rating" => summary_rating,
                                        "year" => summary_year
                                    )),
                            ),
                    ),
            )
            .child(panel)
    }

    fn render_games(
        &mut self,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let games = self
            .displayed
            .as_ref()
            .map(|state| state.games().to_vec())
            .unwrap_or_default();
        let empty = games.is_empty();
        let mut panel = div()
            .id("explore-games")
            .debug_selector(|| "explore-games".to_owned())
            .role(Role::List)
            .aria_label(tr!(language, "explore.games.label"))
            .track_focus(&self.games_focus)
            .tab_index(0)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .focus(move |style| crate::apply_theme::apply_focus(style, &theme))
            .on_key_down(cx.listener(Self::on_games_key))
            .child(
                div()
                    .id("explore-games-heading")
                    .role(Role::Heading)
                    .aria_level(3)
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "explore.games.heading")),
            );
        for (index, row) in games.into_iter().enumerate() {
            panel = panel.child(self.render_game_row(index, &row, language, theme, cx));
        }
        if empty {
            panel = panel.child(
                div()
                    .id("explore-games-empty")
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "explore.games.empty")),
            );
        }
        panel
    }

    fn render_game_row(
        &self,
        index: usize,
        row: &GameRow,
        language: Language,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let active = index == self.active_game;
        let label = game_label(row, language);
        let id = row.id;
        let matched_ply = row.matched_ply;
        let debug_id = format!("explore-game-{index}");
        div()
            .id(debug_id.clone())
            .debug_selector(move || debug_id)
            .role(Role::Button)
            .aria_label(label.clone())
            .aria_selected(active)
            .w_full()
            .min_w_0()
            .p(px(theme.spacing.sm))
            .rounded(px(theme.radius.xs))
            .border_1()
            .border_color(if active {
                theme.palette.accent
            } else {
                theme.palette.border
            })
            .bg(if active {
                theme.palette.panel_hover
            } else {
                theme.palette.panel
            })
            .cursor_pointer()
            .hover(move |style| style.bg(theme.palette.panel_hover))
            .on_click(cx.listener(move |view, _, _, cx| {
                view.active_game = index;
                view.emit(ExplorePositionEvent::OpenGame { id, matched_ply }, cx);
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_between()
                    .gap(px(theme.spacing.sm))
                    .min_w_0()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(theme.text.sm))
                            .text_color(theme.palette.text)
                            .child(label),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(theme.text.xs))
                            .text_color(theme.palette.muted_text)
                            .child(result_token(row)),
                    ),
            )
    }
}

fn weighted_rating(stats: &kingfisher_app::explore_position::PositionStats) -> Option<f64> {
    let mut sum = 0.0;
    let mut games = 0.0;
    for item in &stats.moves {
        if let Some(rating) = item.average_rating {
            sum += rating * item.games as f64;
            games += item.games as f64;
        }
    }
    (games > 0.0).then_some(sum / games)
}

fn game_label(row: &GameRow, language: Language) -> String {
    let white = row
        .white
        .clone()
        .unwrap_or_else(|| tr!(language, "explore.unknown").to_owned());
    let black = row
        .black
        .clone()
        .unwrap_or_else(|| tr!(language, "explore.unknown").to_owned());
    format!("{white} – {black}")
}

fn result_token(row: &GameRow) -> String {
    use kingfisher_domain::game_tree::Outcome;
    match row.result {
        Outcome::WhiteWins => "1-0".into(),
        Outcome::BlackWins => "0-1".into(),
        Outcome::Draw => "½-½".into(),
        Outcome::Unknown => "*".into(),
    }
}

impl Focusable for ExplorePositionView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.moves_focus.clone()
    }
}

impl Render for ExplorePositionView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let language = Language::current(cx);
        let theme = Theme::current(cx);
        let mut panel = div()
            .id("explore-position-view")
            .debug_selector(|| "explore-position-view".to_owned())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .h_full()
            .min_h_0()
            .bg(theme.palette.background)
            .p(px(theme.spacing.sm))
            .overflow_y_scroll()
            .child(
                div()
                    .id("explore-position-title")
                    .role(Role::Heading)
                    .aria_level(2)
                    .text_size(px(theme.text.lg))
                    .text_color(theme.palette.text)
                    .child(tr!(language, "explore.title")),
            );
        let Some(state) = self.displayed.clone().filter(|state| {
            state.request().is_some()
                || state.is_running()
                || state.error().is_some()
                || state.visible_stats().is_some()
        }) else {
            return panel.child(
                div()
                    .id("explore-empty-wrap")
                    .debug_selector(|| "explore-empty".to_owned())
                    .child(
                        EmptyState::new(
                            "explore-empty",
                            tr!(language, "explore.empty.title"),
                            tr!(language, "explore.empty.description"),
                        )
                        .render(cx),
                    ),
            );
        };
        if let Some(problem) = Self::error_problem(language, &state) {
            let dismiss = cx.listener(|view, _: &gpui::ClickEvent, _, cx| {
                view.emit(ExplorePositionEvent::DismissError, cx);
            });
            panel = panel.child(render_notice(
                cx,
                Notice {
                    id: "explore-error",
                    dismiss_id: "explore-error-dismiss",
                    problem: &problem,
                },
                dismiss,
            ));
        }
        if state.visible_stats().is_none() {
            let cancel = Button::new(
                "explore-cancel",
                tr!(language, "explore.cancel"),
                ButtonKind::Secondary,
            )
            .disabled(!state.is_running())
            .on_click(cx.listener(|view, _, _, cx| view.emit(ExplorePositionEvent::Cancel, cx)))
            .render(cx);
            return panel.child(
                div()
                    .id("explore-working")
                    .debug_selector(|| "explore-working".to_owned())
                    .role(Role::Status)
                    .aria_label(tr!(language, "explore.working"))
                    .flex()
                    .flex_col()
                    .gap(px(theme.spacing.sm))
                    .child(
                        div()
                            .text_size(px(theme.text.sm))
                            .text_color(theme.palette.muted_text)
                            .child(tr!(language, "explore.working")),
                    )
                    .child(cancel),
            );
        }
        if state.is_running() {
            let cancel = Button::new(
                "explore-cancel",
                tr!(language, "explore.cancel"),
                ButtonKind::Secondary,
            )
            .on_click(cx.listener(|view, _, _, cx| view.emit(ExplorePositionEvent::Cancel, cx)))
            .render(cx);
            panel = panel.child(cancel);
        }
        let moves = self.render_moves(language, theme, cx);
        let games = self.render_games(language, theme, cx);
        panel.child(moves).child(games)
    }
}
