//! Virtualised difficult-line and gap lists of the overview.

use gpui::{AnyElement, Context, Div, Role, Stateful, div, list, prelude::*, px};
use kingfisher_app::practice_openings::{CoverageGap, DifficultLine, GameComparison};

use super::render_feedback::line_text;
use super::{DIFFICULT_ROW_HEIGHT, GAP_ROW_HEIGHT, PracticeOpeningsEvent, PracticeOpeningsView};
use crate::apply_theme::{Button, ButtonKind, ListRow, Theme};
use crate::translate_text::{Language, format_integer, format_number, tr, tr_args};
use crate::write_moves::PieceNames;

const MAX_VISIBLE_ROWS_WIDE: usize = 4;
const NARROW_LISTS_MIN_HEIGHT: f32 = 340.0;

impl PracticeOpeningsView {
    pub(super) fn render_lists(&self, narrow: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let max_rows = if narrow { 3 } else { MAX_VISIBLE_ROWS_WIDE };
        let difficult = self.render_difficult_section(max_rows, cx);
        let gaps = self.render_gap_section(max_rows, cx);
        div()
            .id("practice-overview-lists")
            .debug_selector(|| "practice-overview-lists".to_owned())
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(if narrow {
                NARROW_LISTS_MIN_HEIGHT
            } else {
                180.0
            }))
            .min_w_0()
            .gap(px(theme.spacing.md))
            .when(narrow, |root| root.flex_col())
            .when(!narrow, |root| root.flex_row())
            .child(difficult)
            .child(gaps)
    }

    fn render_difficult_section(&self, max_rows: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let count = self
            .state
            .as_ref()
            .map_or(0, |state| state.stats.difficult_lines.len());
        let section = div()
            .id("practice-difficult-section")
            .debug_selector(|| "practice-difficult-section".to_owned())
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap(px(theme.spacing.xs))
            .child(section_heading(
                theme,
                "practice-difficult-title",
                tr!(language, "practice.difficult.title"),
            ));
        if count == 0 {
            return section.child(empty_text(
                "practice-difficult-empty",
                theme,
                tr!(language, "practice.difficult.empty"),
            ));
        }
        let rows = cx.processor(|view, index: usize, _, cx| view.render_difficult_row(index, cx));
        section.child(
            div()
                .id("practice-difficult-list-box")
                .debug_selector(|| "practice-difficult-list-box".to_owned())
                .relative()
                .flex_none()
                .min_w_0()
                .w_full()
                .h(px(count.min(max_rows) as f32 * DIFFICULT_ROW_HEIGHT))
                .child(list(self.difficult_list.clone(), rows).size_full()),
        )
    }

    pub(super) fn render_difficult_row(&self, row: usize, cx: &mut Context<Self>) -> AnyElement {
        let language = Language::current(cx);
        let data = self.state.as_ref().and_then(|state| {
            let item = state.stats.difficult_lines.get(row)?;
            Some((
                difficult_label(language, PieceNames::current(cx), item),
                item.card.clone(),
            ))
        });
        let Some((label, position)) = data else {
            return div().id("practice-difficult-missing").into_any_element();
        };
        ListRow::new(format!("practice-difficult-{row}"), label, false)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.emit_event(PracticeOpeningsEvent::OpenPosition(position.clone()), cx);
            }))
            .render(cx)
            .into_any_element()
    }

    /// The title of the gaps, with the comparison that finds more of them.
    fn render_gap_heading(&self, cx: &mut Context<Self>) -> Div {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let (id, label, event) = if self.comparison() == Some(&GameComparison::Running) {
            let label = tr!(language, "practice.gap.stop");
            (
                "practice-gap-stop",
                label,
                PracticeOpeningsEvent::StopComparing,
            )
        } else {
            let label = tr!(language, "practice.gap.compare");
            (
                "practice-gap-compare",
                label,
                PracticeOpeningsEvent::CompareGames,
            )
        };
        let button = Button::new(id, label, ButtonKind::Secondary)
            .tip(tr!(language, "practice.gap.compare_tip"))
            .on_click(cx.listener(move |view, _, _, cx| view.emit_event(event.clone(), cx)));
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.sm))
            .child(section_heading(
                theme,
                "practice-gap-title",
                tr!(language, "practice.gap.title"),
            ))
            .child(button.render(cx))
    }

    fn comparison(&self) -> Option<&GameComparison> {
        self.state.as_ref().map(|state| &state.comparison)
    }

    fn gap_source(&self, language: Language) -> Option<String> {
        match self.comparison()? {
            GameComparison::None => None,
            GameComparison::Running => Some(tr!(language, "practice.gap.comparing").to_owned()),
            GameComparison::Done { database } => Some(tr_args!(
                language,
                "practice.gap.compared",
                "name" => database
            )),
        }
    }

    fn render_gap_section(&self, max_rows: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let count = self.state.as_ref().map_or(0, |state| state.gaps.gaps.len());
        let section = div()
            .id("practice-gap-section")
            .debug_selector(|| "practice-gap-section".to_owned())
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .gap(px(theme.spacing.xs))
            .child(self.render_gap_heading(cx))
            .children(
                self.gap_source(language)
                    .map(|text| muted_status("practice-gap-source", theme, text)),
            );
        if count == 0 {
            return section.child(empty_text(
                "practice-gap-empty",
                theme,
                tr!(language, "practice.gap.empty"),
            ));
        }
        let rows = cx.processor(|view, index: usize, _, cx| view.render_gap_row(index, cx));
        section.child(
            div()
                .id("practice-gap-list-box")
                .debug_selector(|| "practice-gap-list-box".to_owned())
                .relative()
                .flex_none()
                .min_w_0()
                .w_full()
                .h(px(count.min(max_rows) as f32 * GAP_ROW_HEIGHT))
                .child(list(self.gap_list.clone(), rows).size_full()),
        )
    }

    pub(super) fn render_gap_row(&self, row: usize, cx: &mut Context<Self>) -> AnyElement {
        let language = Language::current(cx);
        let data = self.state.as_ref().and_then(|state| {
            let gap = state.gaps.gaps.get(row)?;
            Some((
                gap_label(language, PieceNames::current(cx), gap),
                gap.position.clone(),
            ))
        });
        let Some((label, position)) = data else {
            return div().id("practice-gap-missing").into_any_element();
        };
        ListRow::new(format!("practice-gap-{row}"), label, false)
            .on_click(cx.listener(move |view, _, _, cx| {
                view.emit_event(PracticeOpeningsEvent::OpenPosition(position.clone()), cx);
            }))
            .render(cx)
            .into_any_element()
    }
}

