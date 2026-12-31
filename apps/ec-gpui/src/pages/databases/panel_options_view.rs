//! Options tab of the Database panel, one form for each source.

use crate::Workspace;
use crate::i18n::text as t;
use crate::text_input::TextField;
use crate::theme;
use crate::ui::{icon, option_chip, segment, segment_group};
use ec_accounts::{LichessGameSpeed, LichessRating, PlayerColor};
use ec_db::Sides;
use gpui::{Context, Div, ElementId, Entity, Role, Stateful, div, prelude::*, px};

impl Workspace {
    pub(super) fn panel_local_options(&self, cx: &mut Context<Self>) -> Div {
        let fields = &self.databases.panel_fields;
        form(12.)
            .child(
                field_row()
                    .child(labeled_field("Player 1", &fields.local_player1))
                    .child(labeled_field("Player 2", &fields.local_player2)),
            )
            .child(
                field_row()
                    .child(elo_fields(
                        "Player 1 ELO",
                        &fields.local_elo1_min,
                        &fields.local_elo1_max,
                    ))
                    .child(elo_fields(
                        "Player 2 ELO",
                        &fields.local_elo2_min,
                        &fields.local_elo2_max,
                    )),
            )
            .child(labeled_field("Tournament / Event", &fields.local_event))
            .child(
                field_row()
                    .child(labeled_field("From", &fields.local_from))
                    .child(labeled_field("To", &fields.local_to)),
            )
            .child(group("Sides", 4.).child(self.panel_sides_chips(cx)))
            .child(group("Result", 4.).child(self.panel_result_chips(cx)))
    }

    fn panel_sides_chips(&self, cx: &mut Context<Self>) -> Div {
        let mut row = chip_row();
        for (id, label, sides) in [
            ("db-panel-local-sides-white", "White", Sides::WhiteBlack),
            ("db-panel-local-sides-black", "Black", Sides::BlackWhite),
            ("db-panel-local-sides-any", "Any", Sides::Any),
        ] {
            let selected = self.databases.panel.local.sides == sides;
            let chip = option_chip(id, t(label), selected).debug_selector(move || id.into());
            row = row.child(chip.on_click(cx.listener(move |view, _, _, cx| {
                let sides = sides.clone();
                view.database_panel_set_local_options(|options| options.sides = sides, cx);
            })));
        }
        row
    }

    fn panel_result_chips(&self, cx: &mut Context<Self>) -> Div {
        let mut row = chip_row();
        for (id, label, value) in [
            ("db-panel-local-result-any", "Any", None),
            ("db-panel-local-result-white", "White wins", Some("1-0")),
            ("db-panel-local-result-black", "Black wins", Some("0-1")),
            ("db-panel-local-result-draw", "Draw", Some("1/2-1/2")),
        ] {
            let selected = self.databases.panel.local.outcome.as_deref() == value;
            let chip = option_chip(id, t(label), selected).debug_selector(move || id.into());
            row = row.child(chip.on_click(cx.listener(move |view, _, _, cx| {
                view.database_panel_set_outcome(value.map(str::to_string), cx);
            })));
        }
        row
    }

    pub(super) fn panel_lichess_options(&self, cx: &mut Context<Self>) -> Div {
        let fields = &self.databases.panel_fields;
        form(14.)
            .child(group("Time control", 6.).child(self.panel_speed_chips(cx)))
            .child(group("Average rating", 6.).child(self.panel_rating_chips(cx)))
            .child(
                field_row()
                    .child(labeled_field("Since", &fields.lichess_since))
                    .child(labeled_field("Until", &fields.lichess_until)),
            )
            .child(
                field_row()
                    .child(labeled_field("Player", &fields.lichess_player))
                    .child(
                        group("Color", 3.)
                            .w(px(170.))
                            .flex_none()
                            .child(self.panel_color_control(cx)),
                    ),
            )
    }

    fn panel_speed_chips(&self, cx: &mut Context<Self>) -> Div {
        let speeds = self.databases.panel_options.lichess.speeds.as_deref();
        let mut row = chip_row();
        for (index, speed) in LichessGameSpeed::ALL.into_iter().enumerate() {
            let selected = speeds.is_some_and(|speeds| speeds.contains(&speed));
            let (label, icon_name) = speed_label(speed);
            let color = if selected {
                theme::text_bright()
            } else {
                theme::dimmed()
            };
            let chip = toggle_chip(("db-panel-speed", index), label.into(), selected)
                .debug_selector(move || format!("db-panel-speed-{}", speed.as_str()))
                .min_w(px(78.))
                .child(icon(icon_name, 16., color))
                .child(label);
            row = row.child(chip.on_click(cx.listener(move |view, _, _, cx| {
                view.database_panel_toggle_speed(speed, cx);
            })));
        }
        row
    }

