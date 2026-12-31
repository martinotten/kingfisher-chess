//! Drawing the tablebase verdict and its moves.

use gpui::{Context, Div, IntoElement, Render, Role, Stateful, Window, div, prelude::*, px};
use kingfisher_app::probe_tablebase::{Outcome, TablebaseError, TablebaseMove, TablebaseState};
use shakmaty::{Color, Position as _};

use super::{TablebaseEvent, TablebaseView};
use crate::apply_theme::{Button, ButtonKind, ListRow, Theme, apply_focus};
use crate::report_problem::{Problem, problem_box, request_problem};
use crate::translate_text::{Language, tr, tr_args};
use crate::write_moves::PieceNames;

/// Rows that are visible at once; the rest scrolls.
const LIST_HEIGHT: f32 = 200.0;

/// Full moves until mate for a distance in plies.
fn mate_text(language: Language, plies: Option<i64>) -> Option<String> {
    let moves = plies?.unsigned_abs().div_ceil(2);
    let count = moves.to_string();
    (moves > 0).then(|| tr_args!(language, "tablebase.mate", "count" => count))
}

pub(super) fn verdict(language: Language, state: &TablebaseState) -> Option<String> {
    let answer = state.answer()?;
    let to_move = state.request()?.turn();
    let winner = match answer.outcome() {
        Outcome::Win => to_move,
        Outcome::Loss => to_move.other(),
        Outcome::Draw => return Some(tr!(language, "tablebase.draw").to_owned()),
        Outcome::Unknown => return Some(tr!(language, "tablebase.unknown").to_owned()),
    };
    let winner = match winner {
        Color::White => tr!(language, "tablebase.white_wins"),
        Color::Black => tr!(language, "tablebase.black_wins"),
    };
    let mate = mate_text(language, answer.dtm);
    Some(mate.map_or_else(|| winner.to_owned(), |mate| format!("{winner} · {mate}")))
}

pub(super) fn move_text(language: Language, names: PieceNames, item: &TablebaseMove) -> String {
    let outcome = match item.outcome() {
        Outcome::Win => tr!(language, "tablebase.move.wins"),
        Outcome::Draw => tr!(language, "tablebase.move.draws"),
        Outcome::Loss => tr!(language, "tablebase.move.loses"),
        Outcome::Unknown => tr!(language, "tablebase.move.unknown"),
    };
    let decisive = matches!(item.outcome(), Outcome::Win | Outcome::Loss);
    let distance = mate_text(language, item.dtm).or_else(|| {
        let plies = item.dtz?.unsigned_abs().to_string();
        Some(tr_args!(language, "tablebase.zeroing", "count" => plies))
    });
    let mut parts = vec![names.write(&item.san), outcome.to_owned()];
    parts.extend(distance.filter(|_| decisive));
    parts.join(" · ")
}

fn error_problem(language: Language, error: &TablebaseError) -> Problem {
    match error {
        TablebaseError::Request(error) => request_problem(language, error),
        TablebaseError::NotCovered | TablebaseError::InvalidResponse { .. } => Problem::new(
            tr!(language, "network.error.unusable"),
            tr!(language, "network.action.wait"),
        ),
    }
}

impl TablebaseView {
    fn render_status(&self, language: Language, theme: Theme) -> Option<Stateful<Div>> {
        let text = match verdict(language, &self.state) {
            Some(verdict) => verdict,
            None if self.state.is_running() => tr!(language, "tablebase.working").to_owned(),
            None => return None,
        };
        let status = div()
            .id("tablebase-verdict")
            .debug_selector(|| "tablebase-verdict".to_owned())
            .role(Role::Status)
            .aria_label(text.clone())
            .text_size(px(theme.text.md))
            .text_color(theme.palette.text)
            .child(text);
        Some(status)
    }

    fn render_problem(&self, language: Language, cx: &mut Context<Self>) -> Option<Div> {
        let problem = error_problem(language, self.state.error()?);
        let retry = Button::new(
            "tablebase-retry",
            tr!(language, "online.retry"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| (view.handler)(TablebaseEvent::Retry, cx)))
        .render(cx);
        let notice = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(Theme::current(cx).spacing.xs))
            .w_full()
            .child(problem_box(cx, "tablebase-problem", &problem))
            .child(retry);
        Some(notice)
    }

    fn render_moves(&self, language: Language, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if self.moves().is_empty() {
            return None;
        }
        let theme = Theme::current(cx);
        let names = PieceNames::current(cx);
        let rows = self.moves().iter().enumerate().map(|(index, item)| {
            let text = move_text(language, names, item);
            ListRow::new(
                format!("tablebase-move-{index}"),
                text,
                index == self.active,
            )
            .on_click(cx.listener(move |view, _, _, cx| view.play(index, cx)))
            .render(cx)
            .tab_stop(false)
        });
        let rows: Vec<_> = rows.collect();
        let list = div()
            .id("tablebase-moves")
            .debug_selector(|| "tablebase-moves".to_owned())
            .role(Role::List)
            .aria_label(tr!(language, "tablebase.moves"))
            .key_context("explorer_moves")
            .track_focus(&self.focus)
            .tab_index(0)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .max_h(px(LIST_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .rounded(px(theme.radius.sm))
            .focus_visible(move |style| apply_focus(style, &theme))
            .on_key_down(cx.listener(Self::on_key))
            .children(rows);
        Some(list)
    }
}

impl Render for TablebaseView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let title = tr!(language, "tablebase.title");
        div()
            .id("tablebase-view")
            .debug_selector(|| "tablebase-view".to_owned())
            .role(Role::Group)
            .aria_label(title)
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(title),
            )
            .children(self.render_status(language, theme))
            .children(self.render_problem(language, cx))
            .children(self.render_moves(language, cx))
    }
}
