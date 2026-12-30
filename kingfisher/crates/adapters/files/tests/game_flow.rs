//! End-to-end game flow tests over real files.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::panic,
    clippy::expect_used,
    reason = "integration tests fail fast on broken fixtures and use fixed indices"
)]

use std::fs;
use std::sync::Barrier;
use std::thread;
use std::time::Duration;

use kingfisher_app::arrange_tabs::{TabContent, TabId, Tabs};
use kingfisher_app::edit_game::{DatabasePlace, EditedGame, GameOrigin, Orientation, PlayChoice};
use kingfisher_app::locate_game::{
    FileStamp, FileText, LineEnding, TextEncoding, encode_text, normalize_line_endings,
};
use kingfisher_app::open_game::open_file;
use kingfisher_app::restore_session::{
    RestoreSessionError, RestoredSession, TabIssue, restore_with_debounce,
};
use kingfisher_app::save_game::{
    AutoSave, AutoSaveEvent, AutoSaveSetting, SaveIo, SaveOutcome, SaveRequest, SaveService,
};
use kingfisher_domain::game_tree::{GameTree, Glyph, Step};
use kingfisher_domain::parse_pgn::{parse_game, split_games};
use kingfisher_files::open_game::FileGameReader;
use kingfisher_files::restore_session::FileSessionPort;
use kingfisher_files::save_game::FileSavePort;
use tempfile::tempdir;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0 >> 33
    }

    fn below(&mut self, bound: usize) -> usize {
        if bound == 0 {
            0
        } else {
            (self.next() as usize) % bound
        }
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    fn shuffled(&mut self, count: usize) -> Vec<usize> {
        let mut order: Vec<usize> = (0..count).collect();
        for index in (1..order.len()).rev() {
            let swap = self.below(index + 1);
            order.swap(index, swap);
        }
        order
    }
}

struct Generated {
    bytes: Vec<u8>,
    text: String,
    encoding: TextEncoding,
    bom: bool,
    ending: LineEnding,
    games: Vec<String>,
}

fn game_template(index: usize, ending: LineEnding) -> String {
    let names = ["Müller", "Über", "Alice", "Böhm"];
    let white = names[index % names.len()];
    let black = names[(index + 1) % names.len()];
    let body = match index % 3 {
        0 => format!(
            "[Event \"Generated {index}\"]\n[White \"{white}\"]\n[Black \"{black}\"]\n[Result \"*\"]\n\n1. e4 e5 (1... c5 2. Nf3) 2. Nf3 {{plan {index}}} Nc6 *"
        ),
        1 => format!(
            "[Event \"Generated {index}\"]\n[White \"{white}\"]\n[Black \"{black}\"]\n[Result \"1-0\"]\n\n1. d4 d5 2. c4 {{queen {index}}} e6 3. Nc3 1-0"
        ),
        _ => format!(
            "[Event \"Generated {index}\"]\n[White \"{white}\"]\n[Black \"{black}\"]\n[Result \"*\"]\n\n1. c4 {{english {index}}} c5 2. Nf3 *"
        ),
    };
    normalize_line_endings(&body, ending)
}

fn generate_file(rng: &mut Rng) -> Generated {
    let game_count = 3 + rng.below(4);
    let encoding = if rng.below(2) == 0 {
        TextEncoding::Utf8
    } else {
        TextEncoding::Windows1252
    };
    let bom = encoding == TextEncoding::Utf8 && rng.below(2) == 0;
    let endings = [LineEnding::Lf, LineEnding::CrLf];
    let gaps = ["\n\n", "\r\n\r\n", "\n \n", " \r\n\t\r\n", "\n\n\n"];
    let mut text = String::new();
    if rng.below(3) == 0 {
        text.push_str(rng.pick(&gaps));
    }
    let mut games = Vec::new();
    for index in 0..game_count {
        if index > 0 {
            text.push_str(rng.pick(&gaps));
        }
        let ending = if rng.below(2) == 0 {
            LineEnding::Lf
        } else {
            *rng.pick(&endings)
        };
        let game = game_template(index, ending);
        text.push_str(&game);
        games.push(game);
    }
    if rng.below(2) == 0 {
        text.push_str(rng.pick(&gaps));
    }
    let body = encode_text(&text, encoding).unwrap();
    let mut bytes = Vec::new();
    if bom {
        bytes.extend_from_slice(&[0xef, 0xbb, 0xbf]);
    }
    bytes.extend_from_slice(&body);
    let file = FileText::decode(
        std::path::Path::new("games.pgn"),
        bytes.clone(),
        FileStamp::new(bytes.len() as u64, None, [0; 32]),
    )
    .unwrap();
    Generated {
        bytes,
        text,
        encoding,
        bom,
        ending: file.line_ending(),
        games,
    }
}

