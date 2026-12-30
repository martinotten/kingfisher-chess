//! Lossless JSON storage for file system paths.

use std::path::{Path, PathBuf};

use serde::de::{self, Deserialize, Deserializer, SeqAccess, Visitor};
use serde::ser::{Serialize, SerializeSeq, Serializer};

/// A path encoded so that non-Unicode names survive a session round trip.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum StoredPath {
    Text(String),
    Unix { unix: Vec<u8> },
    Windows { windows: Vec<u16> },
}

fn path_has_nul(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        return path.as_os_str().as_bytes().contains(&0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        return path.as_os_str().encode_wide().any(|unit| unit == 0);
    }
    #[cfg(not(any(unix, windows)))]
    {
        path.to_string_lossy().contains('\0')
    }
}

impl StoredPath {
    fn from_path(path: &Path) -> Self {
        if let Some(text) = path.to_str() {
            return Self::Text(text.to_owned());
        }
        Self::from_os(path)
    }

    fn checked_from_path<S: Serializer>(path: &Path) -> Result<Self, S::Error> {
        if path_has_nul(path) {
            return Err(serde::ser::Error::custom(
                "a file path cannot contain a NUL byte",
            ));
        }
        Ok(Self::from_path(path))
    }

    #[cfg(unix)]
    fn from_os(path: &Path) -> Self {
        use std::os::unix::ffi::OsStrExt;
        Self::Unix {
            unix: path.as_os_str().as_bytes().to_vec(),
        }
    }

    #[cfg(windows)]
    fn from_os(path: &Path) -> Self {
        use std::os::windows::ffi::OsStrExt;
        Self::Windows {
            windows: path.as_os_str().encode_wide().collect(),
        }
    }

    #[cfg(not(any(unix, windows)))]
    fn from_os(_path: &Path) -> Self {
        Self::Text(String::new())
    }

    fn into_path<E: de::Error>(self) -> Result<PathBuf, E> {
        let path = match self {
            Self::Text(text) => PathBuf::from(text),
            Self::Unix { unix } => from_unix::<E>(&unix)?,
            Self::Windows { windows } => from_windows::<E>(&windows)?,
        };
        if path_has_nul(&path) {
            return Err(E::custom("a file path cannot contain a NUL byte"));
        }
        Ok(path)
    }
}

#[cfg(unix)]
fn from_unix<E: de::Error>(bytes: &[u8]) -> Result<PathBuf, E> {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;
    Ok(PathBuf::from(OsString::from_vec(bytes.to_vec())))
}

#[cfg(not(unix))]
fn from_unix<E: de::Error>(_bytes: &[u8]) -> Result<PathBuf, E> {
    Err(E::custom("a Unix path cannot be restored on this platform"))
}

#[cfg(windows)]
fn from_windows<E: de::Error>(units: &[u16]) -> Result<PathBuf, E> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    Ok(PathBuf::from(OsString::from_wide(units)))
}

#[cfg(not(windows))]
fn from_windows<E: de::Error>(_units: &[u16]) -> Result<PathBuf, E> {
    Err(E::custom(
        "a Windows path cannot be restored on this platform",
    ))
}

/// Serializes one path as text when it is Unicode, otherwise as platform units.
pub(crate) fn serialize_path<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
    StoredPath::checked_from_path::<S>(path)?.serialize(serializer)
}

/// Restores one path written by [`serialize_path`].
pub(crate) fn deserialize_path<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<PathBuf, D::Error> {
    StoredPath::deserialize(deserializer)?.into_path()
}

/// Serializes a path list without loss.
pub(crate) fn serialize_paths<S: Serializer>(
    paths: &[PathBuf],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    let mut sequence = serializer.serialize_seq(Some(paths.len()))?;
    for path in paths {
        let stored = StoredPath::checked_from_path::<S>(path)?;
        sequence.serialize_element(&stored)?;
    }
    sequence.end()
}

/// Restores a path list written by [`serialize_paths`].
pub(crate) fn deserialize_paths<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<PathBuf>, D::Error> {
    struct PathsVisitor;

    impl<'de> Visitor<'de> for PathsVisitor {
        type Value = Vec<PathBuf>;

        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("a list of stored paths")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Self::Value, A::Error> {
            let mut paths = Vec::new();
            while let Some(stored) = sequence.next_element::<StoredPath>()? {
                paths.push(stored.into_path()?);
            }
            Ok(paths)
        }
    }

    deserializer.deserialize_seq(PathsVisitor)
}
