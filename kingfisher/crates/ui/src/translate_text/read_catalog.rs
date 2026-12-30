//! Embedded catalogue lookup.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use super::Language;

struct Catalog {
    entries: BTreeMap<String, String>,
}

static ENGLISH: OnceLock<Option<Catalog>> = OnceLock::new();
static GERMAN: OnceLock<Option<Catalog>> = OnceLock::new();

fn parse(json: &str) -> Option<Catalog> {
    serde_json::from_str::<BTreeMap<String, String>>(json)
        .ok()
        .map(|entries| Catalog { entries })
}

fn catalog(language: Language) -> Option<&'static Catalog> {
    let slot = match language {
        Language::English => &ENGLISH,
        Language::German => &GERMAN,
    };
    let raw = match language {
        Language::English => include_str!("en.json"),
        Language::German => include_str!("de.json"),
    };
    slot.get_or_init(|| parse(raw)).as_ref()
}

pub(crate) fn lookup(language: Language, key: &str) -> Option<&'static str> {
    let catalog = catalog(language)?;
    catalog.entries.get(key).map(String::as_str)
}

#[cfg(test)]
pub(crate) fn keys(language: Language) -> Option<Vec<&'static str>> {
    let catalog = catalog(language)?;
    Some(catalog.entries.keys().map(String::as_str).collect())
}