fn edit_tab(tabs: &mut Tabs, tab_id: TabId, seed: u64, round: usize) {
    let tab = tabs.tab_mut(tab_id).unwrap();
    let game = tab.content_mut().as_game_mut().unwrap();
    game.go_to_path(&[0]);
    game.set_comment(game.selected(), &format!("edit {seed} {tab_id} {round}"))
        .unwrap();
    game.toggle_glyph(game.selected(), Glyph(1)).unwrap();
    if round.is_multiple_of(2) {
        game.play_step(Step::Null, PlayChoice::NewVariation)
            .unwrap();
    }
}

fn expected_text(generated: &Generated, edited: &[(bool, String)]) -> String {
    let ranges = split_games(&generated.text);
    let mut text = String::new();
    let mut cursor = 0usize;
    for (index, range) in ranges.iter().enumerate() {
        text.push_str(&generated.text[cursor..range.start]);
        let (changed, pgn) = &edited[index];
        if *changed {
            text.push_str(&normalize_line_endings(pgn, generated.ending));
        } else {
            text.push_str(&generated.text[range.clone()]);
        }
        cursor = range.end;
    }
    text.push_str(&generated.text[cursor..]);
    text
}

fn expected_bytes(generated: &Generated, edited: &[(bool, String)]) -> Vec<u8> {
    let text = expected_text(generated, edited);
    let mut bytes = Vec::new();
    if generated.bom {
        bytes.extend_from_slice(&[0xef, 0xbb, 0xbf]);
    }
    bytes.extend_from_slice(&encode_text(&text, generated.encoding).unwrap());
    bytes
}

fn open_tabs(tabs: &mut Tabs, opened: &kingfisher_app::locate_game::OpenedFile) -> Vec<TabId> {
    tabs.clear();
    (0..opened.len())
        .map(|index| {
            let game = EditedGame::from_opened(opened.open_game(index).unwrap());
            tabs.open(TabContent::game(game))
        })
        .collect()
}

fn apply_random_edits(tabs: &mut Tabs, ids: &[TabId], seed: u64, rng: &mut Rng) -> Vec<bool> {
    let mut changed = vec![false; ids.len()];
    let rounds = 1 + rng.below(3);
    for round in 0..rounds {
        let picks = 1 + rng.below(ids.len());
        for index in rng.shuffled(ids.len()).into_iter().take(picks) {
            edit_tab(tabs, ids[index], seed, round);
            changed[index] = true;
        }
    }
    changed
}

fn collect_pgns_and_trees(
    tabs: &Tabs,
    ids: &[TabId],
    changed: &[bool],
) -> (Vec<(bool, String)>, Vec<GameTree>) {
    let mut edited = Vec::with_capacity(ids.len());
    let mut trees = Vec::with_capacity(ids.len());
    for (index, id) in ids.iter().enumerate() {
        let game = tabs.tab(*id).unwrap().content().as_game().unwrap();
        edited.push((changed[index], game.pgn()));
        trees.push(game.tree().clone());
    }
    (edited, trees)
}

fn save_edited_tabs(tabs: &mut Tabs, ids: &[TabId], changed: &[bool], order: &[usize]) {
    let service = SaveService::new();
    for &index in order {
        if !changed[index] {
            continue;
        }
        let tab = tabs.tab_mut(ids[index]).unwrap();
        let game = tab.content_mut().as_game_mut().unwrap();
        let pgn = game.pgn();
        let revision = game.revision();
        let place = match game.origin() {
            GameOrigin::File(place) => place.clone(),
            other => panic!("unexpected origin {other:?}"),
        };
        let outcome = service
            .save(&FileSavePort, SaveRequest::in_place(place, pgn, revision))
            .unwrap();
        let SaveOutcome::Saved(saved) = outcome else {
            panic!("save needed a decision");
        };
        assert_eq!(saved.revision, revision);
        game.set_origin(GameOrigin::File(saved.place));
        game.mark_saved(saved.revision);
        assert!(!game.is_unsaved());
    }
}