    fn panel_rating_chips(&self, cx: &mut Context<Self>) -> Div {
        let ratings = self.databases.panel_options.lichess.ratings.as_deref();
        let mut row = chip_row();
        for rating in LichessRating::ALL {
            let selected = ratings.is_some_and(|ratings| ratings.contains(&rating));
            let value = rating.as_u32();
            // Lichess calls its lowest group 0; it starts at 400.
            let label = if value == 0 { 400 } else { value }.to_string();
            let id = ("db-panel-rating", value as usize);
            let chip = toggle_chip(id, label.clone(), selected)
                .debug_selector(move || format!("db-panel-rating-{value}"))
                .min_w(px(46.))
                .child(label);
            row = row.child(chip.on_click(cx.listener(move |view, _, _, cx| {
                view.database_panel_toggle_rating(rating, cx);
            })));
        }
        row
    }

    fn panel_color_control(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let selected = self.databases.panel_options.lichess.color;
        let selected = selected.unwrap_or(PlayerColor::White);
        segment_group(
            [
                ("db-panel-color-white", "White", PlayerColor::White),
                ("db-panel-color-black", "Black", PlayerColor::Black),
            ]
            .map(|(id, label, color)| {
                segment(id, label, color == selected)
                    .debug_selector(move || id.into())
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.database_panel_set_color(color, cx);
                    }))
            }),
        )
    }

    pub(super) fn panel_masters_options(&self) -> Div {
        let fields = &self.databases.panel_fields;
        form(14.).child(
            field_row()
                .child(labeled_field("Since", &fields.masters_since))
                .child(labeled_field("Until", &fields.masters_until)),
        )
    }
}

fn speed_label(speed: LichessGameSpeed) -> (&'static str, &'static str) {
    match speed {
        LichessGameSpeed::UltraBullet => (t("UltraBullet"), "chevrons-right"),
        LichessGameSpeed::Bullet => (t("Bullet"), "chevron-right"),
        LichessGameSpeed::Blitz => (t("Blitz"), "flame"),
        LichessGameSpeed::Rapid => (t("Rapid"), "hourglass-high"),
        LichessGameSpeed::Classical => (t("Classical"), "clock-hour-4"),
        LichessGameSpeed::Correspondence => (t("Correspondence"), "send"),
    }
}

fn form(gap: f32) -> Div {
    div().flex().flex_col().gap(px(gap)).w_full().min_w_0()
}

fn field_row() -> Div {
    div()
        .flex()
        .flex_wrap()
        .content_start()
        .items_end()
        .gap(px(8.))
}

fn chip_row() -> Div {
    div()
        .flex()
        .flex_wrap()
        .content_start()
        .items_center()
        .gap(px(4.))
}

/// A column that starts with its label.
fn group(label: &'static str, gap: f32) -> Div {
    div().flex().flex_col().gap(px(gap)).child(
        div()
            .whitespace_nowrap()
            .truncate()
            .text_size(px(theme::scaled_font(theme::FONT_XS)))
            .text_color(theme::dimmed())
            .child(t(label)),
    )
}

fn labeled_field(label: &'static str, field: &Entity<TextField>) -> Div {
    group(label, 3.)
        .flex_1()
        .min_w(px(120.))
        .child(field.clone())
}

fn elo_fields(label: &'static str, min: &Entity<TextField>, max: &Entity<TextField>) -> Div {
    group(label, 3.).flex_1().min_w(px(200.)).child(
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(div().flex_1().min_w_0().child(min.clone()))
            .child(div().flex_1().min_w_0().child(max.clone())),
    )
}

/// A chip that can be selected together with others. The caller adds its
/// content; `label` is only read out.
fn toggle_chip(id: impl Into<ElementId>, label: String, selected: bool) -> Stateful<Div> {
    let (border, background, text) = if selected {
        (theme::primary(), theme::primary(), theme::text_bright())
    } else {
        (theme::border(), theme::surface(), theme::text())
    };
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .aria_selected(selected)
        .tab_index(0)
        .focus(|s| s.border_1().border_color(theme::focus_ring()))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .h(px(30.))
        .px(px(6.))
        .rounded(px(theme::RADIUS_XS))
        .border_1()
        .border_color(border)
        .bg(background)
        .text_size(px(theme::scaled_font(theme::FONT_SM)))
        .text_color(text)
        .cursor_pointer()
        .when(!selected, |d| {
            d.hover(|style| style.bg(theme::surface_hover()))
        })
}
