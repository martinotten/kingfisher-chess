//! Deciding bytes, expectation and game place before the port writes.

use std::ops::Range;
use std::path::Path;

use crate::open_game::{FilePlace, FileStamp, FileText, GameKey, normalize_line_endings};

use super::encode_file::{append_bytes, edit_bytes, normalize_lf};
use super::error::SaveGameError;
use super::locate_game::{Located, game_count, locate_game, replacement_key};
use super::port::{PlanExpectation, ReadFile, SaveFilePort, SavePlan};
use super::save_request::{ConflictPolicy, ExistingTarget, SaveTarget};

/// Shared inputs for building one save plan.
pub(super) struct PrepareInputs<'a> {
    pub(super) port: &'a dyn SaveFilePort,
    pub(super) pgn: &'a str,
    pub(super) known: Option<FileStamp>,
}

enum Decoded {
    Text(FileText),
    Unsupported,
}

fn decode_read(path: &Path, read: ReadFile) -> Decoded {
    match FileText::decode(path, read.bytes, read.stamp) {
        Ok(file) => Decoded::Text(file),
        Err(_) => Decoded::Unsupported,
    }
}

/// A fully prepared save waiting for the port write.
pub(super) struct PreparedSave {
    pub(super) plan: SavePlan,
    pub(super) index: usize,
    pub(super) key: GameKey,
}

/// Result of preparing a save.
pub(super) enum PlanResult {
    Ready(PreparedSave),
    Decision(SaveGameError),
}

fn decision(error: SaveGameError) -> Result<PlanResult, SaveGameError> {
    Ok(PlanResult::Decision(error))
}

/// Builds the complete write plan for one request.
///
/// # Errors
///
/// Returns io failures while reading; user-resolvable conflicts are returned
/// as [`PlanResult::Decision`].
pub(super) fn prepare(
    inputs: &PrepareInputs<'_>,
    target: &SaveTarget,
    policy: ConflictPolicy,
) -> Result<PlanResult, SaveGameError> {
    match target {
        SaveTarget::InPlace { place } => prepare_in_place(inputs, place, policy),
        SaveTarget::SaveAs { path, existing } => prepare_save_as(inputs, path, *existing),
        SaveTarget::Append { path } => prepare_append(inputs, path),
    }
}

fn stamp_matches(current: FileStamp, origin: FileStamp, known: Option<FileStamp>) -> bool {
    current.has_same_content(&origin) || known.is_some_and(|stamp| current.has_same_content(&stamp))
}

#[derive(Clone, Copy)]
struct PlanLocation {
    index: usize,
    key: GameKey,
}

fn in_place_plan(
    path: &Path,
    bytes: Vec<u8>,
    expectation: PlanExpectation,
    location: PlanLocation,
) -> PlanResult {
    PlanResult::Ready(PreparedSave {
        plan: SavePlan {
            path: path.to_path_buf(),
            bytes,
            expectation,
        },
        index: location.index,
        key: location.key,
    })
}

fn prepare_in_place(
    inputs: &PrepareInputs<'_>,
    place: &FilePlace,
    policy: ConflictPolicy,
) -> Result<PlanResult, SaveGameError> {
    let Some(read) = inputs.port.read_file(&place.path)? else {
        return if policy == ConflictPolicy::OverwriteChanged {
            prepare_new_in_place(inputs, place)
        } else {
            decision(SaveGameError::ChangedElsewhere(place.path.clone()))
        };
    };
    if policy == ConflictPolicy::Stop && !stamp_matches(read.stamp, place.stamp, inputs.known) {
        return decision(SaveGameError::ChangedElsewhere(place.path.clone()));
    }
    let expected = read.stamp;
    let file = match decode_read(&place.path, read) {
        Decoded::Text(file) => file,
        Decoded::Unsupported => {
            return decision(SaveGameError::EncodingUnsupported(place.path.clone()));
        }
    };
    let replacement = normalize_line_endings(inputs.pgn, file.line_ending());
    let target = InPlaceTarget {
        place,
        file: &file,
        replacement: &replacement,
        expected,
    };
    match locate_game(file.text(), place) {
        Located::Range { index, range } => target.finish(Some(range), index),
        Located::Empty => target.finish(None, 0),
        Located::Missing => decision(SaveGameError::GameMissing {
            path: place.path.clone(),
            index: place.index,
        }),
        Located::Ambiguous => decision(SaveGameError::AmbiguousGame {
            path: place.path.clone(),
            index: place.index,
        }),
    }
}

