//! Sidecar metadata reading and kind updates that keep unknown fields.

use std::fs;
use std::path::Path;

use crate::write_atomically::{Expected, write_atomically};
use kingfisher_app::browse_files::{BrowseError, EntryPath, FileKind};
use serde_json::{Map, Value};

use super::DiskShelf;
use super::resolve_entry::{
    map_io_error, map_write_error, resolve_entry, sidecar_absolute, sidecar_present,
};

/// Reads the file kind and tags, defaulting malformed sidecars to unknown.
pub(super) fn read_sidecar(pgn: &Path) -> (FileKind, Vec<String>) {
    let sidecar = sidecar_absolute(pgn);
    match fs::symlink_metadata(&sidecar) {
        Ok(metadata) if metadata.file_type().is_file() => {}
        _ => return (FileKind::Other, Vec::new()),
    }
    fs::read(&sidecar)
        .ok()
        .and_then(|bytes| parse(&bytes).ok())
        .unwrap_or((FileKind::Other, Vec::new()))
}

fn parse(bytes: &[u8]) -> Result<(FileKind, Vec<String>), ()> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| ())?;
    let object = value.as_object().ok_or(())?;
    let kind_name = object.get("type").and_then(Value::as_str).ok_or(())?;
    let kind = FileKind::from_name(kind_name).ok_or(())?;
    if kind == FileKind::Folder {
        return Err(());
    }
    let tags = match object.get("tags") {
        None => Vec::new(),
        Some(value) => parse_tags(value)?,
    };
    Ok((kind, tags))
}

fn parse_tags(value: &Value) -> Result<Vec<String>, ()> {
    let array = value.as_array().ok_or(())?;
    array
        .iter()
        .map(|tag| tag.as_str().map(str::to_owned).ok_or(()))
        .collect()
}

/// Encodes a new sidecar with the old field order and no extra fields.
pub(super) fn encode_new(kind: FileKind) -> Result<Vec<u8>, BrowseError> {
    let mut object = Map::new();
    object.insert("type".to_owned(), Value::String(kind.as_str().to_owned()));
    object.insert("tags".to_owned(), Value::Array(Vec::new()));
    serde_json::to_vec(&Value::Object(object)).map_err(|_| BrowseError::InvalidInfo)
}

/// Updates the file kind while preserving tags and unknown OBJECT fields.
pub(super) fn set_kind(
    shelf: &DiskShelf,
    path: &EntryPath,
    kind: FileKind,
) -> Result<(), BrowseError> {
    kingfisher_app::browse_files::validate_file_kind(kind)?;
    let (pgn_abs, metadata) = resolve_entry(shelf, path)?;
    if !metadata.is_file() {
        return Err(BrowseError::NotRegularFile);
    }
    let sidecar = sidecar_absolute(&pgn_abs);
    let (mut object, expected) = load_object(&sidecar)?;
    object.insert("type".to_owned(), Value::String(kind.as_str().to_owned()));
    if !object.contains_key("tags") {
        object.insert("tags".to_owned(), Value::Array(Vec::new()));
    }
    let bytes = serde_json::to_vec(&Value::Object(object)).map_err(|_| BrowseError::InvalidInfo)?;
    write_atomically(&sidecar, &bytes, expected)
        .map(|_| ())
        .map_err(map_write_error)
}

fn load_object(sidecar: &Path) -> Result<(Map<String, Value>, Expected), BrowseError> {
    if !sidecar_present(sidecar)? {
        return Ok((Map::new(), Expected::Missing));
    }
    let bytes = fs::read(sidecar).map_err(map_io_error)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| BrowseError::InvalidInfo)?;
    let Value::Object(object) = value else {
        return Err(BrowseError::InvalidInfo);
    };
    Ok((object, Expected::Any))
}
