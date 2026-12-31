//! Lets a second start of the program hand over what it was asked to open.
//!
//! Two programs on one profile would overwrite each other's session. The first
//! start therefore locks the profile and listens on the loopback address; its
//! port and a random token lie in a file that only the user can read. A later
//! start sends its arguments there and ends.

use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::time::{Duration, Instant};

use rand::RngCore as _;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt as _, AsyncReadExt as _, AsyncWriteExt as _};
use tokio::runtime::Handle;

#[cfg(test)]
mod tests;

/// Locked as long as a program uses the profile.
const LOCK_FILE: &str = "running.lock";
/// Tells later starts where the first one listens.
const PLACE_FILE: &str = "running.json";
/// Longest list of arguments the first program reads.
const MAX_BYTES: u64 = 1024 * 1024;
/// Time for one step of a conversation on the same computer.
const ANSWER_TIME: Duration = Duration::from_secs(2);
/// Pause before the profile is looked at again.
const PAUSE: Duration = Duration::from_millis(100);
const TAKEN: &str = "taken";

/// What a start of the program was asked to open.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handover {
    /// The folder that relative paths start from.
    pub folder: OsString,
    /// The arguments without the name of the program.
    pub arguments: Vec<OsString>,
}

/// How a start of the program goes on.
pub enum Start {
    /// The profile was free; this program is the one that runs.
    First(RunningProgram),
    /// The program that already runs opens everything.
    HandedOver,
    /// Another program uses the profile but does not answer.
    Unanswered,
}

/// The one program that uses a profile. The profile is free again once this is dropped.
pub struct RunningProgram {
    _lock: File,
    listener: TcpListener,
    token: String,
}

#[derive(Serialize, Deserialize)]
struct Place {
    port: u16,
    token: String,
}

#[derive(Serialize, Deserialize)]
struct Letter {
    token: String,
    handover: Handover,
}

/// Claims the profile in `folder`, or hands over to the program that uses it.
///
/// A program that is just starting or ending may need a moment; `patience` says
/// how long to wait for it.
///
/// # Errors
///
/// Returns an error when the profile cannot be locked at all.
pub fn start(folder: &Path, handover: &Handover, patience: Duration) -> io::Result<Start> {
    fs::create_dir_all(folder)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(folder.join(LOCK_FILE))?;
    let begin = Instant::now();
    loop {
        match lock.try_lock() {
            Ok(()) => return RunningProgram::announce(folder, lock).map(Start::First),
            Err(TryLockError::WouldBlock) => {}
            Err(TryLockError::Error(error)) => return Err(error),
        }
        if hand_over(folder, handover).is_ok() {
            return Ok(Start::HandedOver);
        }
        if begin.elapsed() >= patience {
            return Ok(Start::Unanswered);
        }
        std::thread::sleep(PAUSE);
    }
}

fn hand_over(folder: &Path, handover: &Handover) -> io::Result<()> {
    let place: Place = serde_json::from_slice(&fs::read(folder.join(PLACE_FILE))?)?;
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, place.port))?;
    stream.set_read_timeout(Some(ANSWER_TIME))?;
    stream.set_write_timeout(Some(ANSWER_TIME))?;
    let mut letter = serde_json::to_vec(&Letter {
        token: place.token,
        handover: handover.clone(),
    })?;
    letter.push(b'\n');
    stream.write_all(&letter)?;
    let mut answer = String::new();
    BufReader::new(stream.take(16)).read_line(&mut answer)?;
    if answer.trim_end() == TAKEN {
        Ok(())
    } else {
        Err(io::Error::other("the running program did not take over"))
    }
}

impl RunningProgram {
    fn announce(folder: &Path, lock: File) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let token = random_token();
        let place = Place {
            port: listener.local_addr()?.port(),
            token: token.clone(),
        };
        write_private(&folder.join(PLACE_FILE), &serde_json::to_vec(&place)?)?;
        Ok(Self {
            _lock: lock,
            listener,
            token,
        })
    }

    /// Passes everything later starts hand over to `take` until the runtime ends.
    ///
    /// `take` returns whether it could take it; otherwise the later start tries again.
    pub fn listen(self, runtime: &Handle, take: impl Fn(Handover) -> bool + Send + Sync + 'static) {
        runtime.spawn(self.serve(take));
    }

    async fn serve(self, take: impl Fn(Handover) -> bool + Send + Sync) {
        let Ok(listener) = tokio::net::TcpListener::from_std(self.listener) else {
            // Without a listener the lock alone still protects the profile.
            return std::future::pending().await;
        };
        loop {
            let received = receive_next(&listener, &self.token, &take).await;
            if received.is_err() {
                tokio::time::sleep(PAUSE).await;
            }
        }
    }
}

async fn receive_next(
    listener: &tokio::net::TcpListener,
    token: &str,
    take: &(impl Fn(Handover) -> bool + Sync),
) -> io::Result<()> {
    let (mut stream, _) = listener.accept().await?;
    let (reader, mut writer) = stream.split();
    let mut line = Vec::new();
    let mut reader = tokio::io::BufReader::new(reader.take(MAX_BYTES));
    tokio::time::timeout(ANSWER_TIME, reader.read_until(b'\n', &mut line)).await??;
    let letter: Letter = serde_json::from_slice(&line)?;
    if letter.token == token && take(letter.handover) {
        writer.write_all(TAKEN.as_bytes()).await?;
        writer.write_all(b"\n").await?;
    }
    Ok(())
}

fn random_token() -> String {
    let mut bytes = [0_u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut bytes);
    bytes.iter().fold(String::new(), |mut token, byte| {
        let _written = write!(token, "{byte:02x}");
        token
    })
}

/// Replaces `path` by a file that other users of the computer cannot read.
fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)?.write_all(bytes)
}
