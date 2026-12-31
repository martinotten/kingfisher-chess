//! Session numbers, puzzle metadata and the result history list.

use gpui::{Context, Role, Stateful, div, prelude::*, px};
use kingfisher_app::solve_puzzles::{PuzzleOutcome, PuzzleResultRecord, PuzzleSnapshot};

use super::SolvePuzzlesView;
use super::render_filter::theme_label;
use crate::apply_theme::{ListRow, Theme};
use crate::translate_text::{Language, format_number, tr, tr_args};

impl SolvePuzzlesView {
    pub(super) fn render_stats(
        &self,
        snapshot: &PuzzleSnapshot,
        cx: &mut Context<Self>,
    ) -> gpui::Div {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let mut grid = div()
            .id("solve-stats")
            .role(Role::Group)
            .aria_label(stats_aria(language, snapshot))
            .grid()
            .grid_cols(3)
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0();
        for cell in stat_cells(language, snapshot) {
            grid = grid.child(stat_cell(cell, theme));
        }
        grid = grid.child(self.clock.clone());
        let meta = self.render_metadata(snapshot, language, theme);
        div()
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(grid)
            .children(meta)
    }

    fn render_metadata(
        &self,
        snapshot: &PuzzleSnapshot,
        language: Language,
        theme: Theme,
    ) -> Option<Stateful<gpui::Div>> {
        let board = snapshot.board.as_ref()?;
        let rating = board
            .rating
            .map(|rating| rating.value().to_string())
            .unwrap_or_else(|| tr!(language, "solve.rating.hidden").to_owned());
        let rating_line = tr_args!(language, "solve.rating", "rating" => rating);
        let themes_line = if !board.themes.is_empty() {
            let themes = board
                .themes
                .iter()
                .map(|theme| theme_label(language, theme))
                .collect::<Vec<_>>()
                .join(", ");
            Some(tr_args!(language, "solve.themes", "themes" => themes))
        } else if board.outcome.is_none() {
            Some(tr!(language, "solve.themes.hidden").to_owned())
        } else {
            None
        };
        let mut aria = rating_line.clone();
        if let Some(line) = &themes_line {
            aria.push_str(" · ");
            aria.push_str(line);
        }
        let mut row = div()
            .id("solve-rating-row")
            .role(Role::Group)
            .aria_label(aria)
            .flex()
            .items_center()
            .flex_wrap()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.text)
                    .child(rating_line),
            );
        if let Some(line) = themes_line {
            row = row.child(
                div()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(line),
            );
        }
        Some(row)
    }

    pub(super) fn render_history(
        &self,
        snapshot: &PuzzleSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let mut list = div()
            .id("solve-history")
            .role(Role::List)
            .aria_label(tr!(language, "solve.history.label"))
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "solve.history.title")),
            );
        if snapshot.history.is_empty() {
            return list.child(
                div()
                    .id("solve-history-empty")
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "solve.history.empty")),
            );
        }
        for (index, record) in snapshot.history.iter().enumerate() {
            let label = history_label(language, record);
            let id = format!("solve-history-{index}");
            let current = snapshot
                .board
                .as_ref()
                .is_some_and(|board| board.id == record.puzzle.id);
            let row = ListRow::new(id, label, current)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.dispatch(
                        kingfisher_app::solve_puzzles::PuzzleAction::OpenHistory(index),
                        cx,
                    );
                }))
                .render(cx);
            list = list.child(row);
        }
        list
    }
}

struct StatCell {
    label: String,
    value: String,
    id: &'static str,
}

fn stat_cells(language: Language, snapshot: &PuzzleSnapshot) -> Vec<StatCell> {
    let progress = snapshot.progress;
    vec![
        StatCell {
            label: tr!(language, "solve.stats.solved").to_owned(),
            value: progress.solved.to_string(),
            id: "solve-stat-solved",
        },
        StatCell {
            label: tr!(language, "solve.stats.wrong").to_owned(),
            value: progress.wrong.to_string(),
            id: "solve-stat-wrong",
        },
        StatCell {
            label: tr!(language, "solve.stats.streak").to_owned(),
            value: progress.streak.to_string(),
            id: "solve-stat-streak",
        },
        StatCell {
            label: tr!(language, "solve.stats.time").to_owned(),
            value: format_elapsed(language, progress.total_time_ms),
            id: "solve-stat-time",
        },
    ]
}

pub(super) fn stat_time_cell(
    language: Language,
    value: String,
    theme: Theme,
) -> Stateful<gpui::Div> {
    stat_cell(
        StatCell {
            label: tr!(language, "solve.stats.current").to_owned(),
            value,
            id: "solve-stat-current",
        },
        theme,
    )
}

fn stat_cell(cell: StatCell, theme: Theme) -> Stateful<gpui::Div> {
    div()
        .id(cell.id)
        .debug_selector(move || cell.id.to_owned())
        .flex()
        .flex_col()
        .gap(px(2.0))
        .p(px(theme.spacing.xs))
        .rounded(px(theme.radius.xs))
        .bg(theme.palette.background)
        .w_full()
        .min_w(px(0.0))
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(cell.label),
        )
        .child(
            div()
                .text_size(px(theme.text.md))
                .text_color(theme.palette.text)
                .child(cell.value),
        )
}

pub(super) fn format_elapsed(language: Language, ms: u64) -> String {
    let total_seconds = ms / 1000;
    if total_seconds >= 60 {
        let minutes = total_seconds / 60;
        let seconds = total_seconds % 60;
        format!("{minutes}:{seconds:02}")
    } else {
        let tenths = ms / 100;
        format!("{} s", format_number(language, tenths as f64 / 10.0, 1))
    }
}

pub(super) fn outcome_label(language: Language, outcome: PuzzleOutcome) -> String {
    match outcome {
        PuzzleOutcome::Solved => tr!(language, "solve.result.solved").to_owned(),
        PuzzleOutcome::SolvedWithHelp => tr!(language, "solve.result.helped").to_owned(),
        PuzzleOutcome::Failed => tr!(language, "solve.result.failed").to_owned(),
    }
}

fn history_label(language: Language, record: &PuzzleResultRecord) -> String {
    let rating = record.puzzle.rating.value().to_string();
    let outcome = outcome_label(language, record.outcome);
    let time = format_elapsed(language, record.elapsed_ms);
    tr_args!(
        language,
        "solve.history.row",
        "rating" => rating,
        "outcome" => outcome,
        "time" => time,
        "id" => record.puzzle.id.as_str().to_owned()
    )
}

fn stats_aria(language: Language, snapshot: &PuzzleSnapshot) -> String {
    let progress = snapshot.progress;
    tr_args!(
        language,
        "solve.stats.aria",
        "solved" => progress.solved.to_string(),
        "wrong" => progress.wrong.to_string(),
        "streak" => progress.streak.to_string(),
        "time" => format_elapsed(language, progress.total_time_ms)
    )
}