fn check_reopened(path: &std::path::Path, generated: &Generated, trees: &[GameTree], seed: u64) {
    let reopened = open_file(&FileGameReader, path).unwrap();
    assert_eq!(reopened.len(), generated.games.len());
    assert_eq!(reopened.file().encoding(), generated.encoding);
    assert_eq!(reopened.file().has_bom(), generated.bom);
    for (index, tree) in trees.iter().enumerate() {
        let parsed = reopened.open_game(index).unwrap();
        assert_eq!(&parsed.tree, tree, "seed {seed} game {index}");
    }
}

fn run_property_case(seed: u64) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("games.pgn");
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15).wrapping_add(1));
    let generated = generate_file(&mut rng);
    fs::write(&path, &generated.bytes).unwrap();
    let opened = open_file(&FileGameReader, &path).unwrap();
    assert_eq!(opened.len(), generated.games.len(), "seed {seed}");
    let mut tabs = Tabs::new();
    let ids = open_tabs(&mut tabs, &opened);
    let changed = apply_random_edits(&mut tabs, &ids, seed, &mut rng);
    let (edited, trees) = collect_pgns_and_trees(&tabs, &ids, &changed);
    let order = rng.shuffled(ids.len());
    save_edited_tabs(&mut tabs, &ids, &changed, &order);
    let expected = expected_bytes(&generated, &edited);
    assert_eq!(fs::read(&path).unwrap(), expected, "seed {seed} bytes");
    check_reopened(&path, &generated, &trees, seed);
}

#[test]
fn random_files_edits_and_save_orders_preserve_every_other_byte_and_every_tree() {
    for seed in 1..=24_u64 {
        run_property_case(seed);
    }
}

fn session_after_saving_tabs() -> (tempfile::TempDir, FileSessionPort) {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir(&profile).unwrap();
    let first = dir.path().join("first.pgn");
    let second = dir.path().join("second.pgn");
    fs::write(&first, b"[Event \"First\"]\n\n1. e4 *").unwrap();
    fs::write(&second, b"[Event \"Second\"]\n\n1. d4 *").unwrap();
    let opened_first = open_file(&FileGameReader, &first).unwrap();
    let opened_second = open_file(&FileGameReader, &second).unwrap();
    let mut tabs = Tabs::new();
    tabs.clear();
    tabs.open(TabContent::game(EditedGame::from_opened(
        opened_first.open_game(0).unwrap(),
    )));
    let mut dirty = EditedGame::from_opened(opened_second.open_game(0).unwrap());
    dirty.set_comment(dirty.selected(), "unsaved text").unwrap();
    dirty.set_orientation(Orientation::Black);
    dirty.go_to_path(&[0]);
    tabs.open(TabContent::game(dirty));
    let session_port = FileSessionPort::new(&profile);
    let mut session = restore_with_debounce(&session_port, Duration::from_millis(10)).unwrap();
    session.flush(&session_port, &tabs).unwrap();
    (dir, session_port)
}

#[test]
fn session_round_trips_real_files_lazily_and_preserves_unsaved_games() {
    let (_dir, session_port) = session_after_saving_tabs();
    let mut restored = restore_with_debounce(&session_port, Duration::from_millis(10)).unwrap();
    assert_eq!(restored.tab_count(), 2);
    assert!(restored.reports().is_empty());
    let mut into = Tabs::new();
    let ids = restored.install(&session_port, &mut into).unwrap();
    assert!(into.tab(ids[0]).unwrap().is_pending());
    restored.activate(&session_port, &mut into, ids[1]).unwrap();
    let game = into.tab(ids[1]).unwrap().content().as_game().unwrap();
    assert!(game.is_unsaved());
    assert_eq!(game.orientation(), Orientation::Black);
    assert!(game.pgn().contains("unsaved text"));
}

