//! The shared save service: per-file queue, conflict checks and outcomes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

use crate::locate_game::{
    FilePlace, FileStamp, FileText, LocateGameError, Located, OpenedFile, OpenedGame, WriteOrder,
    locate_game,
};

use super::build_save::{PlanResult, PrepareInputs, PreparedSave, prepare};
use super::error::{SaveGameError, SaveOutcome, SavedGame};
use super::port::SaveFilePort;
use super::save_request::SaveRequest;

/// Serializes saves per file and remembers the latest stamp of each file so
/// two tabs with games of one file never overwrite each other's work.
#[derive(Default)]
pub struct SaveService {
    pub(super) known: Mutex<HashMap<PathBuf, FileStamp>>,
    pub(super) locks: Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>,
    pub(super) orders: Mutex<HashMap<PathBuf, WriteOrder>>,
}

impl SaveService {
    /// Creates an empty save service.
    pub fn new() -> Self {
        Self::default()
    }

    fn lock_file(&self, path: &Path) -> Arc<Mutex<()>> {
        let mut locks = lock_or_recover(&self.locks);
        Arc::clone(
            locks
                .entry(path.to_path_buf())
                .or_insert_with(|| Arc::new(Mutex::new(()))),
        )
    }

    fn known_stamp(&self, path: &Path) -> Option<FileStamp> {
        lock_or_recover(&self.known).get(path).copied()
    }

    fn record_stamp(&self, path: &Path, stamp: FileStamp) {
        lock_or_recover(&self.known).insert(path.to_path_buf(), stamp);
    }

    fn next_order(&self, planned: &Path, written: &Path) -> WriteOrder {
        let mut orders = lock_or_recover(&self.orders);
        let previous = [planned, written]
            .into_iter()
            .filter_map(|path| orders.get(path))
            .max()
            .copied()
            .unwrap_or_default();
        let next = WriteOrder::new(previous.get().saturating_add(1));
        orders.insert(planned.to_path_buf(), next);
        orders.insert(written.to_path_buf(), next);
        next
    }

    /// Saves one snapshot through the per-file queue.
    ///
    /// # Errors
    ///
    /// Returns io failures as [`SaveGameError::Io`]. Everything the user can
    /// answer is returned as [`SaveOutcome::NeedsDecision`].
    pub fn save(
        &self,
        port: &dyn SaveFilePort,
        request: SaveRequest,
    ) -> Result<SaveOutcome, SaveGameError> {
        let SaveRequest {
            target,
            pgn,
            revision,
            conflict,
            encoding,
        } = request;
        let path = target_path(&target);
        let file_lock = self.lock_file(&path);
        let _guard = lock_file_guard(&file_lock);
        let inputs = PrepareInputs {
            port,
            pgn: &pgn,
            known: self.known_stamp(&path),
            encoding,
        };
        let prepared = match prepare(&inputs, &target, conflict)? {
            PlanResult::Decision(error) => return Ok(SaveOutcome::NeedsDecision(error)),
            PlanResult::Ready(prepared) => prepared,
        };
        write_prepared(self, port, revision, &prepared)
    }
}

fn target_path(target: &super::save_request::SaveTarget) -> PathBuf {
    match target {
        super::save_request::SaveTarget::InPlace { place } => place.path.clone(),
        super::save_request::SaveTarget::SaveAs { path, .. }
        | super::save_request::SaveTarget::Append { path } => path.clone(),
    }
}

fn write_prepared(
    service: &SaveService,
    port: &dyn SaveFilePort,
    revision: kingfisher_domain::edit_tree::Revision,
    prepared: &PreparedSave,
) -> Result<SaveOutcome, SaveGameError> {
    match port.write_file(&prepared.plan) {
        Ok(written) => {
            let place = FilePlace {
                path: written.path.clone(),
                index: prepared.index,
                key: prepared.key,
                stamp: written.stamp,
            };
            let order = service.next_order(&prepared.plan.path, &written.path);
            service.record_stamp(&written.path, written.stamp);
            service.record_stamp(&prepared.plan.path, written.stamp);
            Ok(SaveOutcome::Saved(SavedGame {
                revision,
                place,
                order,
            }))
        }
        Err(error) if error.needs_decision() => Ok(SaveOutcome::NeedsDecision(error)),
        Err(error) => Err(error),
    }
}

/// Re-reads the game from disk after a conflict, preferring the remembered
/// game by content and falling back to the same index when it was edited.
///
/// # Errors
///
/// Returns typed errors for a vanished file, missing game or read failure.
pub fn reload_game(
    port: &dyn SaveFilePort,
    place: &FilePlace,
) -> Result<OpenedGame, SaveGameError> {
    let Some(read) = port.read_file(&place.path)? else {
        return Err(SaveGameError::GameMissing {
            path: place.path.clone(),
            index: place.index,
        });
    };
    let stamp = read.stamp;
    let file = match FileText::decode(&place.path, read.bytes, stamp) {
        Ok(file) => file,
        Err(_) => return Err(SaveGameError::EncodingUnsupported(place.path.clone())),
    };
    let located = locate_game(file.text(), place);
    let opened = OpenedFile::from_file_text(place.path.clone(), file);
    let index = reload_index(&located, place.index);
    opened
        .open_game(index)
        .map_err(|error| open_error(&place.path, &error))
}

fn reload_index(located: &Located, remembered: usize) -> usize {
    match *located {
        Located::Range { index, .. } => index,
        Located::Empty => 0,
        Located::Missing | Located::Ambiguous => remembered,
    }
}

pub(super) fn open_error(path: &Path, error: &LocateGameError) -> SaveGameError {
    match error {
        LocateGameError::GameOutOfRange { index, .. } => SaveGameError::GameMissing {
            path: path.to_path_buf(),
            index: *index,
        },
        LocateGameError::Utf16(_) => SaveGameError::EncodingUnsupported(path.to_path_buf()),
    }
}

fn lock_or_recover<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    match mutex.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    }
}

fn lock_file_guard(mutex: &Mutex<()>) -> MutexGuard<'_, ()> {
    lock_or_recover(mutex)
}
