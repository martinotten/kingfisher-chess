use std::collections::BTreeMap;
use std::io;
use std::sync::Mutex;

use kingfisher_domain::compare_position::PositionKey;
use shakmaty::san::San;
use shakmaty::{Chess, Move, Position, Role, Square};

use super::*;
use crate::locate_game::{FileStamp, FileText, OpenedFile};
use crate::practice_openings::{
    PracticeAction, PracticeFeedback, PracticeScreen, PracticeViewState, ProgressLoad,
    RECENT_LIMIT, RepertoireProgress, RepertoireRef, SETTINGS_KEY, SessionMode, Timestamp,
    game_with_position, node_with_position,
};
use crate::remember_choice::{ChoiceStore as _, MemoryStore};

const WHITE: &str = "/rep/white.pgn";
const BLACK: &str = "/rep/black.pgn";

fn time() -> PracticeTime {
    PracticeTime::utc(Timestamp(0))
}

struct Files(Mutex<BTreeMap<PathBuf, String>>);

impl Files {
    fn new() -> Self {
        let files = Self(Mutex::default());
        files.put(WHITE, "1. e4 e5 2. Nf3 *");
        files.put(BLACK, "[Orientation \"Black\"]\n\n1. e4 c5 *");
        files
    }

    fn put(&self, path: &str, pgn: &str) {
        self.0.lock().unwrap().insert(path.into(), pgn.to_owned());
    }
}

impl PracticeStore for Files {
    fn read_repertoire(&self, path: &Path) -> Result<String, PracticeError> {
        let files = self.0.lock().unwrap();
        files.get(path).cloned().ok_or_else(|| PracticeError::Read {
            path: path.to_path_buf(),
            source: io::ErrorKind::NotFound.into(),
        })
    }

    fn load_progress(
        &self,
        _: RepertoireRef<'_>,
        _: &[PositionKey],
    ) -> Result<ProgressLoad, PracticeError> {
        Ok(ProgressLoad {
            progress: RepertoireProgress::default(),
            notice: None,
        })
    }

    fn save_progress(
        &self,
        _: RepertoireRef<'_>,
        _: &RepertoireProgress,
    ) -> Result<(), PracticeError> {
        Ok(())
    }
}

fn opened(files: &Files, path: &str, settings: &mut PracticeSettings) -> PracticeTab {
    let mut tab = PracticeTab::new();
    let request = tab.open(path.into(), settings, time());
    tab.take_opened(request.run(files), settings, time());
    tab
}

fn view(tab: &mut PracticeTab) -> PracticeViewState {
    tab.flow_mut().expect("open repertoire").snapshot(time())
}

fn act(tab: &mut PracticeTab, action: PracticeAction) {
    let flow = tab.flow_mut().expect("open repertoire");
    flow.apply(action, time()).expect("action applies");
}

fn answer(tab: &mut PracticeTab, san: &str) {
    let PracticeScreen::Training(training) = view(tab).screen else {
        panic!("not training");
    };
    let position = training.card.expect("card").position;
    let played = san.parse::<San>().unwrap().to_move(&position).unwrap();
    act(tab, PracticeAction::Answer(played));
}

#[test]
fn a_file_decides_the_side_until_the_user_chose_one() {
    let files = Files::new();
    let mut settings = PracticeSettings::default();
    let mut tab = opened(&files, BLACK, &mut settings);
    assert_eq!(view(&mut tab).color, Color::Black);
    assert_eq!(view(&mut tab).repertoire_name, "black");
    let mut tab = opened(&files, WHITE, &mut settings);
    assert_eq!(view(&mut tab).color, Color::White);
    assert_eq!(settings.color_of(Path::new(BLACK)), Some(Color::Black));

    // The other side is remembered for the next time.
    act(&mut tab, PracticeAction::SetColor(Color::Black));
    let flow = tab.flow_mut().unwrap();
    let request = flow.take_open_request(time()).expect("colour open");
    flow.take_open_result(request.run(&files), time()).unwrap();
    settings.adopt(tab.flow().unwrap());
    let mut again = opened(&files, WHITE, &mut settings);
    assert_eq!(view(&mut again).color, Color::Black);
}

