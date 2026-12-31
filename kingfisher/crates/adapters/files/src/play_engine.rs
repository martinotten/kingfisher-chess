//! Opening books on disk: PGN and EPD text and Polyglot binary search reads.

use std::fs::{self, File, Metadata};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use kingfisher_app::play_engine::{BookError, OpeningBookFiles};

/// Reads opening book files with the local file system.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileOpeningBook;

impl OpeningBookFiles for FileOpeningBook {
    fn read_text(&self, path: &Path) -> Result<String, BookError> {
        let _meta = inspect(path)?;
        fs::read_to_string(path).map_err(|error| {
            if error.kind() == std::io::ErrorKind::InvalidData {
                BookError::NotUtf8(path.to_path_buf())
            } else {
                map_io(path, error)
            }
        })
    }

    fn polyglot_len(&self, path: &Path) -> Result<u64, BookError> {
        Ok(inspect(path)?.len())
    }

    fn read_polyglot_chunk(
        &self,
        path: &Path,
        offset: u64,
        length: usize,
    ) -> Result<Vec<u8>, BookError> {
        let _meta = inspect(path)?;
        let mut file = File::open(path).map_err(|error| map_io(path, error))?;
        file.seek(SeekFrom::Start(offset))
            .map_err(|error| map_io(path, error))?;
        let mut buffer = vec![0_u8; length];
        file.read_exact(&mut buffer)
            .map_err(|error| map_io(path, error))?;
        Ok(buffer)
    }
}

fn inspect(path: &Path) -> Result<Metadata, BookError> {
    let meta = fs::metadata(path).map_err(|error| map_io(path, error))?;
    if meta.is_dir() {
        return Err(BookError::IsDirectory(path.to_path_buf()));
    }
    if !meta.is_file() {
        return Err(BookError::NotAFile(path.to_path_buf()));
    }
    Ok(meta)
}

fn map_io(path: &Path, error: std::io::Error) -> BookError {
    match error.kind() {
        std::io::ErrorKind::NotFound => BookError::NotFound(path.to_path_buf()),
        std::io::ErrorKind::PermissionDenied => BookError::PermissionDenied(path.to_path_buf()),
        _ => BookError::Io {
            path: path.to_path_buf(),
            source: error,
        },
    }
}

#[cfg(test)]
mod tests;
