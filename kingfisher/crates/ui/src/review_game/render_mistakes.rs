//! Virtualised list of mistakes with better moves.

use gpui::{AnyElement, Context, Div, Role, Stateful, div, list, prelude::*, px};
use kingfisher_app::review_game::MoveReport;
use kingfisher_domain::rate_moves::MoveQuality;

use super::{ReviewGameEvent, ReviewGameView};
use crate::apply_theme::{ListRow, Theme};
use crate::translate_text::{Language, tr, tr_args};
use crate::write_moves::PieceNames;

pub(super) const ROW_HEIGHT: f32 = 64.0;
const MAX_VISIBLE_ROWS: usize = 4;

pub(super) fn quality_label(language: Language, quality: MoveQuality) -> &'static str {
    match quality {
        MoveQuality::Brilliant => tr!(language, "review.quality.brilliant"),
        MoveQuality::Good => tr!(language, "review.quality.good"),
        MoveQuality::Interesting => tr!(language, "review.quality.interesting"),
        MoveQuality::Dubious => tr!(language, "review.quality.dubious"),
        MoveQuality::Mistake => tr!(language, "review.quality.mistake"),
        MoveQuality::Blunder => tr!(language, "review.quality.blunder"),
    }
}

pub(super) fn move_text(index: usize, report: &MoveReport) -> String {
    let number = index / 2 + 1;
    match report.side {
        shakmaty::Color::White => format!("{number}. {}", report.san),
        shakmaty::Color::Black => format!("{number}... {}", report.san),
    }
}

fn row_label(language: Language, names: PieceNames, index: usize, report: &MoveReport) -> String {
    let move_text = names.write(&move_text(index, report));
    let quality = report
        .quality
        .map_or("", |quality| quality_label(language, quality));
    let better = report
        .best_move
        .as_deref()
        .map(|san| names.write(san))
        .unwrap_or_else(|| tr!(language, "review.mistake.no_better").to_owned());
    tr_args!(
        language,
        "review.mistake.row",
        "move" => move_text,
        "quality" => quality,
        "better" => better
    )
}

impl ReviewGameView {
    pub(super) fn render_mistakes(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let section = div()
            .id("review-mistakes-section")
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .child(heading(cx, tr!(language, "review.mistakes.title")));
        if self.mistakes.is_empty() {
            return section.child(
                div()
                    .id("review-mistakes-empty")
                    .role(Role::Status)
                    .aria_label(tr!(language, "review.mistakes.empty"))
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "review.mistakes.empty")),
            );
        }
        let height = self.mistakes.len().clamp(1, MAX_VISIBLE_ROWS) as f32 * ROW_HEIGHT;
        let rows = cx.processor(|view, index: usize, _, cx| view.render_mistake_row(index, cx));
        section.child(
            div()
                .id("review-mistakes-list-box")
                .debug_selector(|| "review-mistakes-list-box".to_owned())
                .role(Role::List)
                .aria_label(tr!(language, "review.mistakes.title"))
                .key_context("review_mistakes")
                .track_focus(&self.mistakes_focus)
                .tab_index(0)
                .rounded(px(theme.radius.sm))
                .focus_visible(move |style| crate::apply_theme::apply_focus(style, &theme))
                .on_key_down(cx.listener(Self::on_mistakes_key))
                .relative()
                .w_full()
                .min_w_0()
                .h(px(height))
                .child(list(self.mistake_list.clone(), rows).size_full()),
        )
    }

    pub(super) fn render_mistake_row(&self, row: usize, cx: &mut Context<Self>) -> AnyElement {
        let language = Language::current(cx);
        let data = self.state.as_ref().and_then(|state| {
            let report = state.snapshot.report.as_ref()?;
            let move_index = *self.mistakes.get(row)?;
            let report_move = report.moves.get(move_index)?;
            Some((
                row_label(language, PieceNames::current(cx), move_index, report_move),
                state.selected_node == report_move.node,
                report_move.node,
            ))
        });
        let Some((label, selected, node)) = data else {
            return div().id("review-mistake-missing").into_any_element();
        };
        ListRow::new(format!("review-mistake-{}", row), label, selected)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.emit_event(ReviewGameEvent::ShowNode(node), cx);
            }))
            .render(cx)
            .tab_stop(false)
            .into_any_element()
    }
}

fn heading(cx: &mut Context<ReviewGameView>, text: &'static str) -> Stateful<Div> {
    let theme = Theme::current(cx);
    div()
        .id("review-mistakes-heading")
        .role(Role::Heading)
        .aria_level(3)
        .aria_label(text.to_owned())
        .text_size(px(theme.text.md))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.palette.text)
        .child(text)
}
