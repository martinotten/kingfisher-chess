//! One rule of an Advanced Search condition: its type and the editor for its
//! values.

use super::fen_widget::{FenEdit, FenWidget};
use super::widgets::with_selector;
use super::{ScoutfishModalState, fen_editor, mini_button};
use crate::Workspace;
use crate::i18n::text as t;
use crate::theme;
use crate::ui::{icon, icon_button};
use ec_db::scoutfish::{ConditionRule, ConditionRuleType, STM_OPTIONS};
use gpui::{Context, Div, Role, Stateful, div, prelude::*, px};
use std::fmt;

/// Position of a rule in the query. Element ids end with it.
#[derive(Clone, Copy)]
pub(super) struct RuleAt {
    pub(super) condition: usize,
    pub(super) rule: usize,
}

impl fmt::Display for RuleAt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{}", self.condition, self.rule)
    }
}

pub(super) struct ShownRule<'a> {
    pub(super) modal: &'a ScoutfishModalState,
    pub(super) condition_id: &'a str,
    pub(super) at: RuleAt,
    pub(super) rule: &'a ConditionRule,
    /// Whether another rule of the condition has the same type.
    pub(super) duplicate: bool,
    /// Types that no rule of the condition has yet.
    pub(super) available: &'a [ConditionRuleType],
    pub(super) removable: bool,
}

impl ShownRule<'_> {
    pub(super) fn first_value(&self) -> &str {
        self.rule.values.first().map_or("", String::as_str)
    }

    fn key(&self) -> (String, usize) {
        (self.condition_id.to_string(), self.at.rule)
    }
}

impl Workspace {
    pub(super) fn scoutfish_rule_editor(&self, shown: &ShownRule, cx: &mut Context<Self>) -> Div {
        let menu_open = shown.modal.rule_type_open.as_ref() == Some(&shown.key());
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(6.))
            .border_b_1()
            .border_color(theme::border_subtle())
            .child(rule_header(shown, cx))
            .when(menu_open, |d| d.child(type_menu(shown, cx)))
            .child(self.rule_values_editor(shown, cx))
    }

    fn rule_values_editor(&self, shown: &ShownRule, cx: &mut Context<Self>) -> Div {
        match shown.rule.rule_type {
            ConditionRuleType::Pass => pass_note(),
            ConditionRuleType::SubFen => self.sub_fen_editor(shown, cx),
            ConditionRuleType::Material | ConditionRuleType::Imbalance => {
                super::scoutfish_pieces::piece_counts_editor(shown, cx)
            }
            ConditionRuleType::Moved | ConditionRuleType::Captured => {
                super::scoutfish_pieces::piece_toggles_editor(shown, cx)
            }
            ConditionRuleType::WhiteMove => {
                self.text_values_editor(shown, "e.g. e8=Q, O-O — press Enter to add", cx)
            }
            ConditionRuleType::BlackMove => {
                self.text_values_editor(shown, "e.g. O-O-O, Rac1 — press Enter to add", cx)
            }
            ConditionRuleType::Stm => side_to_move_editor(shown, cx),
        }
    }

    fn text_values_editor(
        &self,
        shown: &ShownRule,
        placeholder: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let key = format!("{}:{}", shown.condition_id, shown.at.rule);
        let values = shown.rule.values.join(", ");
        div().child(self.scoutfish_rule_field(cx, key, placeholder, values))
    }

    fn sub_fen_editor(&self, shown: &ShownRule, cx: &mut Context<Self>) -> Div {
        let at = shown.at;
        let open = shown.modal.open_boards.contains(&shown.key());
        let label = if open {
            t("Hide board")
        } else {
            t("Edit board")
        };
        let condition_id = shown.condition_id.to_string();
        let id = format!("scoutfish-board-toggle-{at}");
        let toggle = mini_button(label.into(), id, open, false).on_click(cx.listener(
            move |view, _, _, cx| {
                view.scoutfish_toggle_board(&condition_id, at.rule, cx);
            },
        ));
        let field = self.text_values_editor(shown, "Type a sub-FEN pattern and press Enter", cx);
        let row = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(field.flex_1().min_w_0())
            .child(toggle);
        let editor = div().flex().flex_col().gap(px(4.)).child(row);
        if !open {
            return editor;
        }
        let widget = FenWidget {
            prefix: "scoutfish-subfen",
            fen: shown.first_value(),
            selected: shown.modal.selected_piece,
            on_edit: move |view: &mut Workspace, edit, cx: &mut Context<Workspace>| {
                view.scoutfish_board_edit(at, edit, cx);
            },
        };
        editor.child(self.fen_editor_widget(&widget, cx))
    }

    fn scoutfish_board_edit(&mut self, at: RuleAt, edit: FenEdit, cx: &mut Context<Self>) {
        match edit {
            FenEdit::Square(square) => {
                self.scoutfish_board_square(at.condition, at.rule, square, cx);
            }
            FenEdit::Select(piece) => self.scoutfish_select_piece(piece, cx),
            FenEdit::Start => self.scoutfish_set_pattern(at, fen_editor::set_start(), cx),
            FenEdit::Empty => self.scoutfish_set_pattern(at, fen_editor::clear_board(), cx),
        }
    }

    /// Replaces the edited pattern and keeps the alternatives after it.
    fn scoutfish_set_pattern(&mut self, at: RuleAt, fen: String, cx: &mut Context<Self>) {
        let mut values = vec![fen];
        if let Some(modal) = &self.databases.scoutfish
            && let Some(condition) = modal.state.conditions.get(at.condition)
            && let Some(rule) = condition.rules.get(at.rule)
        {
            values.extend(rule.values.iter().skip(1).cloned());
        }
        self.scoutfish_set_values(at.condition, at.rule, values, cx);
    }
}

