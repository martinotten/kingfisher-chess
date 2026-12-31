//! Deciding bytes, expectation and game place before the port writes.

use std::ops::Range;
use std::path::Path;

use kingfisher_domain::parse_pgn::{parse_game, split_games};

use crate::locate_game::{FilePlace, FileStamp, FileText, GameKey, normalize_line_endings};

use super::encode_file::{
    append_bytes, append_text, edit_bytes, edit_text, normalize_lf, utf8_bytes,
};
use super::error::SaveGameError;
use crate::locate_game::{Located, locate_game, replacement_key};

use super::find_game::{game_count, rewritten_game};
use super::port::{PlanExpectation, ReadFile, SaveFilePort, SavePlan};
use super::save_request::{ConflictPolicy, EncodingPolicy, ExistingTarget, SaveTarget};

/// Shared inputs for building one save plan.
pub(super) struct PrepareInputs<'a> {
    pub(super) port: &'a dyn SaveFilePort,
    pub(super) pgn: &'a str,
    pub(super) known: Option<FileStamp>,
    pub(super) encoding: EncodingPolicy,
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

fn decision(error: SaveGameError) -> Result<PlanResult, SaveGameError> {
    Ok(PlanResult::Decision(error))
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

fn same_game_range(file: &FileText, index: usize, pgn: &str) -> Option<Range<usize>> {
    let ranges = split_games(file.text());
    let range = ranges.get(index)?.clone();
    let slice = file.text().get(range.clone())?;
    (parse_game(slice).tree == parse_game(pgn).tree).then_some(range)
}

enum Location {
    Range { index: usize, range: Range<usize> },
    Empty,
}

struct ResolveInputs<'a> {
    file: &'a FileText,
    place: &'a FilePlace,
    pgn: &'a str,
    stamp_ok: bool,
    policy: ConflictPolicy,
}

impl ResolveInputs<'_> {
    fn resolve(&self) -> Result<Location, SaveGameError> {
        if self.policy == ConflictPolicy::Stop && !self.stamp_ok {
            return same_game_range(self.file, self.place.index, self.pgn)
                .map(|range| Location::Range {
                    index: self.place.index,
                    range,
                })
                .ok_or_else(|| SaveGameError::ChangedElsewhere(self.place.path.clone()));
        }
        match locate_game(self.file.text(), self.place) {
            Located::Range { index, range } => Ok(Location::Range { index, range }),
            Located::Empty => Ok(Location::Empty),
            Located::Missing if self.policy == ConflictPolicy::OverwriteChanged => {
                self.resolve_rewritten()
            }
            Located::Missing | Located::Ambiguous => self.resolve_missing(),
        }
    }

    fn resolve_rewritten(&self) -> Result<Location, SaveGameError> {
        if game_count(self.file.text()) == 0 {
            return Ok(Location::Empty);
        }
        match rewritten_game(self.file.text(), self.place.index, self.pgn) {
            Some((index, range)) => Ok(Location::Range { index, range }),
            None => self.resolve_missing(),
        }
    }

    fn resolve_missing(&self) -> Result<Location, SaveGameError> {
        if let Some(range) = same_game_range(self.file, self.place.index, self.pgn) {
            return Ok(Location::Range {
                index: self.place.index,
                range,
            });
        }
        if matches!(
            locate_game(self.file.text(), self.place),
            Located::Ambiguous
        ) {
            Err(SaveGameError::AmbiguousGame {
                path: self.place.path.clone(),
                index: self.place.index,
            })
        } else {
            Err(SaveGameError::GameMissing {
                path: self.place.path.clone(),
                index: self.place.index,
            })
        }
    }
}

struct InPlaceTarget<'a> {
    place: &'a FilePlace,
    file: &'a FileText,
    replacement: &'a str,
    expected: FileStamp,
    encoding: EncodingPolicy,
}

impl InPlaceTarget<'_> {
    fn finish(
        &self,
        range: Option<Range<usize>>,
        index: usize,
    ) -> Result<PlanResult, SaveGameError> {
        let bytes = match self.encoding {
            EncodingPolicy::KeepFile => match edit_bytes(self.file, range, self.replacement) {
                Ok(bytes) => bytes,
                Err(character) => {
                    return decision(SaveGameError::UnrepresentableCharacter {
                        path: self.place.path.clone(),
                        character,
                    });
                }
            },
            EncodingPolicy::ConvertToUtf8 => {
                let text = edit_text(self.file, range, self.replacement);
                utf8_bytes(self.file.has_bom(), &text)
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
    let expected = read.stamp;
    let stamp_ok = stamp_matches(expected, place.stamp, inputs.known);
    let file = match decode_read(&place.path, read) {
        Decoded::Text(file) => file,
        Decoded::Unsupported => {
            return decision(SaveGameError::EncodingUnsupported(place.path.clone()));
        }
    };
    let location = match (ResolveInputs {
        file: &file,
        place,
        pgn: inputs.pgn,
        stamp_ok,
        policy,
    })
    .resolve()
    {
        Ok(location) => location,
        Err(error) => return decision(error),
    };
    let replacement = normalize_line_endings(inputs.pgn, file.line_ending());
    let target = InPlaceTarget {
        place,
        file: &file,
        replacement: &replacement,
        expected,
        encoding: inputs.encoding,
    };
    match location {
        Location::Range { index, range } => target.finish(Some(range), index),
        Location::Empty => target.finish(None, 0),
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
    let bytes = match inputs.encoding {
        EncodingPolicy::KeepFile => match append_bytes(&file, &normalized) {
            Ok(bytes) => bytes,
            Err(character) => {
                return decision(SaveGameError::UnrepresentableCharacter {
                    path: path.to_path_buf(),
                    character,
                });
            }
        },
        EncodingPolicy::ConvertToUtf8 => {
            let text = append_text(&file, &normalized);
            utf8_bytes(file.has_bom(), &text)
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
