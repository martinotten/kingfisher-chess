//! The filter of the online explorer: a button that opens it and its controls.

use gpui::{Context, Div, Entity, IntoElement, Role, Stateful, div, prelude::*, px};
use kingfisher_app::explore_online::{GameSpeed, OnlineSource, PlayerColor, Rating};

use super::ExploreOnlineView;
use crate::apply_theme::{Button, ButtonKind, Checkbox, Theme};
use crate::enter_text::TextInputView;
use crate::translate_text::{Language, tr};

fn speed_name(language: Language, speed: GameSpeed) -> &'static str {
    match speed {
        GameSpeed::UltraBullet => tr!(language, "online.speed.ultra_bullet"),
        GameSpeed::Bullet => tr!(language, "online.speed.bullet"),
        GameSpeed::Blitz => tr!(language, "online.speed.blitz"),
        GameSpeed::Rapid => tr!(language, "online.speed.rapid"),
        GameSpeed::Classical => tr!(language, "online.speed.classical"),
        GameSpeed::Correspondence => tr!(language, "online.speed.correspondence"),
    }
}

/// The ratings of a group, for example `1600–1799`.
fn rating_name(rating: Rating) -> String {
    let lowest = rating.lowest();
    let next = Rating::ALL.into_iter().find(|next| next.lowest() > lowest);
    match next {
        Some(next) => format!("{lowest}–{}", next.lowest() - 1),
        None => format!("{lowest}+"),
    }
}

impl ExploreOnlineView {
    pub(super) fn render_filter(
        &self,
        language: Language,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let toggle = Button::new(
            "online-filter-toggle",
            tr!(language, "online.filter.title"),
            ButtonKind::Secondary,
        )
        .on_click(cx.listener(|view, _, _, cx| {
            view.filter_open = !view.filter_open;
            cx.notify();
        }))
        .render(cx)
        .aria_expanded(self.filter_open);
        let panel = div()
            .id("online-filter")
            .role(Role::Group)
            .aria_label(tr!(language, "online.filter.title"))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(theme.spacing.sm))
            .w_full()
            .min_w_0()
            .child(toggle);
        if !self.filter_open {
            return panel;
        }
        let panel = panel.child(self.render_years(theme));
        if self.source == OnlineSource::Masters {
            return panel;
        }
        panel
            .child(self.render_speeds(language, cx))
            .child(self.render_player(language, cx))
            .when(self.filter.player.is_empty(), |panel| {
                panel.child(self.render_ratings(language, cx))
            })
    }

    fn render_years(&self, theme: Theme) -> Div {
        div()
            .flex()
            .items_start()
            .gap(px(theme.spacing.sm))
            .w_full()
            .child(field("online-from-year", &self.fields.from_year))
            .child(field("online-to-year", &self.fields.to_year))
    }

    fn render_speeds(&self, language: Language, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let boxes = GameSpeed::ALL
            .into_iter()
            .enumerate()
            .map(|(index, speed)| {
                let chosen = self.filter.speeds.contains(&speed);
                let id = format!("online-speed-{index}");
                Checkbox::new(id, speed_name(language, speed), chosen)
                    .on_toggle(cx.processor(move |view, _, _, cx| {
                        view.change_filter(|filter| filter.toggle_speed(speed), cx);
                    }))
                    .render(cx)
            });
        let boxes: Vec<_> = boxes.collect();
        choices(tr!(language, "online.filter.speeds"), theme, boxes)
    }

    fn render_ratings(&self, language: Language, cx: &mut Context<Self>) -> Stateful<Div> {
        let theme = Theme::current(cx);
        let boxes = Rating::ALL.into_iter().enumerate().map(|(index, rating)| {
            let chosen = self.filter.ratings.contains(&rating);
            Checkbox::new(
                format!("online-rating-{index}"),
                rating_name(rating),
                chosen,
            )
            .on_toggle(cx.processor(move |view, _, _, cx| {
                view.change_filter(|filter| filter.toggle_rating(rating), cx);
            }))
            .render(cx)
        });
        let boxes: Vec<_> = boxes.collect();
        choices(tr!(language, "online.filter.ratings"), theme, boxes)
    }

    fn render_player(&self, language: Language, cx: &mut Context<Self>) -> Div {
        let theme = Theme::current(cx);
        let side = |id, label, color| {
            let chosen = self.filter.color == color;
            let kind = if chosen {
                ButtonKind::Primary
            } else {
                ButtonKind::Secondary
            };
            Button::new(id, label, kind)
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.change_filter(|filter| filter.color = color, cx);
                }))
                .render(cx)
                .aria_selected(chosen)
        };
        let white = tr!(language, "practice.color.white");
        let black = tr!(language, "practice.color.black");
        let sides = [
            side("online-player-white", white, PlayerColor::White),
            side("online-player-black", black, PlayerColor::Black),
        ];
        div()
            .flex()
            .items_start()
            .gap(px(theme.spacing.xs))
            .w_full()
            .child(field("online-player", &self.fields.player))
            .when(!self.filter.player.is_empty(), |row| row.children(sides))
    }
}

fn field(id: &'static str, input: &Entity<TextInputView>) -> Div {
    div()
        .debug_selector(move || id.to_owned())
        .flex_1()
        .min_w_0()
        .child(input.clone())
}

fn choices(label: &'static str, theme: Theme, boxes: Vec<impl IntoElement>) -> Stateful<Div> {
    div()
        .id(label)
        .role(Role::Group)
        .aria_label(label)
        .flex()
        .flex_col()
        .gap(px(theme.spacing.xs))
        .w_full()
        .child(
            div()
                .text_size(px(theme.text.xs))
                .text_color(theme.palette.muted_text)
                .child(label),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap_x(px(theme.spacing.md))
                .gap_y(px(theme.spacing.xs))
                .children(boxes),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rating_groups_are_named_by_both_ends() {
        assert_eq!(rating_name(Rating::ALL[0]), "0–999");
        assert_eq!(rating_name(Rating::ALL[4]), "1600–1799");
        assert_eq!(rating_name(Rating::ALL[7]), "2200–2499");
        assert_eq!(rating_name(Rating::ALL[8]), "2500+");
    }
}
