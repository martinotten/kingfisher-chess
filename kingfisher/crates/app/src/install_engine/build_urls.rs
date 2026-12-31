//! Engine catalogue endpoint and target validation.

use url::form_urlencoded::Serializer;

use super::error::EngineError;

/// Base URL of the engine catalogue.
pub const ENGINE_CATALOG_BASE_URL: &str = "https://www.encroissant.org/engines";

/// Operating system and BMI2 choice sent to the catalogue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineTarget {
    os: String,
    bmi2: bool,
}

impl EngineTarget {
    /// Validates an operating system name and creates a target.
    pub fn new(os: &str, bmi2: bool) -> Result<Self, EngineError> {
        let valid = (1..=32).contains(&os.len())
            && os.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
            });
        if !valid {
            return Err(EngineError::InvalidTarget);
        }
        Ok(Self {
            os: os.to_owned(),
            bmi2,
        })
    }

    /// Creates the target for the operating system this program runs on.
    pub fn current() -> Self {
        Self {
            os: std::env::consts::OS.to_owned(),
            bmi2: false,
        }
    }

    /// Returns the operating system name.
    pub fn os(&self) -> &str {
        &self.os
    }

    /// Returns whether the catalog targets BMI2 CPUs.
    pub fn bmi2(&self) -> bool {
        self.bmi2
    }

    /// Returns the catalogue URL for this target.
    pub fn catalog_url(&self) -> String {
        let query = Serializer::new(String::new())
            .append_pair("os", &self.os)
            .append_pair("bmi2", if self.bmi2 { "true" } else { "false" })
            .finish();
        format!("{ENGINE_CATALOG_BASE_URL}?{query}")
    }
}
