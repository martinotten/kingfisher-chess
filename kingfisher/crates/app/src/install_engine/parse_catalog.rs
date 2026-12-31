//! Engine catalogue wire format and filtering.

use serde::Deserialize;
use serde_json::Value;

use super::error::EngineError;
use super::verify_checksum::Checksum;

/// One downloadable engine in the catalogue.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineEntry {
    /// Engine display name.
    pub name: String,
    /// Engine version.
    pub version: String,
    /// Operating system this build targets.
    pub os: String,
    /// Whether this build requires BMI2.
    pub bmi2: bool,
    /// Optional image URL from the catalogue.
    pub image: Option<String>,
    /// HTTPS URL of the archive.
    pub download_url: String,
    /// Path of the engine binary inside the archive.
    pub path: String,
    /// Optional Elo estimate.
    pub elo: Option<u32>,
    /// Optional archive size in bytes.
    pub download_size: Option<u64>,
    /// Optional SHA-256 checksum of the archive.
    pub checksum: Option<Checksum>,
}

#[derive(Deserialize, Default)]
struct EntryWire {
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    os: Option<String>,
    #[serde(default)]
    bmi2: Option<bool>,
    #[serde(default)]
    image: Option<String>,
    #[serde(default, rename = "downloadLink", alias = "download_link")]
    download_link: Option<String>,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    elo: Option<u32>,
    #[serde(default, rename = "downloadSize", alias = "download_size")]
    download_size: Option<u64>,
    #[serde(default, alias = "sha256")]
    checksum: Option<String>,
}

impl EngineEntry {
    /// Folder name the installer chooses for this entry, before any collision suffix.
    pub fn install_folder_name(&self) -> String {
        let name: String = self
            .name
            .chars()
            .map(|character| {
                if character.is_ascii_alphanumeric() {
                    character
                } else {
                    '_'
                }
            })
            .collect();
        let version: String = self
            .version
            .chars()
            .filter(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_')
            })
            .collect();
        if version.is_empty() {
            name
        } else {
            format!("{name}-{version}")
        }
    }
}

pub(crate) fn parse_catalog(
    body: &[u8],
    os: &str,
    bmi2: bool,
) -> Result<Vec<EngineEntry>, EngineError> {
    let value: Value = serde_json::from_slice(body).map_err(|error| invalid(&error.to_string()))?;
    let Value::Array(items) = value else {
        return Err(invalid("catalogue was not a list"));
    };
    Ok(items
        .into_iter()
        .filter_map(|item| serde_json::from_value::<EntryWire>(item).ok())
        .filter(|wire| wire.os.as_deref() == Some(os) && wire.bmi2 == Some(bmi2))
        .filter_map(entry_from_wire)
        .collect())
}

fn entry_from_wire(wire: EntryWire) -> Option<EngineEntry> {
    let name = wire.name.filter(|name| !name.is_empty())?;
    let download_url = wire.download_link.filter(|url| valid_download_url(url))?;
    let checksum = match wire.checksum {
        Some(raw) => Some(Checksum::parse(&raw)?),
        None => None,
    };
    Some(EngineEntry {
        name,
        version: wire.version.unwrap_or_default(),
        os: wire.os?,
        bmi2: wire.bmi2?,
        image: wire.image,
        download_url,
        path: wire.path.unwrap_or_default(),
        elo: wire.elo,
        download_size: wire.download_size,
        checksum,
    })
}

pub(crate) fn valid_download_url(raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    url.scheme() == "https" && url.host_str().is_some()
}

fn invalid(message: &str) -> EngineError {
    EngineError::InvalidResponse {
        message: message.to_owned(),
    }
}