#[test]
fn only_the_answer_to_the_last_choice_counts() {
    let files = Files::new();
    let mut settings = PracticeSettings::default();
    let mut tab = PracticeTab::new();
    let first = tab.open(WHITE.into(), &settings, time());
    let second = tab.open(BLACK.into(), &settings, time());
    assert!(tab.uses_file(Path::new(BLACK)) && !tab.uses_file(Path::new(WHITE)));
    tab.take_opened(first.run(&files), &mut settings, time());
    assert!(tab.flow().is_none());
    assert_eq!(tab.opening(), Some(Path::new(BLACK)));
    tab.take_opened(second.run(&files), &mut settings, time());
    assert_eq!(tab.opening(), None);
    assert!(tab.uses_file(Path::new(BLACK)));
    assert_eq!(
        settings.recent().len(),
        1,
        "an ignored file is not remembered"
    );
}

#[test]
fn a_file_that_cannot_be_read_leaves_the_choice_open() {
    let files = Files::new();
    let mut settings = PracticeSettings::default();
    let mut tab = opened(&files, "/rep/gone.pgn", &mut settings);
    assert!(tab.flow().is_none() && tab.opening().is_none());
    assert!(matches!(
        tab.error().unwrap().as_ref(),
        PracticeError::Read { .. }
    ));
    assert!(settings.recent().is_empty());

    let _lost = tab.open(WHITE.into(), &settings, time());
    assert!(tab.error().is_none(), "a new choice clears the old problem");
    tab.opening_stopped();
    assert!(matches!(
        tab.error().unwrap().as_ref(),
        PracticeError::Stopped
    ));
    assert_eq!(tab.opening(), None);
    let _next = tab.open(WHITE.into(), &settings, time());
    assert!(tab.error().is_none());
}

#[test]
fn another_repertoire_waits_until_the_answers_are_saved() {
    let files = Files::new();
    let mut settings = PracticeSettings::default();
    let mut tab = opened(&files, WHITE, &mut settings);
    act(&mut tab, PracticeAction::StartSession);
    answer(&mut tab, "e4");
    tab.choose_another();
    let flow = tab.flow_mut().expect("unsaved answers stay");
    let request = flow.take_save_request().expect("save");
    flow.take_save_result(request.run(&files));
    tab.choose_another();
    assert!(tab.flow().is_none());
}

#[test]
fn the_next_card_follows_a_correct_answer_only_while_it_can_be_seen() {
    let files = Files::new();
    let mut settings = PracticeSettings::default();
    let mut tab = opened(&files, WHITE, &mut settings);
    assert!(view(&mut tab).auto_next, "on unless switched off");
    let start = Duration::from_secs(5);
    act(&mut tab, PracticeAction::StartSession);
    tab.plan_next(start, true);
    assert_eq!(tab.next_at, None, "nothing was answered yet");
    answer(&mut tab, "e4");
    tab.plan_next(start, false);
    assert_eq!(tab.next_at, None, "hidden");
    tab.plan_next(start, true);
    let due = start + AUTO_NEXT_DELAY;
    tab.plan_next(start + Duration::from_millis(500), true);
    assert_eq!(tab.next_at, Some(due), "looking again does not start over");
    assert!(!tab.take_next(due - Duration::from_millis(1)));
    assert!(tab.take_next(due));
    assert!(!tab.take_next(due), "announced once");
    act(&mut tab, PracticeAction::Next);
    tab.plan_next(due, true);
    assert_eq!(tab.next_at, None);
}

#[test]
fn a_mistake_waits_for_the_user() {
    let files = Files::new();
    let mut tab = opened(&files, WHITE, &mut PracticeSettings::default());
    act(&mut tab, PracticeAction::StartSession);
    answer(&mut tab, "d3");
    let PracticeScreen::Training(training) = view(&mut tab).screen else {
        panic!("training");
    };
    assert!(matches!(
        training.feedback,
        Some(PracticeFeedback::Wrong { .. })
    ));
    tab.plan_next(Duration::ZERO, true);
    assert_eq!(tab.next_at, None);
}

