//! Rating range, searchable theme list and filter application.

use gpui::{Context, Role, Stateful, div, prelude::*, px};
use kingfisher_app::solve_puzzles::PuzzleSnapshot;

use super::SolvePuzzlesView;
use super::render_exhausted::describe_filter;
use crate::apply_theme::{Button, ButtonKind, Checkbox, Theme};
use crate::translate_text::{Language, tr, tr_args};

impl SolvePuzzlesView {
    pub(super) fn render_filter(
        &self,
        snapshot: &PuzzleSnapshot,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let language = Language::current(cx);
        let summary = describe_filter(language, &snapshot.filter);
        let mut panel = div()
            .id("solve-filter-panel")
            .debug_selector(|| "solve-filter-panel".to_owned())
            .role(Role::Group)
            .aria_label(tr!(language, "solve.filter.label"))
            .aria_description(summary.clone())
            .flex()
            .flex_col()
            .gap(px(theme.spacing.xs))
            .w_full()
            .min_w_0()
            .p(px(theme.spacing.xs))
            .rounded(px(theme.radius.sm))
            .border_1()
            .border_color(theme.palette.border)
            .bg(theme.palette.background)
            .child(
                div()
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.text)
                    .child(tr!(language, "solve.filter.title")),
            )
            .child(
                div()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(summary),
            );
        if !self.filter_open {
            return panel;
        }
        panel = panel
            .child(self.render_rating_inputs(language, cx))
            .child(self.theme_search.clone())
            .child(self.render_theme_list(snapshot, language, cx))
            .child(self.render_filter_footer(snapshot, language, cx));
        panel
    }

    fn render_rating_inputs(
        &self,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let min = div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .flex_1()
            .min_w(px(90.0))
            .child(
                div()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "solve.filter.min.label")),
            )
            .child(self.min_input.clone());
        let max = div()
            .flex()
            .flex_col()
            .gap(px(2.0))
            .flex_1()
            .min_w(px(90.0))
            .child(
                div()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "solve.filter.max.label")),
            )
            .child(self.max_input.clone());
        div()
            .id("solve-rating-inputs")
            .flex()
            .items_end()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(min)
            .child(max)
    }

    fn render_theme_list(
        &self,
        snapshot: &PuzzleSnapshot,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let query = self.theme_query.trim().to_lowercase();
        let themes = snapshot
            .info
            .as_ref()
            .map(|info| info.themes.as_slice())
            .unwrap_or(&[]);
        let mut list = theme_list_shell(language, cx);
        let mut shown = 0_usize;
        for (index, theme_count) in themes.iter().enumerate() {
            let label = theme_label(language, &theme_count.name);
            let search_text = format!("{} {}", theme_count.name, label).to_lowercase();
            if !query.is_empty() && !search_text.contains(&query) {
                continue;
            }
            shown += 1;
            let name = theme_count.name.clone();
            let checked = self.selected_themes.iter().any(|item| item == &name);
            let label = tr_args!(
                language,
                "solve.filter.theme_option",
                "name" => label,
                "count" => theme_count.count.to_string()
            );
            list = list.child(theme_checkbox(
                ThemeCheckbox {
                    index,
                    name,
                    label,
                    checked,
                },
                cx,
            ));
        }
        if shown == 0 {
            list = list.child(
                div()
                    .id("solve-theme-empty")
                    .text_size(px(theme.text.sm))
                    .text_color(theme.palette.muted_text)
                    .child(tr!(language, "solve.filter.themes.empty")),
            );
        }
        list
    }

    pub(super) fn set_theme(&mut self, name: &str, checked: bool, cx: &mut Context<Self>) {
        self.selected_themes.retain(|item| item != name);
        if checked {
            self.selected_themes.push(name.to_owned());
        }
        cx.notify();
    }

    fn render_filter_footer(
        &self,
        snapshot: &PuzzleSnapshot,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = Theme::current(cx);
        let apply = Button::new(
            "solve-filter-apply",
            tr!(language, "solve.filter.apply"),
            ButtonKind::Primary,
        )
        .on_click(cx.listener(|view, _, _, cx| view.apply_filter_from_fields(cx)))
        .render(cx);
        let mut footer = div()
            .id("solve-filter-footer")
            .flex()
            .items_center()
            .justify_between()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(
                div()
                    .text_size(px(theme.text.xs))
                    .text_color(theme.palette.muted_text)
                    .child(tr_args!(
                        language,
                        "solve.filter.selected",
                        "count" => self.selected_themes.len().to_string(),
                        "of" => snapshot
                            .info
                            .as_ref()
                            .map(|info| info.themes.len())
                            .unwrap_or(0)
                            .to_string()
                    )),
            )
            .child(apply);
        if self.filter_error.is_some() {
            let text = tr!(language, "solve.filter.invalid");
            footer = footer.child(
                div()
                    .id("solve-filter-error")
                    .role(Role::Alert)
                    .aria_label(text)
                    .text_color(theme.palette.danger)
                    .text_size(px(theme.text.xs))
                    .child(text),
            );
        }
        footer
    }
}

