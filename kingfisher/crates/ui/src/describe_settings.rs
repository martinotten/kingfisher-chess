//! The shape of a settings section and its rows.
//!
//! The owner of a setting describes its rows and the change each control asks
//! for. The settings page only draws them and hands the change back.

/// One group of settings shown together.
#[derive(Clone, Debug, PartialEq)]
pub struct Section<C> {
    /// Stable identifier, part of the element ids.
    pub id: &'static str,
    /// Visible heading.
    pub title: &'static str,
    /// Short explanation under the heading.
    pub description: &'static str,
    /// The settings from top to bottom.
    pub rows: Vec<Row<C>>,
    /// Changes that together restore the defaults; empty when there are none.
    pub defaults: Vec<C>,
}

impl<C> Section<C> {
    /// Creates an empty section.
    pub fn new(id: &'static str, title: &'static str, description: &'static str) -> Self {
        Self {
            id,
            title,
            description,
            rows: Vec::new(),
            defaults: Vec::new(),
        }
    }

    /// Adds the settings of one owner and the change restoring their defaults.
    pub fn settings<D>(mut self, rows: Vec<Row<D>>, default: D, wrap: fn(D) -> C) -> Self {
        self.rows.extend(rows.into_iter().map(|row| row.map(wrap)));
        self.defaults.push(wrap(default));
        self
    }

    /// Adds rows that hold no value, so there is no default to restore.
    pub fn actions<D>(mut self, rows: Vec<Row<D>>, wrap: fn(D) -> C) -> Self {
        self.rows.extend(rows.into_iter().map(|row| row.map(wrap)));
        self
    }

    /// The rows a lower-case search text finds. The heading finds all of them.
    pub fn find(&self, query: &str) -> Vec<&Row<C>> {
        let whole = contains(self.title, query);
        self.rows
            .iter()
            .filter(|row| whole || row.matches(query))
            .collect()
    }
}

/// One setting inside a section.
#[derive(Clone, Debug, PartialEq)]
pub struct Row<C> {
    /// Stable identifier, part of the element ids.
    pub id: String,
    /// Visible label.
    pub title: &'static str,
    /// Explanation under the label.
    pub description: &'static str,
    /// The control at the end of the row.
    pub control: Control<C>,
}

impl<C> Row<C> {
    /// Creates a row with its control.
    pub fn new(
        id: impl Into<String>,
        title: &'static str,
        description: &'static str,
        control: Control<C>,
    ) -> Self {
        Self {
            id: id.into(),
            title,
            description,
            control,
        }
    }

    fn map<D>(self, wrap: fn(C) -> D) -> Row<D> {
        Row {
            id: self.id,
            title: self.title,
            description: self.description,
            control: self.control.map(wrap),
        }
    }

    fn matches(&self, query: &str) -> bool {
        contains(self.title, query)
            || contains(self.description, query)
            || self.control.matches(query)
    }
}

/// One option of a choice.
#[derive(Clone, Debug, PartialEq)]
pub struct Choice<C> {
    /// Stable identifier, part of the element id.
    pub id: &'static str,
    /// Visible label.
    pub label: &'static str,
    /// Whether this option is in use.
    pub selected: bool,
    /// The change that selects it.
    pub change: C,
}

/// One button of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action<C> {
    /// Stable identifier, part of the element id.
    pub id: &'static str,
    /// Button label.
    pub label: &'static str,
    /// The change the button asks for.
    pub change: C,
}

/// The control of one row.
#[derive(Clone, Debug, PartialEq)]
pub enum Control<C> {
    /// Exactly one of several options.
    Choices(Vec<Choice<C>>),
    /// On or off.
    Toggle {
        /// Current state.
        on: bool,
        /// The change to the other state.
        change: C,
    },
    /// A number with one button for each direction.
    Stepper {
        /// Formatted current value.
        value: String,
        /// The next lower value, or `None` at the lower limit.
        decrease: Option<C>,
        /// The next higher value, or `None` at the upper limit.
        increase: Option<C>,
    },
    /// Action buttons after an optional value such as a folder.
    Buttons {
        /// Current value, empty when there is none to show.
        value: String,
        /// The buttons from left to right.
        buttons: Vec<Action<C>>,
    },
    /// Text without a control, such as a key.
    Text(String),
}

impl<C> Control<C> {
    /// One button after an optional value.
    pub fn button(value: String, label: &'static str, change: C) -> Self {
        let id = "change";
        let buttons = vec![Action { id, label, change }];
        Self::Buttons { value, buttons }
    }