#[test]
fn going_on_alone_can_be_switched_off_and_is_remembered_with_the_mode() {
    let files = Files::new();
    let store = MemoryStore::new();
    let mut settings = PracticeSettings::default();
    let mut tab = opened(&files, WHITE, &mut settings);
    act(&mut tab, PracticeAction::SetAutoNext(false));
    act(&mut tab, PracticeAction::SetMode(SessionMode::WholeLines));
    act(&mut tab, PracticeAction::StartSession);
    answer(&mut tab, "e4");
    tab.plan_next(Duration::ZERO, true);
    assert_eq!(tab.next_at, None);
    settings.adopt(tab.flow().unwrap());
    settings.save(&store).unwrap();

    let (mut settings, replaced) = PracticeSettings::load(&store);
    assert!(!replaced);
    assert_eq!(settings.recent()[0].path(), Path::new(WHITE));
    let state = view(&mut opened(&files, WHITE, &mut settings));
    assert!(!state.auto_next);
    assert_eq!(state.mode, SessionMode::WholeLines);
}

#[test]
fn the_list_keeps_the_newest_repertoires_and_follows_renamed_folders() {
    let mut settings = PracticeSettings::default();
    for index in 0..=RECENT_LIMIT {
        settings.remember(Path::new(&format!("/rep/{index}.pgn")), Color::White);
    }
    settings.remember(Path::new("/rep/3.pgn"), Color::Black);
    let names: Vec<_> = settings.recent().iter().map(|entry| entry.path()).collect();
    assert_eq!(names.len(), RECENT_LIMIT);
    assert_eq!(
        names[..2],
        [Path::new("/rep/3.pgn"), Path::new("/rep/10.pgn")]
    );
    assert_eq!(
        settings.color_of(Path::new("/rep/3.pgn")),
        Some(Color::Black)
    );
    settings.rename_path(Path::new("/rep"), Path::new("/lines"));
    settings.forget(Path::new("/lines/3.pgn"));
    assert_eq!(settings.recent()[0].path(), Path::new("/lines/10.pgn"));
    assert_eq!(settings.color_of(Path::new("/lines/3.pgn")), None);

    let store = MemoryStore::new();
    store
        .write(SETTINGS_KEY, r#"{"recent":[{"path":"","black":true}]}"#)
        .unwrap();
    assert_eq!(
        PracticeSettings::load(&store),
        (PracticeSettings::default(), true)
    );
}

#[test]
fn the_overview_follows_the_edited_file_but_a_session_keeps_its_cards() {
    let files = Files::new();
    let mut settings = PracticeSettings::default();
    let mut tab = opened(&files, WHITE, &mut settings);
    assert_eq!(view(&mut tab).stats.total, 2);
    files.put(WHITE, "1. e4 e5 2. Nf3 Nc6 3. Bb5 *");
    let flow = tab.flow_mut().unwrap();
    flow.reload();
    flow.reload();
    let request = flow.take_open_request(time()).expect("reload");
    assert!(matches!(
        flow.snapshot(time()).screen,
        PracticeScreen::Overview
    ));
    flow.take_open_result(request.run(&files), time()).unwrap();
    assert!(flow.take_open_request(time()).is_none(), "asked only once");
    assert_eq!(view(&mut tab).stats.total, 3);

    // A session that starts while the file is read again is not interrupted.
    let flow = tab.flow_mut().unwrap();
    flow.reload();
    let request = flow.take_open_request(time()).expect("reload");
    flow.apply(PracticeAction::StartSession, time()).unwrap();
    flow.take_open_result(request.run(&files), time()).unwrap();
    assert!(matches!(
        flow.snapshot(time()).screen,
        PracticeScreen::Training(_)
    ));
    flow.reload();
    assert!(flow.take_open_request(time()).is_none());
}

#[test]
fn a_renamed_file_is_followed_and_lost_work_is_reported() {
    let files = Files::new();
    let mut settings = PracticeSettings::default();
    let mut tab = opened(&files, WHITE, &mut settings);
    let flow = tab.flow_mut().unwrap();
    flow.rename_path(Path::new("/other"), Path::new("/new"));
    assert_eq!(flow.path(), Path::new(WHITE));
    flow.rename_path(Path::new(WHITE), Path::new("/rep/main.pgn"));
    assert_eq!(flow.path(), Path::new("/rep/main.pgn"));
    assert_eq!(flow.snapshot(time()).repertoire_name, "main");

    flow.open_stopped();
    assert!(
        flow.snapshot(time()).open_error.is_none(),
        "nothing was running"
    );
    flow.reload();
    let _lost = flow.take_open_request(time()).expect("reload");
    flow.open_stopped();
    let error = flow.snapshot(time()).open_error.expect("reported");
    assert!(matches!(error.as_ref(), PracticeError::Stopped));

    flow.save_stopped();
    assert!(
        flow.take_closing_save_request().is_none(),
        "nothing was running"
    );
    act(&mut tab, PracticeAction::StartSession);
    answer(&mut tab, "e4");
    let flow = tab.flow_mut().unwrap();
    let _lost = flow.take_save_request().expect("save");
    flow.save_stopped();
    assert!(flow.has_unsaved());
    assert!(
        flow.take_closing_save_request().is_some(),
        "can be tried again"
    );
}

#[test]
fn a_position_is_found_in_the_game_and_at_the_move_that_reaches_it() {
    let text =
        "[White \"A\"]\n\n1. d4 d5 *\n\n[White \"B\"]\n\n1. e4 e5 (1... c5 2. Nf3) 2. Nf3 *\n";
    let bytes = text.as_bytes().to_vec();
    let stamp = FileStamp::new(bytes.len() as u64, None, [0; 32]);
    let path = Path::new(WHITE);
    let file = OpenedFile::from_file_text(
        path.to_path_buf(),
        FileText::decode(path, bytes, stamp).unwrap(),
    );
    let mut position = Chess::default();
    let start = PositionKey::of(&position);
    for san in ["e4", "c5", "Nf3"] {
        let played = san.parse::<San>().unwrap().to_move(&position).unwrap();
        position = position.play(played).unwrap();
    }
    let key = PositionKey::of(&position);
    let game = game_with_position(&file, &key).expect("game");
    assert_eq!(game.index, 1);
    let node = node_with_position(&game.tree, &key).expect("node");
    let step = game.tree.node(node).unwrap();
    assert_eq!(PositionKey::of(step.position()), key);
    assert_eq!(game_with_position(&file, &start).unwrap().index, 0);
    assert_eq!(
        node_with_position(&game.tree, &start),
        Some(game.tree.root())
    );
    let unplayed = Chess::default().play(Move::Normal {
        role: Role::Pawn,
        from: Square::A2,
        capture: None,
        to: Square::A3,
        promotion: None,
    });
    let nowhere = PositionKey::of(&unplayed.unwrap());
    assert!(game_with_position(&file, &nowhere).is_none());
}

#[test]
fn only_the_orientation_decides_which_side_a_file_is_for() {
    let files = Files::new();
    let mut settings = PracticeSettings::default();
    let mut side = |tags: &str| {
        files.put("/other.pgn", &format!("{tags}\n\n1. e4 e5 *"));
        settings = PracticeSettings::default();
        view(&mut opened(&files, "/other.pgn", &mut settings)).color
    };
    assert_eq!(side("[Orientation \"black\"]"), Color::Black);
    assert_eq!(side("[Orientation \"White\"]"), Color::White);
    assert_eq!(side("[Event \"Black\"]"), Color::White);
}

#[test]
fn a_tab_changes_by_itself_when_a_card_follows_or_becomes_due() {
    let files = Files::new();
    files.put(WHITE, "1. e4 *");
    let mut settings = PracticeSettings::default();
    let clock = Duration::from_secs(100);
    let empty = PracticeTab::new();
    assert_eq!(empty.next_change(clock, time()), None);
    let mut tab = opened(&files, WHITE, &mut settings);
    assert_eq!(tab.next_change(clock, time()), None, "nothing learned yet");
    act(&mut tab, PracticeAction::StartSession);
    answer(&mut tab, "e4");
    assert_eq!(tab.next_change(clock, time()), None, "a session is running");
    tab.plan_next(clock, true);
    let follows = clock + AUTO_NEXT_DELAY;
    assert_eq!(tab.next_change(clock, time()), Some(follows));
    tab.plan_next(clock, false);
    act(&mut tab, PracticeAction::Next);
    let due = view(&mut tab).stats.next_due.expect("due later");
    let wait = Duration::from_millis(due.0.unsigned_abs());
    assert_eq!(tab.next_change(clock, time()), Some(clock + wait));
}