#[test]
fn session_reports_real_files_that_changed_or_vanished() {
    let (dir, session_port) = session_after_saving_tabs();
    fs::write(
        dir.path().join("first.pgn"),
        b"[Event \"Changed\"]\n\n1. c4 *",
    )
    .unwrap();
    fs::remove_file(dir.path().join("second.pgn")).unwrap();
    let mut restored = restore_with_debounce(&session_port, Duration::from_millis(10)).unwrap();
    let reports = restored.reports();
    assert_eq!(reports.len(), 2);
    assert!(matches!(reports[0].issue, TabIssue::FileChanged { .. }));
    assert!(matches!(reports[1].issue, TabIssue::FileMissing { .. }));
    let mut into = Tabs::new();
    let ids = restored.install(&session_port, &mut into).unwrap();
    restored.activate(&session_port, &mut into, ids[1]).unwrap();
    let game = into.tab(ids[1]).unwrap().content().as_game().unwrap();
    assert!(game.is_unsaved());
    assert!(game.pgn().contains("unsaved text"));
}

fn current_request(tabs: &Tabs, id: TabId) -> Option<SaveRequest> {
    let game = tabs.tab(id)?.content().as_game()?;
    let place = match game.origin() {
        GameOrigin::File(place) => place.clone(),
        _ => return None,
    };
    Some(SaveRequest::in_place(place, game.pgn(), game.revision()))
}

struct CrashRunner {
    tabs: Tabs,
    tab_id: TabId,
    session: RestoredSession,
    session_port: FileSessionPort,
    auto: AutoSave,
    service: SaveService,
    path: std::path::PathBuf,
}

impl CrashRunner {
    fn new(dir: &std::path::Path, profile: &std::path::Path) -> Self {
        let path = dir.join("game.pgn");
        fs::write(&path, b"[Event \"Game\"]\n\n1. e4 *").unwrap();
        let opened = open_file(&FileGameReader, &path).unwrap();
        let game = EditedGame::from_opened(opened.open_game(0).unwrap());
        let mut tabs = Tabs::new();
        tabs.clear();
        let tab_id = tabs.open(TabContent::game(game));
        let session_port = FileSessionPort::new(profile);
        let session = restore_with_debounce(&session_port, Duration::from_millis(100)).unwrap();
        let auto = AutoSave::with_debounce(AutoSaveSetting::default(), Duration::from_millis(100));
        Self {
            tabs,
            tab_id,
            session,
            session_port,
            auto,
            service: SaveService::new(),
            path,
        }
    }

    fn edit(&mut self, tick: u64, now: Duration) {
        let tab = self.tabs.tab_mut(self.tab_id).unwrap();
        let game = tab.content_mut().as_game_mut().unwrap();
        game.set_comment(game.selected(), &format!("edit {tick}"))
            .unwrap();
        let pgn = game.pgn();
        let revision = game.revision();
        let place = match game.origin() {
            GameOrigin::File(place) => place.clone(),
            _ => panic!("file origin"),
        };
        let _ = (place, pgn, revision);
        self.auto.schedule(now);
        self.session.schedule_save(now);
    }

    fn save_due(&mut self, now: Duration) -> (bool, bool) {
        let port = FileSavePort;
        let io = SaveIo {
            service: &self.service,
            port: &port,
        };
        let tabs = &self.tabs;
        let tab_id = self.tab_id;
        let event = self
            .auto
            .save_due(&io, now, || current_request(tabs, tab_id));
        let mut game_written = false;
        if let Some(AutoSaveEvent::Saved(saved)) = event {
            let tab = self.tabs.tab_mut(self.tab_id).unwrap();
            let game = tab.content_mut().as_game_mut().unwrap();
            game.set_origin(GameOrigin::File(saved.place));
            game.mark_saved(saved.revision);
            game_written = true;
        }
        let session_written = self
            .session
            .write_due(&self.session_port, &self.tabs, now)
            .unwrap();
        (game_written, session_written)
    }
}

struct LossTracker {
    edit_ticks: &'static [u64],
    next_edit: usize,
    game_written: Option<Duration>,
    session_written: Option<Duration>,
}

