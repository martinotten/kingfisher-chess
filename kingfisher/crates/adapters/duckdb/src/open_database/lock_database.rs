//! Holds a DuckDB file lock in a second process for lock tests.

use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};

/// A child process holding an open transaction on one database file.
pub(crate) struct HeldLock {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
}

impl Drop for HeldLock {
    fn drop(&mut self) {
        self.stdin.take();
        if let Some(mut child) = self.child.take() {
            let _wait = child.wait();
        }
    }
}

#[allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "the lock test re-executes this test binary because DuckDB shares one file instance inside a process"
)]
pub(crate) fn hold_in_child_process(path: &Path) -> HeldLock {
    let executable = std::env::current_exe().expect("test executable path");
    let mut child = Command::new(executable)
        .args([
            "--exact",
            "open_database::lock_database::lock_holder_process",
            "--nocapture",
        ])
        .env("KF_HOLD_LOCK", path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn lock holder");
    let stdout = child.stdout.take().expect("child stdout");
    let mut reader = BufReader::new(stdout);
    wait_until_locked(&mut reader);
    let stdin = child.stdin.take();
    HeldLock {
        child: Some(child),
        stdin,
    }
}

fn wait_until_locked(reader: &mut BufReader<impl std::io::Read>) {
    let mut line = String::new();
    for _ in 0..100 {
        line.clear();
        let count = reader.read_line(&mut line).expect("read holder output");
        if count == 0 {
            break;
        }
        if line.trim() == "locked" {
            return;
        }
    }
    panic!("lock holder did not report the lock");
}

#[test]
fn lock_holder_process() {
    let Ok(path) = std::env::var("KF_HOLD_LOCK") else {
        return;
    };
    let connection = duckdb::Connection::open(path).expect("open database in holder");
    connection
        .execute_batch("BEGIN TRANSACTION;")
        .expect("begin holder transaction");
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "locked").expect("write marker");
    stdout.flush().expect("flush marker");
    let mut line = String::new();
    let _read = std::io::stdin().read_line(&mut line);
    drop(connection);
}

#[test]
fn an_empty_or_incomplete_holder_output_is_reported() {
    let result = std::panic::catch_unwind(|| {
        let reader = std::io::Cursor::new(Vec::<u8>::new());
        let mut buffered = BufReader::new(reader);
        wait_until_locked(&mut buffered);
    });
    assert!(result.is_err());
}

#[test]
fn dropping_a_lock_holder_without_a_child_is_harmless() {
    let holder = HeldLock {
        child: None,
        stdin: None,
    };
    drop(holder);
}
