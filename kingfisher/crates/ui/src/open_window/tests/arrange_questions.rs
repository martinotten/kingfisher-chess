//! An open question stays until it is answered; what comes up meanwhile waits its turn.

use super::super::{DialogState, SaveContinuation};
use super::*;
use kingfisher_app::arrange_tabs::TabId;

struct TwoFiles {
    harness: Harness,
    handle: WindowHandle<Workspace>,
    visual: VisualTestContext,
    paths: [PathBuf; 2],
    tabs: [TabId; 2],
}

#[derive(Debug, PartialEq, Eq)]
enum Asked {
    Nothing,
    Close(TabId),
    Save(TabId, SaveContinuation),
    Other,
}

impl TwoFiles {
    /// Two files with one unsaved mark each; the first one was changed by another program.
    async fn open(cx: &mut TestAppContext) -> Self {
        let harness = Harness::new();
        let paths = ["first.pgn", "second.pgn"].map(|name| prepare_single(&harness, name));
        let (handle, mut visual) = open_file_workspace(cx, &harness, paths[0].clone()).await;
        edit_glyph_with_keys(&mut visual);
        harness.prompts.push_paths(Ok(Some(vec![paths[1].clone()])));
        click_debug(&mut visual, "toolbar-open");
        settle(&mut visual, &harness);
        draw(&mut visual);
        edit_glyph_with_keys(&mut visual);
        settle(&mut visual, &harness);
        let ids = workspace_click(&handle, &mut visual, |ws, _| {
            ws.tabs
                .tabs()
                .iter()
                .filter(|tab| tab.content().as_game().is_some())
                .map(|tab| tab.id())
                .collect::<Vec<_>>()
        });
        let tabs = <[TabId; 2]>::try_from(ids).expect("two tabs");
        harness.fs.put(&paths[0], PGN_TWO);
        Self {
            harness,
            handle,
            visual,
            paths,
            tabs,
        }
    }

    fn save_first(&mut self) {
        let tab_id = self.tabs[0];
        queue_in_place_save(&self.handle, &mut self.visual, tab_id);
        pump_ui(&mut self.visual);
    }

    fn ask_to_close_second(&mut self) {
        let tab_id = self.tabs[1];
        workspace_click(&self.handle, &mut self.visual, move |ws, cx| {
            ws.request_close_tab(tab_id, None, cx);
        });
        pump_ui(&mut self.visual);
        assert_eq!(self.asked(), Asked::Close(tab_id));
    }

    fn auto_save_time(&mut self) {
        self.harness.clock.advance(Duration::from_millis(1100));
        workspace_click(&self.handle, &mut self.visual, |ws, cx| ws.tick(cx));
        pump_ui(&mut self.visual);
    }

    fn is_saving(&mut self) -> bool {
        workspace_click(&self.handle, &mut self.visual, |ws, _| {
            ws.saving.any_saving()
        })
    }

    fn finish_jobs(&mut self) {
        settle(&mut self.visual, &self.harness);
        draw(&mut self.visual);
    }

    fn answer(&mut self, choice: &'static str) {
        click_debug(&mut self.visual, choice);
        self.finish_jobs();
    }

    fn asked(&mut self) -> Asked {
        workspace_click(&self.handle, &mut self.visual, |ws, cx| {
            let asked = match &ws.dialogs.dialog {
                None => Asked::Nothing,
                Some(DialogState::CloseTab(tab_id)) => Asked::Close(*tab_id),
                Some(DialogState::Save(question)) => {
                    Asked::Save(question.tab_id, question.continuation)
                }
                Some(_) => Asked::Other,
            };
            assert_eq!(
                ws.decision_dialog.read(cx).is_visible(),
                asked != Asked::Nothing,
                "the window shows exactly the question the workspace waits for"
            );
            asked
        })
    }
}

#[gpui::test]
async fn auto_save_waits_while_a_question_is_open(cx: &mut TestAppContext) {
    let mut files = TwoFiles::open(cx).await;
    let before = files.harness.fs.text(&files.paths[1]);
    files.ask_to_close_second();
    files.auto_save_time();
    assert!(!files.is_saving());
    assert_eq!(files.asked(), Asked::Close(files.tabs[1]));
    assert_eq!(files.harness.fs.text(&files.paths[1]), before);

    files.answer("dialog-choice-cancel");
    files.auto_save_time();
    files.finish_jobs();
    assert_ne!(files.harness.fs.text(&files.paths[1]), before);
    assert_eq!(
        files.asked(),
        Asked::Save(files.tabs[0], SaveContinuation::Auto)
    );
}

#[gpui::test]
async fn an_auto_save_conflict_does_not_replace_the_open_question(cx: &mut TestAppContext) {
    let mut files = TwoFiles::open(cx).await;
    let (first, second) = (files.tabs[0], files.tabs[1]);
    workspace_click(&files.handle, &mut files.visual, move |ws, _| {
        ws.saving.auto_savers.retain(|tab_id, _| *tab_id == first);
    });
    files.auto_save_time();
    assert!(files.is_saving());
    files.ask_to_close_second();
    files.finish_jobs();
    assert_eq!(files.asked(), Asked::Close(second));

    files.answer("dialog-choice-cancel");
    files.auto_save_time();
    files.finish_jobs();
    assert_eq!(files.asked(), Asked::Save(first, SaveContinuation::Auto));
}

#[gpui::test]
async fn a_save_conflict_is_asked_after_the_open_question(cx: &mut TestAppContext) {
    let mut files = TwoFiles::open(cx).await;
    files.save_first();
    files.ask_to_close_second();
    files.finish_jobs();
    assert_eq!(files.asked(), Asked::Close(files.tabs[1]));

    files.answer("dialog-choice-cancel");
    assert_eq!(
        files.asked(),
        Asked::Save(files.tabs[0], SaveContinuation::Manual)
    );
    files.answer("dialog-choice-overwrite");
    assert_eq!(files.asked(), Asked::Nothing);
    let text = files.harness.fs.text(&files.paths[0]).expect("first file");
    assert!(text.contains("Alice") || text.contains("$3"), "{text}");
}

#[gpui::test]
async fn a_failed_save_leaves_the_open_question_alone(cx: &mut TestAppContext) {
    let mut files = TwoFiles::open(cx).await;
    files.harness.jobs.drop_next_job();
    files.ask_to_close_second();
    files.save_first();
    files.finish_jobs();
    assert_eq!(files.asked(), Asked::Close(files.tabs[1]));
}

#[gpui::test]
async fn a_waiting_question_about_a_closed_tab_is_dropped(cx: &mut TestAppContext) {
    let mut files = TwoFiles::open(cx).await;
    files.save_first();
    files.ask_to_close_second();
    files.finish_jobs();
    let first = files.tabs[0];
    workspace_click(&files.handle, &mut files.visual, move |ws, _| {
        drop(ws.tabs.close_discard(first));
    });
    files.answer("dialog-choice-cancel");
    assert_eq!(files.asked(), Asked::Nothing);
}

#[gpui::test]
async fn asking_twice_about_one_tab_waits_only_once(cx: &mut TestAppContext) {
    let mut files = TwoFiles::open(cx).await;
    files.save_first();
    files.save_first();
    files.ask_to_close_second();
    files.finish_jobs();
    files.answer("dialog-choice-cancel");
    assert_eq!(
        files.asked(),
        Asked::Save(files.tabs[0], SaveContinuation::Manual)
    );
    files.answer("dialog-choice-cancel");
    assert_eq!(files.asked(), Asked::Nothing);
}
