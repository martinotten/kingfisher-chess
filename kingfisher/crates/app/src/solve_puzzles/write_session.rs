//! Debounced session saves: encode on the state thread, write in a job.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use super::describe_session::PuzzleSession;
use super::error::SolvePuzzlesError;
use super::port::PuzzleSessionPort;
use super::store_session::encode_session;

/// Default debounce before a started or ended puzzle is stored.
pub const SESSION_DEBOUNCE_MS: u64 = 300;

#[derive(Clone, Copy)]
struct WritePayload<'a> {
    number: u64,
    database: &'a Path,
    bytes: &'a [u8],
}

/// Orders session writes and deletes for one database file.
#[derive(Clone)]
pub(crate) struct WriteGate {
    inner: Arc<WriteGateInner>,
}

struct WriteGateInner {
    state: Mutex<GateState>,
}

struct GateState {
    written: Option<u64>,
    next: u64,
}

impl WriteGate {
    /// Creates an empty gate with number 1 as the next operation.
    pub(crate) fn new() -> Self {
        Self {
            inner: Arc::new(WriteGateInner {
                state: Mutex::new(GateState {
                    written: None,
                    next: 1,
                }),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, GateState> {
        self.inner
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Allocates the next operation number in this gate's order.
    pub(crate) fn allocate(&self) -> u64 {
        let mut state = self.lock();
        let number = state.next;
        state.next = state.next.saturating_add(1);
        number
    }

    /// Whether both handles refer to the same gate.
    pub(crate) fn same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }

    /// Writes one ordered operation unless a newer operation already finished.
    fn write_ordered(
        &self,
        sessions: &dyn PuzzleSessionPort,
        write: WritePayload<'_>,
    ) -> Result<(), SolvePuzzlesError> {
        let mut state = self.lock();
        if state.written.is_some_and(|written| write.number <= written) {
            return Ok(());
        }
        sessions.write_session(write.database, write.bytes)?;
        state.written = Some(
            state
                .written
                .map_or(write.number, |written| written.max(write.number)),
        );
        Ok(())
    }

    /// Deletes the session file unless a newer operation already finished.
    pub(crate) fn delete_ordered(
        &self,
        number: u64,
        sessions: &dyn PuzzleSessionPort,
        database: &Path,
    ) -> Result<(), SolvePuzzlesError> {
        let mut state = self.lock();
        if state.written.is_some_and(|written| number <= written) {
            return Ok(());
        }
        sessions.delete_session(database)?;
        state.written = Some(state.written.map_or(number, |written| written.max(number)));
        Ok(())
    }
}

/// Tracks pending session changes and the one write in flight.
pub struct SessionWriter {
    debounce: Duration,
    revision: u64,
    written_revision: u64,
    due_at: Option<Duration>,
    in_flight: Option<u64>,
    failure_reported: bool,
    gate: WriteGate,
}

impl SessionWriter {
    /// Creates a writer with the standard debounce.
    pub fn new() -> Self {
        Self::with_debounce(Duration::from_millis(SESSION_DEBOUNCE_MS))
    }

    /// Creates a writer with an explicit debounce.
    pub fn with_debounce(debounce: Duration) -> Self {
        Self::with_gate_and_debounce(debounce, WriteGate::new())
    }

    /// Creates a writer with the standard debounce and an existing gate.
    pub(super) fn with_gate(gate: WriteGate) -> Self {
        Self::with_gate_and_debounce(Duration::from_millis(SESSION_DEBOUNCE_MS), gate)
    }

    fn with_gate_and_debounce(debounce: Duration, gate: WriteGate) -> Self {
        Self {
            debounce,
            revision: 0,
            written_revision: 0,
            due_at: None,
            in_flight: None,
            failure_reported: false,
            gate,
        }
    }

    /// The ordering gate shared by this writer and its requests.
    pub(super) fn gate(&self) -> WriteGate {
        self.gate.clone()
    }

    /// Marks a session change, optionally starting the save debounce.
    pub fn changed(&mut self, now: Option<Duration>) {
        self.revision = self.revision.saturating_add(1);
        if let Some(now) = now
            && self.due_at.is_none()
        {
            self.due_at = Some(now.saturating_add(self.debounce));
        }
    }

    /// Whether an unwritten change exists.
    pub const fn is_pending(&self) -> bool {
        self.revision != self.written_revision
    }

    /// Time at which the debounced save becomes due, when one is scheduled.
    pub const fn deadline(&self) -> Option<Duration> {
        if self.in_flight.is_some() {
            return None;
        }
        self.due_at
    }

    /// Builds a write request when the debounce is due.
    pub fn take_request(
        &mut self,
        snapshot: SessionSnapshot<'_>,
        now: Duration,
    ) -> Result<Option<SessionWriteRequest>, SolvePuzzlesError> {
        if snapshot.memory_only || self.in_flight.is_some() || !self.is_pending() {
            return Ok(None);
        }
        let Some(due) = self.due_at else {
            return Ok(None);
        };
        if now < due {
            return Ok(None);
        }
        self.schedule_request(snapshot)
    }

    /// Builds an immediate write request for closing the program.
    pub fn take_flush_request(
        &mut self,
        snapshot: SessionSnapshot<'_>,
    ) -> Result<Option<SessionWriteRequest>, SolvePuzzlesError> {
        if snapshot.memory_only || !self.is_pending() {
            return Ok(None);
        }
        self.schedule_request(snapshot)
    }

    fn schedule_request(
        &mut self,
        snapshot: SessionSnapshot<'_>,
    ) -> Result<Option<SessionWriteRequest>, SolvePuzzlesError> {
        let bytes = encode_session(snapshot.session)?;
        self.due_at = None;
        Ok(Some(self.issue(
            snapshot.database.to_path_buf(),
            bytes,
            snapshot.sessions,
        )))
    }

    fn issue(
        &mut self,
        database: PathBuf,
        bytes: Vec<u8>,
        sessions: Arc<dyn PuzzleSessionPort>,
    ) -> SessionWriteRequest {
        let number = self.gate.allocate();
        self.in_flight = Some(number);
        SessionWriteRequest {
            revision: self.revision,
            number,
            database,
            bytes,
            sessions,
            gate: self.gate.clone(),
        }
    }

    /// Whether `result` belongs to the write this writer is waiting for.
    pub(super) fn matches(&self, result: &SessionWriteResult) -> bool {
        self.gate.same(&result.gate) && self.in_flight == Some(result.number)
    }

    /// Whether a write request is waiting for its result.
    pub(super) fn is_writing(&self) -> bool {
        self.in_flight.is_some()
    }

    /// Marks a loaded session as having an unsaved restored state.
    pub(super) fn mark_pending(&mut self) {
        self.revision = self.revision.saturating_add(1);
    }

    /// Issues a request for already encoded session bytes.
    pub(super) fn take_raw_request(
        &mut self,
        database: &Path,
        bytes: &[u8],
        sessions: Arc<dyn PuzzleSessionPort>,
    ) -> SessionWriteRequest {
        self.due_at = None;
        let number = self.gate.allocate();
        self.in_flight = Some(number);
        SessionWriteRequest {
            revision: self.revision,
            number,
            database: database.to_path_buf(),
            bytes: bytes.to_vec(),
            sessions,
            gate: self.gate.clone(),
        }
    }

    /// Takes in a finished write; only the first failure of a streak returns
    /// an error. The pending change stays and is retried on the next change.
    pub fn take_result(&mut self, result: SessionWriteResult) -> Result<bool, SolvePuzzlesError> {
        if !self.matches(&result) {
            return Ok(false);
        }
        self.in_flight = None;
        match result.outcome {
            Ok(()) => {
                self.written_revision = result.revision;
                self.failure_reported = false;
                Ok(true)
            }
            Err(error) => {
                let report = !self.failure_reported;
                self.failure_reported = true;
                if report { Err(error) } else { Ok(false) }
            }
        }
    }
}

impl Default for SessionWriter {
    fn default() -> Self {
        Self::new()
    }
}

/// Inputs of one session snapshot to store.
pub struct SessionSnapshot<'a> {
    /// Session state to encode.
    pub session: &'a PuzzleSession,
    /// Database key of the session file.
    pub database: &'a Path,
    /// Session file port.
    pub sessions: Arc<dyn PuzzleSessionPort>,
    /// Whether a newer-format file must stay untouched.
    pub memory_only: bool,
}

/// A sendable snapshot of the session waiting to be written.
pub struct SessionWriteRequest {
    revision: u64,
    number: u64,
    database: PathBuf,
    bytes: Vec<u8>,
    sessions: Arc<dyn PuzzleSessionPort>,
    gate: WriteGate,
}

impl SessionWriteRequest {
    /// Revision of the session captured in this request.
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Number of the overwritten bytes; exposed for tests and logs.
    pub const fn bytes_len(&self) -> usize {
        self.bytes.len()
    }

    /// Runs the blocking write through the session port in gate order.
    pub fn run(self) -> SessionWriteResult {
        let outcome = self.gate.write_ordered(
            self.sessions.as_ref(),
            WritePayload {
                number: self.number,
                database: &self.database,
                bytes: &self.bytes,
            },
        );
        SessionWriteResult {
            revision: self.revision,
            number: self.number,
            outcome,
            gate: self.gate,
        }
    }
}

/// The result of one session write request.
pub struct SessionWriteResult {
    revision: u64,
    number: u64,
    outcome: Result<(), SolvePuzzlesError>,
    gate: WriteGate,
}

impl SessionWriteResult {
    /// Revision that was written.
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether the port reported a storage failure.
    pub(super) fn failed(&self) -> bool {
        self.outcome.is_err()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    #[derive(Default)]
    struct Port {
        writes: StdMutex<Vec<Vec<u8>>>,
        deleted: StdMutex<Vec<PathBuf>>,
    }

    impl PuzzleSessionPort for Port {
        fn read_session(&self, _database: &Path) -> Result<Option<Vec<u8>>, SolvePuzzlesError> {
            Ok(None)
        }

        fn quarantine_session(&self, _database: &Path) -> Result<PathBuf, SolvePuzzlesError> {
            Ok(PathBuf::from("backup"))
        }

        fn write_session(&self, _database: &Path, bytes: &[u8]) -> Result<(), SolvePuzzlesError> {
            self.writes.lock().unwrap().push(bytes.to_vec());
            Ok(())
        }

        fn delete_session(&self, database: &Path) -> Result<(), SolvePuzzlesError> {
            self.deleted.lock().unwrap().push(database.to_path_buf());
            Ok(())
        }
    }

    #[test]
    fn gate_skips_older_operations_and_recovers_from_a_poisoned_lock() {
        let gate = WriteGate::new();
        let first = gate.allocate();
        let second = gate.allocate();
        let port = Port::default();
        let path = Path::new("db.duckdb");
        assert!(port.read_session(path).unwrap().is_none());
        assert_eq!(
            port.quarantine_session(path).unwrap(),
            PathBuf::from("backup")
        );
        gate.write_ordered(
            &port,
            WritePayload {
                number: second,
                database: path,
                bytes: b"new",
            },
        )
        .unwrap();
        gate.write_ordered(
            &port,
            WritePayload {
                number: first,
                database: path,
                bytes: b"old",
            },
        )
        .unwrap();
        gate.delete_ordered(first, &port, path).unwrap();
        assert_eq!(port.writes.lock().unwrap().len(), 1);
        assert!(port.deleted.lock().unwrap().is_empty());
        port.delete_session(path).unwrap();
        assert_eq!(port.deleted.lock().unwrap().len(), 1);
        let poison = gate.clone();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _guard = poison.lock();
            panic!("poison gate");
        }));
        assert!(result.is_err());
        assert!(gate.allocate() > second);
        let result = SessionWriter::new()
            .take_result(SessionWriteResult {
                revision: 0,
                number: 99,
                outcome: Ok(()),
                gate: WriteGate::new(),
            })
            .unwrap();
        assert!(!result);
    }

    #[test]
    fn writer_rejects_a_result_from_another_gate() {
        let mut writer = SessionWriter::new();
        writer.changed(Some(Duration::ZERO));
        let session = PuzzleSession::new(super::super::describe_filter::PuzzleFilter::default(), 1);
        let port: Arc<dyn PuzzleSessionPort> = Arc::new(Port::default());
        let request = writer
            .take_flush_request(SessionSnapshot {
                session: &session,
                database: Path::new("db.duckdb"),
                sessions: port,
                memory_only: false,
            })
            .unwrap()
            .expect("flush request");
        let mut result = request.run();
        result.gate = WriteGate::new();
        assert!(!writer.take_result(result).unwrap());
    }
}