    fn map<D>(self, wrap: fn(C) -> D) -> Control<D> {
        match self {
            Self::Choices(choices) => Control::Choices(
                choices
                    .into_iter()
                    .map(|choice| Choice {
                        id: choice.id,
                        label: choice.label,
                        selected: choice.selected,
                        change: wrap(choice.change),
                    })
                    .collect(),
            ),
            Self::Toggle { on, change } => Control::Toggle {
                on,
                change: wrap(change),
            },
            Self::Stepper {
                value,
                decrease,
                increase,
            } => Control::Stepper {
                value,
                decrease: decrease.map(wrap),
                increase: increase.map(wrap),
            },
            Self::Buttons { value, buttons } => Control::Buttons {
                value,
                buttons: buttons
                    .into_iter()
                    .map(|button| Action {
                        id: button.id,
                        label: button.label,
                        change: wrap(button.change),
                    })
                    .collect(),
            },
            Self::Text(text) => Control::Text(text),
        }
    }

    fn matches(&self, query: &str) -> bool {
        match self {
            Self::Choices(choices) => choices.iter().any(|choice| contains(choice.label, query)),
            Self::Buttons { value, buttons } => {
                let mut labels = buttons.iter().map(|button| button.label);
                contains(value, query) || labels.any(|label| contains(label, query))
            }
            Self::Text(text) => contains(text, query),
            Self::Toggle { .. } | Self::Stepper { .. } => false,
        }
    }
}

fn contains(text: &str, query: &str) -> bool {
    text.to_lowercase().contains(query)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(id: &'static str, label: &'static str, change: i32) -> Choice<i32> {
        Choice {
            id,
            label,
            selected: change == 1,
            change,
        }
    }

    fn section() -> Section<String> {
        let choices = vec![choice("dark", "Dark", 1), choice("light", "Light", 2)];
        let toggle = Control::Toggle {
            on: true,
            change: 3,
        };
        let stepper = Control::Stepper {
            value: "14".to_owned(),
            decrease: None,
            increase: Some(4),
        };
        let button = Control::button("/games".to_owned(), "Change", 5);
        let rows = vec![
            Row::new("mode", "Theme", "Colour scheme", Control::Choices(choices)),
            Row::new("sound", "Sound", "", toggle),
            Row::new("size", "Font size", "", stepper),
            Row::new("folder", "Folder", "", button),
            Row::new("key", "Undo", "", Control::Text("Ctrl+Z".to_owned())),
        ];
        Section::new("all", "Everything", "Every kind of row")
            .settings(rows, 0, |number: i32| number.to_string())
    }

    #[test]
    fn owners_changes_are_wrapped_for_the_page() {
        let section = section();
        assert_eq!(section.defaults, ["0"]);
        let changes: Vec<Vec<String>> = section
            .rows
            .into_iter()
            .map(|row| match row.control {
                Control::Choices(choices) => {
                    assert_eq!(choices.iter().filter(|choice| choice.selected).count(), 1);
                    choices.into_iter().map(|choice| choice.change).collect()
                }
                Control::Toggle { on, change } => {
                    assert!(on);
                    vec![change]
                }
                Control::Stepper {
                    value,
                    decrease,
                    increase,
                } => {
                    assert_eq!(value, "14");
                    decrease.into_iter().chain(increase).collect()
                }
                Control::Buttons { buttons, .. } => {
                    buttons.into_iter().map(|button| button.change).collect()
                }
                Control::Text(text) => vec![text],
            })
            .collect();
        assert_eq!(
            changes,
            [
                vec!["1", "2"],
                vec!["3"],
                vec!["4"],
                vec!["5"],
                vec!["Ctrl+Z"]
            ]
        );
    }

    #[test]
    fn search_reads_everything_a_person_can_see() {
        let section = section();
        let found = |query: &str| -> Vec<&str> {
            section
                .find(query)
                .into_iter()
                .map(|row| row.id.as_str())
                .collect()
        };
        assert_eq!(found("scheme"), ["mode"]);
        assert_eq!(found("light"), ["mode"]);
        assert_eq!(found("sound"), ["sound"]);
        assert_eq!(found("/games"), ["folder"]);
        assert_eq!(found("change"), ["folder"]);
        assert_eq!(found("ctrl+z"), ["key"]);
        assert_eq!(found("everything").len(), 5);
        assert!(found("missing").is_empty());
    }
}
