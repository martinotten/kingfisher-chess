//! Remembers whether the explorer asks online, and which games count.

use serde::{Deserialize, Serialize};

use super::OnlineSource;
use super::filter_online::OnlineFilter;
use crate::remember_choice::{Choice, ChoiceStore, StoreError};

/// Key under which the settings are remembered.
pub const SETTINGS_KEY: &str = "explore_online.settings";

/// The remembered settings of the online explorer.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OnlineSettings {
    /// The chosen source; `None` explores a database on this computer.
    pub source: Option<OnlineSource>,
    /// Which games count.
    pub filter: OnlineFilter,
}

impl OnlineSettings {
    /// Reads the settings and says whether unreadable ones were replaced.
    pub fn load(store: &dyn ChoiceStore) -> (Self, bool) {
        choice().read(store)
    }

    /// Stores the settings.
    ///
    /// # Errors
    ///
    /// Returns a [`StoreError`] when the store refuses the write.
    pub fn save(&self, store: &dyn ChoiceStore) -> Result<(), StoreError> {
        choice().write(store, self)
    }
}

fn choice() -> Choice<OnlineSettings> {
    Choice::new(SETTINGS_KEY, |settings: &OnlineSettings| {
        let filter = &settings.filter;
        !filter.speeds.is_empty() && !filter.ratings.is_empty() && filter.check().is_ok()
    })
}
