#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    reason = "tests run the listener on a runtime of their own"
)]

use std::sync::mpsc;

use tempfile::tempdir;
use tokio::runtime::Runtime;

use super::*;

const NO_PATIENCE: Duration = Duration::ZERO;

fn handover(argument: &str) -> Handover {
    Handover {
        folder: OsString::from("/work"),
        arguments: vec![OsString::from(argument)],
    }
}

fn first(folder: &Path) -> RunningProgram {
    match start(folder, &handover("first.pgn"), NO_PATIENCE).unwrap() {
        Start::First(program) => program,
        Start::HandedOver | Start::Unanswered => panic!("the profile was free"),
    }
}

/// A running program and what later starts handed to it.
fn listening(folder: &Path) -> (Runtime, mpsc::Receiver<Handover>) {
    let runtime = Runtime::new().unwrap();
    let (sender, receiver) = mpsc::channel();
    first(folder).listen(runtime.handle(), move |handover| {
        sender.send(handover).is_ok()
    });
    (runtime, receiver)
}

fn place(folder: &Path) -> Place {
    serde_json::from_slice(&fs::read(folder.join(PLACE_FILE)).unwrap()).unwrap()
}

/// Sends `letter` to the running program and returns its answer.
fn answer_to(folder: &Path, letter: &str) -> String {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, place(folder).port)).unwrap();
    stream.write_all(letter.as_bytes()).unwrap();
    stream.write_all(b"\n").unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    answer
}

#[test]
fn later_starts_hand_over_their_arguments() {
    let folder = tempdir().unwrap();
    let profile = folder.path().join("new/profile");
    let (_runtime, received) = listening(&profile);
    for name in ["a.pgn", "b ü.pgn"] {
        let later = start(&profile, &handover(name), NO_PATIENCE).unwrap();
        assert!(matches!(later, Start::HandedOver));
        assert_eq!(received.recv().unwrap(), handover(name));
    }
}

#[cfg(unix)]
#[test]
fn names_that_are_no_text_arrive_unchanged() {
    use std::os::unix::ffi::OsStringExt as _;
    let folder = tempdir().unwrap();
    let (_runtime, received) = listening(folder.path());
    let odd = Handover {
        folder: OsString::from_vec(vec![b'/', 0xff]),
        arguments: vec![OsString::from_vec(vec![0xfe, b'.'])],
    };
    start(folder.path(), &odd, NO_PATIENCE).unwrap();
    assert_eq!(received.recv().unwrap(), odd);
}

#[test]
fn a_program_that_does_not_answer_keeps_its_profile() {
    let folder = tempdir().unwrap();
    let silent = first(folder.path());
    fs::remove_file(folder.path().join(PLACE_FILE)).unwrap();
    let later = start(folder.path(), &handover("a.pgn"), NO_PATIENCE).unwrap();
    assert!(matches!(later, Start::Unanswered));
    drop(silent);
    drop(first(folder.path()));
}

#[test]
fn a_start_waits_for_a_program_that_is_ending() {
    let folder = tempdir().unwrap();
    let (runtime, received) = listening(folder.path());
    // The window is gone, so nobody takes what arrives.
    drop(received);
    let profile = folder.path().to_path_buf();
    let patience = Duration::from_secs(20);
    let later = std::thread::spawn(move || start(&profile, &handover("a.pgn"), patience).unwrap());
    std::thread::sleep(PAUSE * 3);
    assert!(!later.is_finished());
    drop(runtime);
    assert!(matches!(later.join().unwrap(), Start::First(_)));
}

#[test]
fn strangers_and_nonsense_are_not_taken() {
    let folder = tempdir().unwrap();
    let (_runtime, received) = listening(folder.path());
    let letter = |token: String| {
        let handover = handover("a.pgn");
        serde_json::to_string(&Letter { token, handover }).unwrap()
    };
    assert_eq!(answer_to(folder.path(), &letter("guessed".to_owned())), "");
    assert_eq!(answer_to(folder.path(), "no letter"), "");
    assert!(received.try_recv().is_err());
    let known = place(folder.path()).token;
    assert_eq!(answer_to(folder.path(), &letter(known)), "taken\n");
    assert_eq!(received.recv().unwrap(), handover("a.pgn"));
}

#[test]
fn an_answer_other_than_taken_is_no_success() {
    let folder = tempdir().unwrap();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let stranger = Place {
        port: listener.local_addr().unwrap().port(),
        token: String::new(),
    };
    let bytes = serde_json::to_vec(&stranger).unwrap();
    fs::write(folder.path().join(PLACE_FILE), bytes).unwrap();
    let server = std::thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        let mut reader = BufReader::new(stream);
        reader.read_line(&mut String::new()).unwrap();
        reader.get_mut().write_all(b"HTTP/1.1 400\r\n").unwrap();
    });
    assert!(hand_over(folder.path(), &handover("a.pgn")).is_err());
    server.join().unwrap();
}

#[cfg(unix)]
#[test]
fn only_the_user_can_read_the_token() {
    use std::os::unix::fs::PermissionsExt as _;
    let folder = tempdir().unwrap();
    fs::write(folder.path().join(PLACE_FILE), "readable by all").unwrap();
    let _program = first(folder.path());
    let metadata = fs::metadata(folder.path().join(PLACE_FILE)).unwrap();
    assert_eq!(metadata.permissions().mode() & 0o777, 0o600);
    assert_eq!(place(folder.path()).token.len(), 64);
}

#[test]
fn tokens_differ_from_start_to_start() {
    assert_ne!(random_token(), random_token());
}

#[test]
fn a_profile_that_is_no_folder_cannot_be_claimed() {
    let folder = tempdir().unwrap();
    let file = folder.path().join("file");
    fs::write(&file, "").unwrap();
    assert!(start(&file, &handover("a.pgn"), NO_PATIENCE).is_err());
}