impl LossTracker {
    fn check(&self, now: Duration, tick: u64, debounce: Duration) {
        let oldest = self
            .edit_ticks
            .iter()
            .take(self.next_edit)
            .map(|tick| Duration::from_millis(tick * 10))
            .filter(|time| {
                self.game_written.is_none_or(|written| *time > written)
                    || self.session_written.is_none_or(|written| *time > written)
            })
            .min();
        if let Some(oldest) = oldest {
            assert!(
                now.saturating_sub(oldest) <= debounce,
                "tick {tick}: unwritten edit from {oldest:?} exceeds debounce"
            );
        }
    }
}

#[test]
fn crash_between_writes_loses_at_most_the_debounce_interval() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir(&profile).unwrap();
    let mut runner = CrashRunner::new(dir.path(), &profile);
    let edit_ticks: &'static [u64] = &[0, 3, 7, 13, 18, 26, 33, 41];
    let mut tracker = LossTracker {
        edit_ticks,
        next_edit: 0,
        game_written: None,
        session_written: None,
    };
    let debounce = Duration::from_millis(100);
    for tick in 0..=550_u64 {
        let now = Duration::from_millis(tick * 10);
        if edit_ticks.get(tracker.next_edit) == Some(&tick) {
            runner.edit(tick, now);
            tracker.next_edit += 1;
        }
        let (game_written, session_written) = runner.save_due(now);
        if game_written {
            tracker.game_written = Some(now);
        }
        if session_written {
            tracker.session_written = Some(now);
        }
        tracker.check(now, tick, debounce);
        if tick.is_multiple_of(40) {
            let opened = open_file(&FileGameReader, &runner.path).unwrap();
            assert_eq!(opened.len(), 1);
        }
    }
    let mut restored = restore_with_debounce(&runner.session_port, debounce).unwrap();
    assert!(restored.notice().is_none());
    let mut fresh = Tabs::new();
    restored.install(&runner.session_port, &mut fresh).unwrap();
}

fn parallel_save(
    barrier: &Barrier,
    service: &SaveService,
    place: kingfisher_app::locate_game::FilePlace,
    pgn: &str,
) {
    barrier.wait();
    let _ = service
        .save(
            &FileSavePort,
            SaveRequest::in_place(
                place,
                pgn.into(),
                kingfisher_domain::edit_tree::Revision::from(1),
            ),
        )
        .unwrap();
}

#[test]
fn auto_save_and_manual_save_of_one_file_are_serialized() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("games.pgn");
    fs::write(
        &path,
        b"[Event \"A\"]\n\n1. e4 *\n\n[Event \"B\"]\n\n1. d4 *",
    )
    .unwrap();
    let opened = open_file(&FileGameReader, &path).unwrap();
    let game_a = EditedGame::from_opened(opened.open_game(0).unwrap());
    let mut game_b = EditedGame::from_opened(opened.open_game(1).unwrap());
    let place_a = match game_a.origin() {
        GameOrigin::File(place) => place.clone(),
        _ => panic!("file origin"),
    };
    let place_b = match game_b.origin() {
        GameOrigin::File(place) => place.clone(),
        _ => panic!("file origin"),
    };
    game_b
        .set_comment(game_b.selected(), "from auto save")
        .unwrap();
    let pgn_b = game_b.pgn();
    let revision_b = game_b.revision();
    let mut auto = AutoSave::with_debounce(AutoSaveSetting::default(), Duration::from_millis(10));
    auto.schedule(Duration::from_millis(0));
    let service = SaveService::new();
    let barrier = Barrier::new(2);
    let pgn_a = "[Event \"A\"]\n\n1. e4 e5 *";
    thread::scope(|scope| {
        scope.spawn(|| parallel_save(&barrier, &service, place_a, pgn_a));
        scope.spawn(|| {
            barrier.wait();
            let port = FileSavePort;
            let io = SaveIo {
                service: &service,
                port: &port,
            };
            let event = auto.save_due(&io, Duration::from_millis(10), || {
                Some(SaveRequest::in_place(place_b, pgn_b.clone(), revision_b))
            });
            assert!(matches!(event, Some(AutoSaveEvent::Saved(_))));
        });
    });
    let text = fs::read_to_string(&path).unwrap();
    let parsed = kingfisher_domain::parse_pgn::parse_pgn(&text);
    assert_eq!(parsed.len(), 2);
    assert_eq!(parsed[0].tree, parse_game(pgn_a).tree);
    assert_eq!(parsed[1].tree, parse_game(&pgn_b).tree);
}