struct InPlaceTarget<'a> {
    place: &'a FilePlace,
    file: &'a FileText,
    replacement: &'a str,
    expected: FileStamp,
}

impl InPlaceTarget<'_> {
    fn finish(
        &self,
        range: Option<Range<usize>>,
        index: usize,
    ) -> Result<PlanResult, SaveGameError> {
        let bytes = match edit_bytes(self.file, range, self.replacement) {
            Ok(bytes) => bytes,
            Err(character) => {
                return decision(SaveGameError::UnrepresentableCharacter {
                    path: self.place.path.clone(),
                    character,
                });
            }
        };
        Ok(in_place_plan(
            &self.place.path,
            bytes,
            PlanExpectation::Replace {
                expected: self.expected,
            },
            PlanLocation {
                index,
                key: replacement_key(self.replacement),
            },
        ))
    }
}

fn prepare_new_in_place(
    inputs: &PrepareInputs<'_>,
    place: &FilePlace,
) -> Result<PlanResult, SaveGameError> {
    let replacement = normalize_lf(inputs.pgn);
    Ok(in_place_plan(
        &place.path,
        replacement.as_bytes().to_vec(),
        PlanExpectation::CreateNew,
        PlanLocation {
            index: 0,
            key: replacement_key(&replacement),
        },
    ))
}

fn prepare_save_as(
    inputs: &PrepareInputs<'_>,
    path: &Path,
    existing: ExistingTarget,
) -> Result<PlanResult, SaveGameError> {
    let read = inputs.port.read_file(path)?;
    let expectation = match (read, existing) {
        (Some(_), ExistingTarget::Refuse) => {
            return decision(SaveGameError::AlreadyExists(path.to_path_buf()));
        }
        (Some(read), ExistingTarget::Replace) => PlanExpectation::Replace {
            expected: read.stamp,
        },
        (None, _) => PlanExpectation::CreateNew,
    };
    let normalized = normalize_lf(inputs.pgn);
    let key = replacement_key(&normalized);
    Ok(in_place_plan(
        path,
        normalized.into_bytes(),
        expectation,
        PlanLocation { index: 0, key },
    ))
}

fn prepare_append(inputs: &PrepareInputs<'_>, path: &Path) -> Result<PlanResult, SaveGameError> {
    let Some(read) = inputs.port.read_file(path)? else {
        let normalized = normalize_lf(inputs.pgn);
        let key = replacement_key(&normalized);
        return Ok(in_place_plan(
            path,
            normalized.into_bytes(),
            PlanExpectation::CreateNew,
            PlanLocation { index: 0, key },
        ));
    };
    let expected = read.stamp;
    let file = match decode_read(path, read) {
        Decoded::Text(file) => file,
        Decoded::Unsupported => {
            return decision(SaveGameError::EncodingUnsupported(path.to_path_buf()));
        }
    };
    let normalized = normalize_line_endings(inputs.pgn, file.line_ending());
    let bytes = match append_bytes(&file, &normalized) {
        Ok(bytes) => bytes,
        Err(character) => {
            return decision(SaveGameError::UnrepresentableCharacter {
                path: path.to_path_buf(),
                character,
            });
        }
    };
    let index = game_count(file.text());
    let key = replacement_key(&normalized);
    Ok(in_place_plan(
        path,
        bytes,
        PlanExpectation::Replace { expected },
        PlanLocation { index, key },
    ))
}
