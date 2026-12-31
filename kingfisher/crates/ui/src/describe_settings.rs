//! Shared small shape of a settings section and its rows.
//!
//! Setting-owning modules build these values; `ui::show_settings` only renders
//! and searches them, so adding a row to an owner needs no page change.

/// One settings section as supplied by the module that owns its settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    /// Stable identifier used in element ids and search.
    pub id: &'static str,
    /// Visible section heading.
    pub title: String,
    /// Short explanation under the heading.
    pub description: String,
    /// Extra words the section matches in search.
    pub search_words: Vec<String>,
    /// Rows shown inside the section.
    pub rows: Vec<Row>,
    /// Whether the section offers a reset action.
    pub resettable: bool,
}

impl Section {
    /// Creates an empty section.
    pub fn new(
        id: &'static str,
        title: impl Into<String>,
        description: impl Into<String>,
    ) -> Self {
        Self {
            id,
            title: title.into(),
            description: description.into(),
            search_words: Vec::new(),
            rows: Vec::new(),
            resettable: true,
        }
    }

    /// Adds search words.
    pub fn words(mut self, words: &[&str]) -> Self {
        self.search_words
            .extend(words.iter().map(|word| (*word).to_owned()));
        self
    }

    /// Adds one row.
    pub fn row(mut self, row: Row) -> Self {
        self.rows.push(row);
        self
    }

    /// Whether the section offers reset.
    pub fn with_resettable(mut self, resettable: bool) -> Self {
        self.resettable = resettable;
        self
    }

    /// Adds rows and search words of a fragment with the same section id.
    pub fn merge(&mut self, other: Self) {
        if self.title.is_empty() {
            self.title = other.title;
            self.description = other.description;
        }
        self.search_words.extend(other.search_words);
        self.rows.extend(other.rows);
        self.resettable = self.resettable || other.resettable;
    }

    /// Merges sections with the same id, preserving first-seen order.
    pub fn merge_all(sections: impl IntoIterator<Item = Self>) -> Vec<Self> {
        let mut merged: Vec<Self> = Vec::new();
        for section in sections {
            if let Some(existing) = merged.iter_mut().find(|item| item.id == section.id) {
                existing.merge(section);
            } else {
                merged.push(section);
            }
        }
        merged
    }

    /// Whether any row matches the lower-case `query`.
    pub fn matches(&self, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        text_matches(&self.title, query)
            || self
                .search_words
                .iter()
                .any(|word| text_matches(word, query))
            || self.rows.iter().any(|row| row.matches(query))
    }
}

/// One setting row inside a section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Stable row identifier, also part of its controls' element ids.
    pub id: String,
    /// Visible label.
    pub title: String,
    /// Explanatory secondary line.
    pub description: String,
    /// Extra words matched by search.
    pub search_words: Vec<String>,
    /// The control shown at the end of the row.
    pub control: Control,
}

impl Row {
    /// Creates a row with its control.
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        description: impl Into<String>,
        control: Control,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            description: description.into(),
            search_words: Vec::new(),
            control,
        }
    }

    /// Adds search words.
    pub fn words(mut self, words: &[&str]) -> Self {
        self.search_words
            .extend(words.iter().map(|word| (*word).to_owned()));
        self
    }

    /// Whether title, description or search words match `query`.
    pub fn matches(&self, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        text_matches(&self.title, query)
            || text_matches(&self.description, query)
            || self
                .search_words
                .iter()
                .any(|word| text_matches(word, query))
    }
}

fn text_matches(text: &str, query: &str) -> bool {
    text.to_lowercase().contains(query)
        || text
            .split_whitespace()
            .any(|word| word.to_lowercase().starts_with(query))
}

/// One option of a choice control.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// Stable value sent with the action.
    pub value: String,
    /// Visible label.
    pub label: String,
}

impl Choice {
    /// Creates a choice option.
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
        }
    }
}

/// The control shown for one row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Control {
    /// A set of mutually exclusive buttons.
    Choices {
        /// All options in display order.
        options: Vec<Choice>,
        /// Currently selected option value.
        selected: Option<String>,
        /// Action id sent when an option is chosen; the value is the option.
        action: &'static str,
    },
    /// An on/off checkbox.
    Toggle {
        /// Current state.
        checked: bool,
        /// Action id sent when toggled.
        action: &'static str,
    },
    /// A numeric value with decrease and increase buttons.
    Stepper {
        /// Formatted current value.
        value: String,
        /// Action id sent to decrease.
        decrease: &'static str,
        /// Action id sent to increase.
        increase: &'static str,
    },
    /// A simple action button.
    Button {
        /// Button label.
        label: String,
        /// Action id sent when pressed.
        action: &'static str,
    },
    /// Read-only text, such as a folder path.
    Text {
        /// Displayed text.
        text: String,
    },
    /// A path or value followed by an action button.
    TextButton {
        /// Displayed text.
        text: String,
        /// Button label.
        label: String,
        /// Action id sent when pressed.
        action: &'static str,
    },
}