/// A 24 px icon button whose id is also its debug selector.
pub(super) fn tool_button(id: String, icon: &'static str, label: &'static str) -> Stateful<Div> {
    with_selector(icon_button(id.clone(), icon, label, false, 24.), id)
}

/// Sets the rule to `cleared`; faded while there is nothing to clear.
pub(super) fn clear_button(
    shown: &ShownRule,
    editor: &str,
    cleared: &[String],
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let at = shown.at;
    let cleared = cleared.to_vec();
    let id = format!("scoutfish-{editor}-clear-{at}");
    mini_button(t("Clear").into(), id, false, false)
        .when(shown.first_value().is_empty(), |d| d.opacity(0.4))
        .on_click(cx.listener(move |view, _, _, cx| {
            view.scoutfish_set_values(at.condition, at.rule, cleared.clone(), cx);
        }))
}

fn rule_header(shown: &ShownRule, cx: &mut Context<Workspace>) -> Div {
    let at = shown.at;
    let notice = div()
        .text_size(px(theme::scaled_font(theme::FONT_XS)))
        .flex()
        .items_center()
        .gap(px(6.))
        .flex_1()
        .min_w_0();
    let header = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(type_button(shown, cx))
        .child(notice.when(shown.duplicate, |d| {
            d.text_color(theme::danger())
                .child(t("Duplicate rule type"))
        }));
    if !shown.removable {
        return header;
    }
    let remove = tool_button(
        format!("scoutfish-remove-rule-{at}"),
        "trash",
        "Remove rule",
    );
    header.child(remove.on_click(cx.listener(move |view, _, _, cx| {
        view.scoutfish_remove_rule(at.condition, at.rule, cx);
    })))
}

fn type_button(shown: &ShownRule, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let (condition_id, rule_index) = shown.key();
    let label = shown.rule.rule_type.label().to_string();
    let id = format!("scoutfish-rule-type-{}", shown.at);
    let button = mini_button(label, id, false, false)
        .child(icon("chevron-down", 12., theme::dimmed()))
        .on_click(cx.listener(move |view, _, _, cx| {
            view.scoutfish_toggle_rule_type_menu(&condition_id, rule_index, cx);
        }));
    button.when(shown.duplicate, |d| {
        d.border_color(theme::danger()).text_color(theme::danger())
    })
}

fn type_menu(shown: &ShownRule, cx: &mut Context<Workspace>) -> Div {
    let at = shown.at;
    let options = ConditionRuleType::ALL.map(|rule_type| {
        let active = rule_type == shown.rule.rule_type;
        let allowed = active || shown.available.contains(&rule_type);
        let option = type_option(at, rule_type, active);
        if !allowed {
            return option.text_color(theme::placeholder());
        }
        option
            .cursor_pointer()
            .hover(|s| s.bg(theme::surface_hover()))
            .on_click(cx.listener(move |view, _, _, cx| {
                view.scoutfish_set_rule_type(at.condition, at.rule, rule_type, cx);
            }))
    });
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(4.))
        .rounded(px(theme::RADIUS_SM))
        .border_1()
        .border_color(theme::border())
        .bg(theme::surface_deep())
        .children(options)
}

fn type_option(at: RuleAt, rule_type: ConditionRuleType, active: bool) -> Stateful<Div> {
    let id = format!("scoutfish-type-option-{at}-{}", rule_type.as_str());
    with_selector(div().id(id.clone()), id)
        .role(Role::Button)
        .aria_label(rule_type.label())
        .aria_selected(active)
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(8.))
        .py(px(4.))
        .rounded(px(theme::RADIUS_XS))
        .text_size(px(theme::scaled_font(theme::FONT_XS)))
        .text_color(theme::text_bright())
        .when(active, |d| d.bg(theme::primary_light()))
        .child(rule_type.label())
}

fn pass_note() -> Div {
    div()
        .text_size(px(theme::scaled_font(theme::FONT_SM)))
        .text_color(theme::dimmed())
        .italic()
        .child(t("Matches any position"))
}

fn side_to_move_editor(shown: &ShownRule, cx: &mut Context<Workspace>) -> Div {
    let at = shown.at;
    let sides = STM_OPTIONS.map(|(value, label)| {
        let id = format!("scoutfish-stm-{at}-{value}");
        let active = shown.first_value() == value;
        mini_button(t(label).into(), id, active, false).on_click(cx.listener(
            move |view, _, _, cx| {
                view.scoutfish_set_values(at.condition, at.rule, vec![value.into()], cx);
            },
        ))
    });
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .children(sides)
        .child(clear_button(shown, "stm", &[], cx))
}
