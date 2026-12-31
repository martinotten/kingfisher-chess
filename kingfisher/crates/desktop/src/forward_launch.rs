//! Brings what every start of the program asks for to its one window.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use kingfisher_app::open_game::{Launch, parse_command_line};
use kingfisher_network::forward_launch::{Handover, Start, start};
use tokio::runtime::Handle;

/// Time a program that is starting or ending has to answer or to free its profile.
const PATIENCE: Duration = Duration::from_secs(10);

/// What this start of the program has to do.
pub enum Role {
    /// Open the window; the queue holds everything it has to open.
    Run(UnboundedSender<Launch>, UnboundedReceiver<Launch>),
    /// End, because the running program opens everything.
    HandedOver,
    /// End, because the profile is in use by a program that does not answer.
    Blocked,
}

/// A queue that starts with `launch`.
pub fn queue_launch(launch: Launch) -> (UnboundedSender<Launch>, UnboundedReceiver<Launch>) {
    let (sender, receiver) = unbounded();
    drop(sender.unbounded_send(launch));
    (sender, receiver)
}

/// Queues `arguments` here, or hands them to the program that uses the profile.
///
/// A profile that cannot be locked does not keep the program from starting: the
/// window then reports that its folder is not available.
pub fn choose_role(profile: &Path, arguments: Vec<OsString>, runtime: &Handle) -> Role {
    let folder = std::env::current_dir().unwrap_or_default().into_os_string();
    let handover = Handover { folder, arguments };
    let (sender, receiver) = queue_launch(read_handover(&handover));
    match start(profile, &handover, PATIENCE) {
        Ok(Start::First(program)) => {
            let queue = sender.clone();
            program.listen(runtime, move |handover| {
                queue.unbounded_send(read_handover(&handover)).is_ok()
            });
        }
        Ok(Start::HandedOver) => return Role::HandedOver,
        Ok(Start::Unanswered) => return Role::Blocked,
        Err(error) => eprintln!("the profile cannot be locked: {error}"),
    }
    Role::Run(sender, receiver)
}

/// Queues files and links that the operating system passes to the running program.
pub fn queue_urls(queue: &UnboundedSender<Launch>, urls: Vec<String>) {
    let urls: Vec<_> = urls.into_iter().map(OsString::from).collect();
    drop(queue.unbounded_send(parse_command_line(&urls, Path::new(""))));
}

fn read_handover(handover: &Handover) -> Launch {
    parse_command_line(&handover.arguments, &PathBuf::from(&handover.folder))
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;
    use crate::start_runtime::{start_runtime, stop_runtime};

    fn running(role: Role) -> (UnboundedSender<Launch>, UnboundedReceiver<Launch>) {
        match role {
            Role::Run(sender, receiver) => (sender, receiver),
            Role::HandedOver | Role::Blocked => panic!("this start runs"),
        }
    }

    fn next(queue: &mut UnboundedReceiver<Launch>) -> Launch {
        futures_util::FutureExt::now_or_never(futures_util::StreamExt::next(queue))
            .flatten()
            .expect("something was queued")
    }

    #[test]
    fn a_later_start_fills_the_queue_of_the_first() {
        let runtime = start_runtime().expect("runtime starts");
        let profile = tempdir().expect("folder");
        let first = choose_role(profile.path(), vec!["one.pgn".into()], runtime.handle());
        let (_queue, mut launches) = running(first);
        let here = std::env::current_dir().expect("current folder");
        assert_eq!(next(&mut launches).paths, [here.join("one.pgn")]);
        let later = vec!["two.pgn".into(), "https://example.com/x".into()];
        let later = choose_role(profile.path(), later, runtime.handle());
        assert!(matches!(later, Role::HandedOver));
        let launch = next(&mut launches);
        assert_eq!(launch.paths, [here.join("two.pgn")]);
        assert_eq!(launch.errors.len(), 1);
        stop_runtime(runtime);
    }

    #[test]
    fn a_profile_that_cannot_be_locked_still_starts() {
        let runtime = start_runtime().expect("runtime starts");
        let file = tempfile::NamedTempFile::new().expect("file");
        let role = choose_role(file.path(), Vec::new(), runtime.handle());
        let (_queue, mut launches) = running(role);
        assert!(next(&mut launches).paths.is_empty());
        stop_runtime(runtime);
    }

    #[test]
    fn files_and_links_of_the_system_are_queued() {
        let (queue, mut launches) = queue_launch(Launch::default());
        next(&mut launches);
        let link = "kingfisher-chess://import?url=https://lichess.org/abcdefgh";
        queue_urls(&queue, vec!["file:///games/a%20b.pgn".into(), link.into()]);
        let launch = next(&mut launches);
        #[cfg(unix)]
        assert_eq!(launch.paths, [PathBuf::from("/games/a b.pgn")]);
        assert_eq!(launch.links, ["https://lichess.org/abcdefgh"]);
    }
}