#[cfg(unix)]
fn non_utf8_file_name() -> std::ffi::OsString {
    use std::os::unix::ffi::OsStringExt;
    std::ffi::OsString::from_vec(b"games\xe4.pgn".to_vec())
}

#[cfg(unix)]
#[test]
fn session_round_trips_a_non_unicode_file_path_without_losing_unsaved_work() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir(&profile).unwrap();
    let path = dir.path().join(non_utf8_file_name());
    fs::write(&path, b"[Event \"Latin\"]\n\n1. e4 *").unwrap();
    let opened = open_file(&FileGameReader, &path).unwrap();
    let mut dirty = EditedGame::from_opened(opened.open_game(0).unwrap());
    dirty
        .set_comment(dirty.selected(), "unsaved in latin path")
        .unwrap();
    let mut tabs = Tabs::new();
    tabs.clear();
    tabs.open(TabContent::game(dirty));
    let database_path = dir.path().join({
        use std::os::unix::ffi::OsStringExt;
        std::ffi::OsString::from_vec(b"games\xe4.duckdb".to_vec())
    });
    let database_game = EditedGame::from_restored(
        parse_game("1. d4 *").tree,
        GameOrigin::Database(DatabasePlace {
            path: database_path.clone(),
            game_id: 7,
        }),
        false,
    );
    tabs.open(TabContent::game(database_game));
    let session_port = FileSessionPort::new(&profile);
    let mut session = restore_with_debounce(&session_port, Duration::from_millis(10)).unwrap();
    session.flush(&session_port, &tabs).unwrap();
    let bytes = fs::read(session_port.path()).unwrap();
    assert!(bytes.len() > 1, "session file must not be an empty line");
    let mut restored = restore_with_debounce(&session_port, Duration::from_millis(10)).unwrap();
    let mut into = Tabs::new();
    let ids = restored.install(&session_port, &mut into).unwrap();
    restored.activate(&session_port, &mut into, ids[0]).unwrap();
    let game = into.tab(ids[0]).unwrap().content().as_game().unwrap();
    let GameOrigin::File(place) = game.origin() else {
        panic!("expected a file origin");
    };
    assert_eq!(place.path, path);
    assert!(game.pgn().contains("unsaved in latin path"));
    assert!(game.is_unsaved());
    restored.activate(&session_port, &mut into, ids[1]).unwrap();
    let database = into.tab(ids[1]).unwrap().content().as_game().unwrap();
    let GameOrigin::Database(place) = database.origin() else {
        panic!("expected a database origin");
    };
    assert_eq!(place.path, database_path);
    assert_eq!(place.game_id, 7);
}

#[test]
fn a_session_encoding_failure_is_an_error_and_leaves_the_old_session_file() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir(&profile).unwrap();
    let session_port = FileSessionPort::new(&profile);
    let old = b"{\"version\":1,\"tabs\":[{\"Start\":null}],\"active\":0}\n";
    fs::write(session_port.path(), old).unwrap();
    let mut game = EditedGame::from_tree(parse_game("1. e4 *").tree);
    game.set_origin(GameOrigin::File(kingfisher_app::locate_game::FilePlace {
        path: std::path::PathBuf::from("bad\0path.pgn"),
        index: 0,
        key: kingfisher_app::locate_game::GameKey::of_text("1. e4 *"),
        stamp: FileStamp::new(0, None, [0; 32]),
    }));
    let mut tabs = Tabs::new();
    tabs.clear();
    tabs.open(TabContent::game(game));
    let mut session = restore_with_debounce(&session_port, Duration::from_millis(10)).unwrap();
    assert!(matches!(
        session.flush(&session_port, &tabs),
        Err(RestoreSessionError::Encode { .. })
    ));
    assert_eq!(fs::read(session_port.path()).unwrap(), old);
}

#[cfg(unix)]
#[test]
fn recent_files_round_trip_a_non_unicode_path_through_the_choice_file() {
    use kingfisher_app::open_game::RecentFiles;
    use kingfisher_files::remember_choice::open;

    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir(&profile).unwrap();
    let path = dir.path().join(non_utf8_file_name());
    let (store, _) = open(&profile).unwrap();
    let mut recent = RecentFiles::default();
    recent.record(path.clone(), &store).unwrap();
    let (reloaded_store, _) = open(&profile).unwrap();
    let (loaded, replaced) = RecentFiles::load(&reloaded_store);
    assert!(!replaced);
    assert_eq!(loaded.paths(), &[path]);
}

