//! Failure of an engine catalogue or archive operation.

use crate::allow_network::RequestError;

use super::verify_checksum::Checksum;

/// Why an engine catalogue operation failed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum EngineError {
    /// The operating system name is empty or contains unsupported characters.
    #[error("the operating system is not valid")]
    InvalidTarget,
    /// The archive download URL is not a valid HTTPS URL.
    #[error("the archive download URL is not valid")]
    InvalidDownloadUrl,
    /// The network request failed.
    #[error(transparent)]
    Request(#[from] RequestError),
    /// The catalogue or archive response could not be parsed.
    #[error("invalid engine response: {message}")]
    InvalidResponse {
        /// Description of the parse failure.
        message: String,
    },
    /// The downloaded archive did not match the catalogue checksum.
    #[error("archive checksum {actual} does not match expected {expected}")]
    ChecksumMismatch {
        /// Checksum listed in the catalogue.
        expected: Checksum,
        /// Checksum computed from the downloaded bytes.
        actual: Checksum,
    },
    /// The archive chunk could not be written to the sink.
    #[error("the archive could not be written")]
    Storage,
    /// The catalogue entry names an unsafe install path.
    #[error("the engine install path is not valid: {0}")]
    InvalidInstallPath(String),
    /// The archive contains an entry that leaves its folder or is a link.
    #[error("the engine archive contains an unsafe entry")]
    UnsafeArchive,
    /// The archive exceeds the entry or size limit.
    #[error("the engine archive is too large")]
    ArchiveTooLarge,
    /// An engine is already installed at this path.
    #[error("an engine is already installed at {0}")]
    AlreadyInstalled(std::path::PathBuf),
    /// The archive did not contain the catalogue's engine binary.
    #[error("the engine binary {0} is missing from the archive")]
    MissingEngineBinary(String),
    /// Installed engine files could not be moved to the trash.
    #[error("the engine files could not be moved to the trash")]
    Trash,
    /// The background job ended without a result.
    #[error("the background engine task failed")]
    Interrupted,
}