struct ThemeCheckbox {
    index: usize,
    name: String,
    label: String,
    checked: bool,
}

fn theme_list_shell(language: Language, cx: &mut Context<SolvePuzzlesView>) -> Stateful<gpui::Div> {
    let theme = Theme::current(cx);
    div()
        .id("solve-theme-list")
        .debug_selector(|| "solve-theme-list".to_owned())
        .role(Role::Group)
        .aria_label(tr!(language, "solve.filter.themes.label"))
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .max_h(px(190.0))
        .overflow_y_scroll()
}

fn theme_checkbox(row: ThemeCheckbox, cx: &mut Context<SolvePuzzlesView>) -> Stateful<gpui::Div> {
    let weak = cx.weak_entity();
    Checkbox::new(format!("solve-theme-{}", row.index), row.label, row.checked)
        .on_toggle(move |next, _, app| {
            let name = row.name.clone();
            drop(weak.update(app, |view, cx| view.set_theme(&name, next, cx)));
        })
        .render(cx)
}

pub(super) fn theme_label(language: Language, theme: &str) -> String {
    let key = theme.to_ascii_lowercase();
    let translated = match key.as_str() {
        "mate" => Some(tr!(language, "solve.theme.mate")),
        "matein1" => Some(tr!(language, "solve.theme.mate_in_1")),
        "matein2" => Some(tr!(language, "solve.theme.mate_in_2")),
        "fork" => Some(tr!(language, "solve.theme.fork")),
        "pin" => Some(tr!(language, "solve.theme.pin")),
        "skewer" => Some(tr!(language, "solve.theme.skewer")),
        "discoveredattack" => Some(tr!(language, "solve.theme.discovered_attack")),
        "doublecheck" => Some(tr!(language, "solve.theme.double_check")),
        "sacrifice" => Some(tr!(language, "solve.theme.sacrifice")),
        "endgame" => Some(tr!(language, "solve.theme.endgame")),
        "middlegame" => Some(tr!(language, "solve.theme.middlegame")),
        "opening" => Some(tr!(language, "solve.theme.opening")),
        "promotion" => Some(tr!(language, "solve.theme.promotion")),
        "underpromotion" => Some(tr!(language, "solve.theme.under_promotion")),
        "enpassant" => Some(tr!(language, "solve.theme.en_passant")),
        "castling" => Some(tr!(language, "solve.theme.castling")),
        "zugzwang" => Some(tr!(language, "solve.theme.zugzwang")),
        "defensivemove" => Some(tr!(language, "solve.theme.defensive_move")),
        "quietmove" => Some(tr!(language, "solve.theme.quiet_move")),
        "backrankmate" => Some(tr!(language, "solve.theme.back_rank_mate")),
        "smotheredmate" => Some(tr!(language, "solve.theme.smothered_mate")),
        _ => None,
    };
    translated
        .map(str::to_owned)
        .unwrap_or_else(|| humanize_theme(theme))
}

fn humanize_theme(theme: &str) -> String {
    let mut spaced = String::new();
    let chars: Vec<char> = theme.chars().collect();
    for (index, ch) in chars.iter().copied().enumerate() {
        if ch == '_' || ch == '-' {
            spaced.push(' ');
            continue;
        }
        if index > 0 {
            let previous = chars.get(index - 1).copied().unwrap_or(' ');
            let camel = previous.is_ascii_lowercase() && ch.is_ascii_uppercase();
            let digit = previous.is_ascii_alphabetic() != ch.is_ascii_alphabetic();
            if camel || digit {
                spaced.push(' ');
            }
        }
        spaced.push(ch);
    }
    spaced
        .split_whitespace()
        .map(|word| {
            if word.chars().all(|ch| ch.is_ascii_digit()) {
                word.to_owned()
            } else {
                let mut chars = word.chars();
                match chars.next() {
                    Some(first) => format!(
                        "{}{}",
                        first.to_ascii_uppercase(),
                        chars.as_str().to_ascii_lowercase()
                    ),
                    None => String::new(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}