#[test]
fn session_metadata_is_judged_per_tab_stamp_for_one_file_path() {
    use kingfisher_app::locate_game::{FilePlace, GameKey};
    use kingfisher_files::open_game::FileGameReader;

    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir(&profile).unwrap();
    let path = dir.path().join("shared.pgn");
    fs::write(
        &path,
        b"[Event \"One\"]\n\n1. e4 *\n\n[Event \"Two\"]\n\n1. d4 *",
    )
    .unwrap();
    let opened = open_file(&FileGameReader, &path).unwrap();
    let actual = opened.file().stamp();
    let mut tabs = Tabs::new();
    tabs.clear();
    let first = EditedGame::from_opened(opened.open_game(0).unwrap());
    let mut second = EditedGame::from_opened(opened.open_game(1).unwrap());
    let stale = FileStamp::new(actual.len() + 1, actual.modified_nanos(), [9; 32]);
    second.set_origin(GameOrigin::File(FilePlace {
        path: path.clone(),
        index: 1,
        key: GameKey::of_text("1. d4 *"),
        stamp: stale,
    }));
    tabs.open(TabContent::game(first));
    tabs.open(TabContent::game(second));
    let session_port = FileSessionPort::new(&profile);
    let mut session = restore_with_debounce(&session_port, Duration::from_millis(10)).unwrap();
    session.flush(&session_port, &tabs).unwrap();
    let restored = restore_with_debounce(&session_port, Duration::from_millis(10)).unwrap();
    let reports = restored.reports();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].index, 1);
    assert!(matches!(reports[0].issue, TabIssue::FileChanged { .. }));
}

#[test]
fn saving_one_game_updates_the_stamp_of_every_open_and_closed_tab_of_that_file() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir(&profile).unwrap();
    let path = dir.path().join("shared.pgn");
    fs::write(
        &path,
        b"[Event \"A\"]\n\n1. e4 *\n\n[Event \"B\"]\n\n1. d4 *\n\n[Event \"C\"]\n\n1. c4 *",
    )
    .unwrap();
    let opened = open_file(&FileGameReader, &path).unwrap();
    let mut tabs = Tabs::new();
    tabs.clear();
    let id_a = tabs.open(TabContent::game(EditedGame::from_opened(
        opened.open_game(0).unwrap(),
    )));
    let id_b = tabs.open(TabContent::game(EditedGame::from_opened(
        opened.open_game(1).unwrap(),
    )));
    let id_c = tabs.open(TabContent::game(EditedGame::from_opened(
        opened.open_game(2).unwrap(),
    )));
    tabs.close(id_c).unwrap();
    let tab = tabs.tab_mut(id_a).unwrap();
    let game = tab.content_mut().as_game_mut().unwrap();
    game.set_comment(game.selected(), "saved first").unwrap();
    let pgn = game.pgn();
    let revision = game.revision();
    let GameOrigin::File(place) = game.origin() else {
        panic!("file origin");
    };
    let place = place.clone();
    let service = SaveService::new();
    let outcome = service
        .save(&FileSavePort, SaveRequest::in_place(place, pgn, revision))
        .unwrap();
    let SaveOutcome::Saved(saved) = outcome else {
        panic!("save needed decision");
    };
    tabs.apply_saved(id_a, &saved);
    let stamp_of = |tabs: &Tabs, id: TabId| match tabs
        .tab(id)
        .unwrap()
        .content()
        .as_game()
        .unwrap()
        .origin()
    {
        GameOrigin::File(place) => place.stamp,
        other => panic!("unexpected origin {other:?}"),
    };
    assert_eq!(stamp_of(&tabs, id_b), saved.place.stamp);
    let reopened = tabs.reopen_closed().unwrap();
    assert_eq!(stamp_of(&tabs, reopened), saved.place.stamp);
    let session_port = FileSessionPort::new(&profile);
    let mut session = restore_with_debounce(&session_port, Duration::from_millis(10)).unwrap();
    session.flush(&session_port, &tabs).unwrap();
    let mut restored = restore_with_debounce(&session_port, Duration::from_millis(10)).unwrap();
    assert!(restored.reports().is_empty());
    let mut into = Tabs::new();
    let ids = restored.install(&session_port, &mut into).unwrap();
    restored.activate(&session_port, &mut into, ids[1]).unwrap();
    let game_b = into.tab(ids[1]).unwrap().content().as_game().unwrap();
    assert!(!game_b.is_unsaved());
}

