//! One condition of the Advanced Search: the rules that a position has to
//! match. In the ordered modes each condition is a step.

use super::scoutfish_rule::{RuleAt, ShownRule, tool_button};
use super::widgets::{dimmed_text, with_selector};
use super::{ScoutfishModalState, icon_mini_button, mini_button};
use crate::Workspace;
use crate::i18n::text as t;
use crate::theme;
use ec_db::scoutfish::{
    ConditionRule, ConditionRuleType, ScoutfishCondition, get_available_rule_types,
    get_duplicate_rule_types,
};
use gpui::{Context, Div, Stateful, div, prelude::*, px};

pub(super) struct ShownCondition<'a> {
    pub(super) modal: &'a ScoutfishModalState,
    pub(super) condition: &'a ScoutfishCondition,
    pub(super) index: usize,
    /// Whether the condition is a step of an ordered mode.
    pub(super) ordered: bool,
    pub(super) removable: bool,
}

impl ShownCondition<'_> {
    fn collapsed(&self) -> bool {
        self.ordered && self.modal.collapsed.contains(&self.condition.id)
    }

    /// The rules of a collapsed condition, or else how many there are.
    fn caption(&self) -> String {
        let rules = &self.condition.rules;
        if self.collapsed() {
            let rules: Vec<String> = rules.iter().map(rule_summary).collect();
            return rules.join(" · ");
        }
        let count = rules.len();
        let unit = if count == 1 { t("rule") } else { t("rules") };
        format!("{count} {unit}")
    }
}

fn rule_summary(rule: &ConditionRule) -> String {
    let label = rule.rule_type.label();
    let quiet = rule.values.first().is_none_or(|value| value.is_empty());
    let value = if rule.rule_type == ConditionRuleType::Captured && quiet {
        t("Quiet move").to_string()
    } else {
        rule.values.join(" / ")
    };
    if value.is_empty() {
        label.to_string()
    } else {
        format!("{label}: {value}")
    }
}

impl Workspace {
    pub(super) fn scoutfish_condition_card(
        &self,
        shown: &ShownCondition,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = format!("scoutfish-condition-{}", shown.index);
        let border = if shown.ordered {
            theme::primary_5()
        } else {
            theme::success()
        };
        let card = with_selector(div().id(id.clone()), id)
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(8.))
            .rounded(px(theme::RADIUS_SM))
            .border_1()
            .border_color(border)
            .bg(theme::surface())
            .child(condition_header(shown, cx));
        if shown.collapsed() {
            return card;
        }
        let rules = &shown.condition.rules;
        let available = get_available_rule_types(rules);
        let duplicates = get_duplicate_rule_types(rules);
        card.children(rules.iter().enumerate().map(|(index, rule)| {
            let rule = ShownRule {
                modal: shown.modal,
                condition_id: &shown.condition.id,
                at: RuleAt {
                    condition: shown.index,
                    rule: index,
                },
                rule,
                duplicate: duplicates.contains(&rule.rule_type),
                available: &available,
                removable: rules.len() > 1,
            };
            self.scoutfish_rule_editor(&rule, cx)
        }))
    }
}

fn condition_header(shown: &ShownCondition, cx: &mut Context<Workspace>) -> Div {
    let title = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .min_w_0()
        .when(shown.ordered, |d| d.child(step_badge(shown.index + 1)))
        .child(dimmed_text(shown.caption()).min_w_0().truncate());
    let actions = div()
        .flex()
        .items_center()
        .gap(px(4.))
        .when(!shown.collapsed(), |d| d.child(add_rule_button(shown, cx)))
        .when(shown.ordered, |d| d.child(collapse_button(shown, cx)))
        .when(shown.removable, |d| d.child(remove_button(shown.index, cx)));
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(6.))
        .child(title)
        .child(actions)
        .when(shown.ordered, |d| d.child(move_buttons(shown.index, cx)))
}

fn step_badge(step: usize) -> Div {
    dimmed_text(format!("{} {step}", t("Step")))
        .px(px(6.))
        .py(px(2.))
        .rounded(px(theme::RADIUS_SM))
        .bg(theme::primary_light())
        .font_weight(theme::WEIGHT_BOLD)
        .text_color(theme::primary_light_text())
}

fn add_rule_button(shown: &ShownCondition, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let index = shown.index;
    let label = format!("+ {}", t("Add rule"));
    let button = mini_button(label, format!("scoutfish-add-rule-{index}"), false, false);
    if get_available_rule_types(&shown.condition.rules).is_empty() {
        return button.opacity(0.4);
    }
    button.on_click(cx.listener(move |view, _, _, cx| view.scoutfish_add_rule(index, cx)))
}

fn collapse_button(shown: &ShownCondition, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let (icon, label) = if shown.collapsed() {
        ("chevron-right", "Expand")
    } else {
        ("chevron-down", "Collapse")
    };
    let id = shown.condition.id.clone();
    tool_button(format!("scoutfish-collapse-{}", shown.index), icon, label).on_click(cx.listener(
        move |view, _, _, cx| {
            view.scoutfish_toggle_collapse(&id, cx);
        },
    ))
}

fn remove_button(index: usize, cx: &mut Context<Workspace>) -> Stateful<Div> {
    let id = format!("scoutfish-remove-condition-{index}");
    tool_button(id, "trash", "Remove condition").on_click(cx.listener(move |view, _, _, cx| {
        view.scoutfish_remove_condition(index, cx);
    }))
}

fn move_buttons(index: usize, cx: &mut Context<Workspace>) -> Div {
    let button = |icon: &'static str, label: &'static str, id: String| {
        icon_mini_button(icon, t(label).to_string(), id, false, false, true)
    };
    let up = button(
        "arrow-up-right",
        "Move step up",
        format!("scoutfish-step-up-{index}"),
    );
    let up = if index == 0 {
        up.opacity(0.4)
    } else {
        up.on_click(cx.listener(move |view, _, _, cx| {
            view.scoutfish_move_condition(index, -1, cx);
        }))
    };
    let down = button(
        "arrow-down-right",
        "Move step down",
        format!("scoutfish-step-down-{index}"),
    )
    .on_click(cx.listener(move |view, _, _, cx| {
        view.scoutfish_move_condition(index, 1, cx);
    }));
    div()
        .flex()
        .items_center()
        .gap(px(2.))
        .child(up)
        .child(down)
}