fn gap_label(language: Language, names: PieceNames, gap: &CoverageGap) -> String {
    let line = line_text(language, names, &gap.line);
    if let Some(games) = gap.games {
        tr_args!(
            language,
            "practice.gap.row_games",
            "line" => line,
            "games" => format_integer(language, games as i64)
        )
    } else {
        tr_args!(language, "practice.gap.row", "line" => line)
    }
}

fn difficult_label(language: Language, names: PieceNames, item: &DifficultLine) -> String {
    let line = line_text(language, names, &item.line);
    let difficulty = format_number(language, item.difficulty, 1);
    tr_args!(
        language,
        "practice.difficult.row",
        "line" => line,
        "mistakes" => format_integer(language, i64::from(item.mistakes)),
        "lapses" => format_integer(language, i64::from(item.lapses)),
        "difficulty" => difficulty
    )
}

fn section_heading(theme: Theme, id: &'static str, text: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Heading)
        .aria_level(3)
        .aria_label(text.to_owned())
        .text_size(px(theme.text.md))
        .font_weight(gpui::FontWeight::SEMIBOLD)
        .text_color(theme.palette.text)
        .child(text)
}

fn empty_text(id: &'static str, theme: Theme, text: &'static str) -> Stateful<Div> {
    muted_status(id, theme, text.to_owned())
}

fn muted_status(id: &'static str, theme: Theme, text: String) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::Status)
        .aria_label(text.clone())
        .text_size(px(theme.text.sm))
        .text_color(theme.palette.muted_text)
        .child(text)
}