fn clean_session_tabs(path: &std::path::Path) -> Tabs {
    let opened = open_file(&FileGameReader, path).unwrap();
    let mut tabs = Tabs::new();
    tabs.clear();
    tabs.open(TabContent::game(EditedGame::from_opened(
        opened.open_game(0).unwrap(),
    )));
    tabs
}

fn touch_with_different_time(path: &std::path::Path) {
    use std::time::{Duration, SystemTime};
    let file = fs::OpenOptions::new().write(true).open(path).unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(600))
        .unwrap();
}

#[test]
fn a_touched_clean_file_stays_clean_across_two_session_restores() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir(&profile).unwrap();
    let path = dir.path().join("touch.pgn");
    fs::write(&path, b"[Event \"Touch\"]\n\n1. e4 *").unwrap();
    let tabs = clean_session_tabs(&path);
    let session_port = FileSessionPort::new(&profile);
    let mut session = restore_with_debounce(&session_port, Duration::from_millis(10)).unwrap();
    session.flush(&session_port, &tabs).unwrap();
    touch_with_different_time(&path);
    for round in 0..2 {
        let mut restored = restore_with_debounce(&session_port, Duration::from_millis(10)).unwrap();
        assert!(restored.reports().is_empty(), "round {round}");
        assert!(!restored.tabs()[0].unsaved, "round {round}");
        let mut into = Tabs::new();
        let ids = restored.install(&session_port, &mut into).unwrap();
        let game = into.tab(ids[0]).unwrap().content().as_game().unwrap();
        assert!(!game.is_unsaved(), "round {round}");
        let mut writer = restore_with_debounce(&session_port, Duration::from_millis(10)).unwrap();
        writer.flush(&session_port, &into).unwrap();
        let _ = &mut writer;
    }
}

#[test]
fn a_missing_file_once_does_not_make_a_clean_game_unsaved_forever() {
    let dir = tempdir().unwrap();
    let profile = dir.path().join("profile");
    fs::create_dir(&profile).unwrap();
    let path = dir.path().join("share.pgn");
    let original = b"[Event \"Share\"]\n\n1. d4 *";
    fs::write(&path, original).unwrap();
    let tabs = clean_session_tabs(&path);
    let session_port = FileSessionPort::new(&profile);
    let mut session = restore_with_debounce(&session_port, Duration::from_millis(10)).unwrap();
    session.flush(&session_port, &tabs).unwrap();
    fs::remove_file(&path).unwrap();
    let mut restored = restore_with_debounce(&session_port, Duration::from_millis(10)).unwrap();
    let reports = restored.reports();
    assert_eq!(reports.len(), 1);
    assert!(matches!(reports[0].issue, TabIssue::FileMissing { .. }));
    assert!(!restored.tabs()[0].unsaved);
    let mut into = Tabs::new();
    let ids = restored.install(&session_port, &mut into).unwrap();
    let game = into.tab(ids[0]).unwrap().content().as_game().unwrap();
    assert!(!game.is_unsaved());
    let mut writer = restore_with_debounce(&session_port, Duration::from_millis(10)).unwrap();
    writer.flush(&session_port, &into).unwrap();
    fs::write(&path, original).unwrap();
    touch_with_different_time(&path);
    let mut again = restore_with_debounce(&session_port, Duration::from_millis(10)).unwrap();
    assert!(again.reports().is_empty());
    assert!(!again.tabs()[0].unsaved);
    let mut final_tabs = Tabs::new();
    let final_ids = again.install(&session_port, &mut final_tabs).unwrap();
    let final_game = final_tabs
        .tab(final_ids[0])
        .unwrap()
        .content()
        .as_game()
        .unwrap();
    assert!(!final_game.is_unsaved());
}
