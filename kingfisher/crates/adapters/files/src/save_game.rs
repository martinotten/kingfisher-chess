//! Writes save plans atomically to disk.

use std::fs;
use std::io;
use std::path::Path;

use kingfisher_app::open_game::clean_canonical_path;
use kingfisher_app::save_game::{
    PlanExpectation, ReadFile, SaveFilePort, SaveGameError, SavePlan, WrittenFile,
};

use crate::write_atomically::{Expected, WriteError, read_with_stamp, write_atomically};

/// The file system implementation of the save port.
#[derive(Clone, Copy, Debug, Default)]
pub struct FileSavePort;

impl FileSavePort {
    fn written_file(
        &self,
        plan: &SavePlan,
        stamp: kingfisher_app::open_game::FileStamp,
    ) -> WrittenFile {
        let resolved = match fs::canonicalize(&plan.path) {
            Ok(path) => clean_canonical_path(&path, cfg!(windows)),
            Err(_) => plan.path.clone(),
        };
        WrittenFile {
            path: resolved,
            stamp,
        }
    }
}

impl SaveFilePort for FileSavePort {
    fn read_file(&self, path: &Path) -> Result<Option<ReadFile>, SaveGameError> {
        match fs::metadata(path) {
            Ok(metadata) if metadata.is_dir() => {
                return Err(SaveGameError::Io {
                    path: path.to_path_buf(),
                    source: io::Error::new(io::ErrorKind::InvalidInput, "path is a directory"),
                });
            }
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(io_failure(path, error)),
        }
        match read_with_stamp(path) {
            Ok((bytes, stamp)) => Ok(Some(ReadFile { bytes, stamp })),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(io_failure(path, error)),
        }
    }

    fn write_file(&self, plan: &SavePlan) -> Result<WrittenFile, SaveGameError> {
        let expected = match &plan.expectation {
            PlanExpectation::CreateNew => Expected::Missing,
            PlanExpectation::Replace { expected } => Expected::Unchanged(*expected),
        };
        match write_atomically(&plan.path, &plan.bytes, expected) {
            Ok(stamp) => Ok(self.written_file(plan, stamp)),
            Err(WriteError::ChangedElsewhere) => {
                Err(SaveGameError::ChangedElsewhere(plan.path.clone()))
            }
            Err(WriteError::AlreadyExists) => Err(SaveGameError::AlreadyExists(plan.path.clone())),
            Err(WriteError::ReadOnly) => Err(SaveGameError::ReadOnly(plan.path.clone())),
            Err(WriteError::Io(source)) => Err(SaveGameError::Io {
                path: plan.path.clone(),
                source,
            }),
        }
    }
}

fn io_failure(path: &Path, source: io::Error) -> SaveGameError {
    SaveGameError::Io {
        path: path.to_path_buf(),
        source,
    }
}

#[cfg(test)]
mod tests;
