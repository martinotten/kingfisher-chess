//! Decoded PGN text together with everything needed to write it back.

use std::path::Path;
use std::sync::Arc;

use super::error::LocateGameError;
use super::read_text::{LineEnding, TextEncoding, decode_body, detect_line_ending};

const UTF8_BOM: [u8; 3] = [0xef, 0xbb, 0xbf];

/// Identity of a file's bytes for detecting foreign changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileStamp {
    len: u64,
    modified_nanos: Option<u64>,
    sha256: [u8; 32],
}

impl FileStamp {
    /// Builds a stamp from the parts reported by a file adapter.
    pub const fn new(len: u64, modified_nanos: Option<u64>, sha256: [u8; 32]) -> Self {
        Self {
            len,
            modified_nanos,
            sha256,
        }
    }

    /// Length of the file in bytes.
    pub const fn len(self) -> u64 {
        self.len
    }

    /// Whether the stamped file had no bytes.
    pub const fn is_empty(self) -> bool {
        self.len == 0
    }

    /// Modification time as nanoseconds since the Unix epoch, when available.
    pub const fn modified_nanos(self) -> Option<u64> {
        self.modified_nanos
    }

    /// SHA-256 digest of the file bytes.
    pub const fn sha256(self) -> [u8; 32] {
        self.sha256
    }

    /// Whether both stamps describe the same bytes, ignoring modification time.
    pub fn has_same_content(&self, other: &Self) -> bool {
        self.sha256 == other.sha256
    }
}

/// A decoded PGN file with its on-disk format and stamp.
#[derive(Clone, Debug)]
pub struct FileText {
    text: Arc<String>,
    encoding: TextEncoding,
    bom: bool,
    line_ending: LineEnding,
    stamp: FileStamp,
}

impl FileText {
    /// Decodes `bytes` read from `path` and captures the format needed to
    /// write the file back byte for byte outside a replaced game.
    ///
    /// # Errors
    ///
    /// Returns [`LocateGameError::Utf16`] for files starting with a UTF-16 byte
    /// order mark. UTF-16 is refused because an in-place save must keep the
    /// file's bytes and would otherwise have to rewrite unrelated games to
    /// UTF-16.
    pub fn decode(
        path: &Path,
        mut bytes: Vec<u8>,
        stamp: FileStamp,
    ) -> Result<Self, LocateGameError> {
        if bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]) {
            return Err(LocateGameError::Utf16(path.to_path_buf()));
        }
        let bom = bytes.starts_with(&UTF8_BOM);
        if bom {
            bytes.drain(..UTF8_BOM.len());
        }
        let (encoding, text) = decode_body(bytes);
        let line_ending = detect_line_ending(&text);
        Ok(Self {
            text: Arc::new(text),
            encoding,
            bom,
            line_ending,
            stamp,
        })
    }

    /// The decoded text without a leading byte order mark.
    pub fn text(&self) -> &str {
        self.text.as_str()
    }

    /// The encoding of the file.
    pub const fn encoding(&self) -> TextEncoding {
        self.encoding
    }

    /// Whether the file starts with a UTF-8 byte order mark.
    pub const fn has_bom(&self) -> bool {
        self.bom
    }

    /// The dominant line ending of the file.
    pub const fn line_ending(&self) -> LineEnding {
        self.line_ending
    }

    /// The identity of the file when it was read.
    pub const fn stamp(&self) -> FileStamp {
        self.stamp
    }
}
