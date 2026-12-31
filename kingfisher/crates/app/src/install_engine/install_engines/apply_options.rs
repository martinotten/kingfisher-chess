//! Installed engine option values and accessors.

use super::{InstalledEngine, InstalledEngineError, InstalledEngines};
use crate::run_engine::{EngineId, EngineOption, OptionValue};

impl InstalledEngine {
    /// UCI options the engine reported during its handshake.
    pub fn options(&self) -> &[EngineOption] {
        &self.options
    }

    /// Values the user changed from the engine defaults.
    pub fn values(&self) -> &[OptionValue] {
        &self.values
    }

    /// The configured value for `name`, or the option default when unchanged.
    pub fn current_value(&self, option: &EngineOption) -> Option<OptionValue> {
        self.value(option.name())
            .cloned()
            .or_else(|| option.default_value())
    }

    /// Looks up a configured option value by name, ignoring case.
    pub fn value(&self, name: &str) -> Option<&OptionValue> {
        self.values
            .iter()
            .find(|value| value.name().eq_ignore_ascii_case(name))
    }

    /// Whether the value differs from the option default.
    pub fn is_modified(&self, option: &EngineOption) -> bool {
        let Some(default) = option.default_value() else {
            return false;
        };
        self.value(option.name())
            .is_some_and(|value| value != &default)
    }
}

impl InstalledEngines {
    /// Changes the display name of one installed engine.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown id or an empty name.
    pub fn rename(&mut self, id: &EngineId, name: &str) -> Result<(), InstalledEngineError> {
        let engine = self.engine_mut(id)?;
        let name = name.trim();
        if name.is_empty() {
            return Err(InstalledEngineError::MissingName);
        }
        engine.name = name.to_owned();
        Ok(())
    }

    /// Changes one UCI option value after checking it against the engine's declaration.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown engine or option, or an invalid value.
    pub fn set_option(
        &mut self,
        id: &EngineId,
        value: OptionValue,
    ) -> Result<(), InstalledEngineError> {
        let engine = self.engine_mut(id)?;
        let Some(option) = engine
            .options
            .iter()
            .find(|option| option.name().eq_ignore_ascii_case(value.name()))
            .cloned()
        else {
            return Err(InstalledEngineError::UnknownOption {
                name: value.name().to_owned(),
            });
        };
        if let Err(reason) = option.check(&value) {
            return Err(InstalledEngineError::InvalidOptionValue {
                name: option.name().to_owned(),
                reason,
            });
        }
        let normalized = with_option_name(value, option.name());
        engine
            .values
            .retain(|item| !item.name().eq_ignore_ascii_case(option.name()));
        engine.values.push(normalized);
        Ok(())
    }

    /// Removes one configured value so the option's default applies again.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown engine or an option the engine does not offer.
    pub fn reset_option(&mut self, id: &EngineId, name: &str) -> Result<(), InstalledEngineError> {
        let engine = self.engine_mut(id)?;
        if !engine
            .options
            .iter()
            .any(|option| option.name().eq_ignore_ascii_case(name))
        {
            return Err(InstalledEngineError::UnknownOption {
                name: name.to_owned(),
            });
        }
        engine
            .values
            .retain(|item| !item.name().eq_ignore_ascii_case(name));
        Ok(())
    }

    /// Removes all configured values of one engine.
    ///
    /// # Errors
    ///
    /// Returns an error for an unknown engine.
    pub fn reset_options(&mut self, id: &EngineId) -> Result<(), InstalledEngineError> {
        self.engine_mut(id)?.values.clear();
        Ok(())
    }

    fn engine_mut(&mut self, id: &EngineId) -> Result<&mut InstalledEngine, InstalledEngineError> {
        self.entries
            .iter_mut()
            .find(|engine| &engine.id == id)
            .ok_or(InstalledEngineError::UnknownEngine)
    }
}

fn with_option_name(value: OptionValue, name: &str) -> OptionValue {
    let name = name.to_owned();
    match value {
        OptionValue::Check { value, .. } => OptionValue::Check { name, value },
        OptionValue::Spin { value, .. } => OptionValue::Spin { name, value },
        OptionValue::Combo { value, .. } => OptionValue::Combo { name, value },
        OptionValue::String { value, .. } => OptionValue::String { name, value },
        OptionValue::Button { .. } => OptionValue::Button { name },
    }
}
