//! Tracks the options an engine session already received and sends only diffs.

use std::collections::BTreeMap;

use crate::run_engine::{EngineDescription, EngineOption, OptionValue};

#[derive(Default)]
pub(super) struct SentOptions {
    values: BTreeMap<String, OptionValue>,
}

pub(super) struct OptionPlan {
    pub(super) commands: Vec<OptionValue>,
    next: BTreeMap<String, OptionValue>,
}

impl SentOptions {
    pub(super) fn plan(
        &self,
        description: &EngineDescription,
        wanted: &[OptionValue],
    ) -> OptionPlan {
        let requested = requested_options(wanted);
        let mut plan = OptionPlan {
            commands: Vec::new(),
            next: BTreeMap::new(),
        };
        for (key, value) in &requested {
            if self.values.get(key) != Some(value) {
                plan.commands.push(value.clone());
            }
            plan.next.insert(key.clone(), value.clone());
        }
        add_resets(self, description, &requested, &mut plan);
        plan
    }

    pub(super) fn commit(&mut self, plan: OptionPlan) {
        self.values = plan.next;
    }
}

fn requested_options(wanted: &[OptionValue]) -> BTreeMap<String, OptionValue> {
    let mut requested = BTreeMap::new();
    for option in wanted {
        requested.insert(option.name().to_ascii_lowercase(), option.clone());
    }
    requested
}

fn add_resets(
    sent: &SentOptions,
    description: &EngineDescription,
    requested: &BTreeMap<String, OptionValue>,
    plan: &mut OptionPlan,
) {
    for (key, value) in &sent.values {
        if requested.contains_key(key) {
            continue;
        }
        let Some(option) = description
            .options
            .iter()
            .find(|option| option.name().eq_ignore_ascii_case(key))
        else {
            continue;
        };
        let Some(default) = default_value(option) else {
            continue;
        };
        if &default != value {
            plan.commands.push(default.clone());
        }
        plan.next.insert(key.clone(), default);
    }
}

fn default_value(option: &EngineOption) -> Option<OptionValue> {
    let name = option.name().to_string();
    match option {
        EngineOption::Check { default, .. } => Some(OptionValue::Check {
            name,
            value: *default,
        }),
        EngineOption::Spin { default, .. } => Some(OptionValue::Spin {
            name,
            value: *default,
        }),
        EngineOption::Combo { default, .. } => Some(OptionValue::Combo {
            name,
            value: default.clone(),
        }),
        EngineOption::String { default, .. } => Some(OptionValue::String {
            name,
            value: default.clone(),
        }),
        EngineOption::Button { .. } => None,
    }
}
