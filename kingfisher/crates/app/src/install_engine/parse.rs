//! Engine catalogue wire format and filtering.

use serde::Deserialize;

use super::error::EngineError;
use super::verify::Checksum;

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
    /// SHA-256 checksum of the archive.
    pub checksum: Checksum,
}

#[derive(Deserialize)]
struct EntryWire {
    #[serde(default)]
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    os: String,
    #[serde(default)]
    bmi2: bool,
    #[serde(default)]
    image: Option<String>,
    #[serde(default, rename = "downloadLink", alias = "download_link")]
    download_link: Option<String>,
    #[serde(default)]
    path: String,
    #[serde(default)]
    elo: Option<u32>,
    #[serde(default, rename = "downloadSize", alias = "download_size")]
    download_size: Option<u64>,
    #[serde(default, alias = "sha256")]
    checksum: Option<String>,
}

pub(crate) fn parse_catalog(
    body: &[u8],
    os: &str,
    bmi2: bool,
) -> Result<Vec<EngineEntry>, EngineError> {
    let entries: Vec<EntryWire> =
        serde_json::from_slice(body).map_err(|error| invalid(&error.to_string()))?;
    let mut result = Vec::new();
    for wire in entries {
        if wire.os != os || wire.bmi2 != bmi2 {
            continue;
        }
        result.push(entry_from_wire(wire)?);
    }
    Ok(result)
}

fn entry_from_wire(wire: EntryWire) -> Result<EngineEntry, EngineError> {
    if wire.name.is_empty() {
        return Err(invalid("missing engine name"));
    }
    let download_url = wire
        .download_link
        .filter(|url| valid_download_url(url))
        .ok_or_else(|| invalid(&format!("invalid download link for {}", wire.name)))?;
    let raw_checksum = wire
        .checksum
        .ok_or_else(|| invalid(&format!("missing checksum for {}", wire.name)))?;
    let checksum = Checksum::parse(&raw_checksum)
        .ok_or_else(|| invalid(&format!("invalid checksum for {}", wire.name)))?;
    Ok(EngineEntry {
        name: wire.name,
        version: wire.version,
        os: wire.os,
        bmi2: wire.bmi2,
        image: wire.image,
        download_url,
        path: wire.path,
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
