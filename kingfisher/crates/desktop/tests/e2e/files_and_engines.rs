//! Files page editing and engine archive installation across restarts.

use std::path::PathBuf;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use gpui::TestAppContext;
use kingfisher_app::install_engine::{
    ArchiveRequest, ArchiveSink, CatalogueRequest, EngineError, EngineHttp, stable_engine_id,
};
use kingfisher_app::run_jobs::Cancel;
use tempfile::tempdir;

use kingfisher_desktop::connect_servers::Servers;

use crate::drive_program::Program;

const GAME: &str =
    "[White \"Anna\"]\n[Black \"Ben\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Nf3 Nc6 1-0\n";
const ENGINE_NAME: &str = "Archive Engine";

#[gpui::test]
async fn a_move_survives_renaming_its_file_on_the_files_page_and_restarting(
    cx: &mut TestAppContext,
) {
    let profile = tempdir().expect("profile");
    let mut program = Program::start(cx, profile.path(), &[]).await;
    let (original, renamed) = create_and_play_on_files(&mut program, profile.path());
    rename_game_on_files(&mut program, &original, &renamed);
    program.click("sidebar-board");
    program.wait_for("edit-game-view");
    program.press_save();
    program.wait_until("the move in the renamed file", |_| {
        std::fs::read_to_string(&renamed)
            .map(|text| text.contains("e4"))
            .unwrap_or(false)
    });
    assert!(!original.exists());
    program.ask_to_quit();
    program.wait_for_end();
    reopen_and_move_after_restart(cx, profile.path(), &original, &renamed).await;
}

fn create_and_play_on_files(
    program: &mut Program<'_>,
    profile: &std::path::Path,
) -> (PathBuf, PathBuf) {
    program.click("sidebar-files");
    program.wait_for("files-page");
    program.click("files-create-dir");
    program.wait_for("files-dialog");
    program.click("files-dialog-field");
    program.type_text("club");
    program.click("files-dialog-confirm");
    let folder = profile.join("games").join("club");
    program.wait_until("the new folder", |_| folder.is_dir());
    program.wait_for("file-row-0");
    program.click("file-row-0");
    program.click("files-create-file");
    program.wait_for("files-dialog");
    program.click("files-dialog-field");
    program.type_text("game");
    program.click("files-dialog-confirm");
    let original = folder.join("game.pgn");
    let renamed = folder.join("renamed.pgn");
    program.wait_until("the new game file", |_| original.is_file());
    program.wait_for("file-row-1");
    program.click("file-row-1");
    program.press("enter");
    program.wait_for("edit-game-view");
    program.click("enter-move-hit");
    program.press("space");
    program.type_text("e2e4");
    program.press("enter");
    (original, renamed)
}

fn rename_game_on_files(
    program: &mut Program<'_>,
    original: &std::path::Path,
    renamed: &std::path::Path,
) {
    program.click("sidebar-files");
    program.wait_for("files-page");
    program.wait_for("file-row-1");
    program.click("file-row-1");
    program.click("files-rename");
    program.wait_for("files-dialog");
    program.click("files-dialog-field");
    if cfg!(target_os = "macos") {
        program.press("cmd-a");
    } else {
        program.press("ctrl-a");
    }
    program.type_text("renamed");
    program.click("files-dialog-confirm");
    program.wait_until("the renamed file", |_| {
        renamed.is_file() && !original.exists()
    });
}

async fn reopen_and_move_after_restart(
    cx: &mut TestAppContext,
    profile: &std::path::Path,
    original: &std::path::Path,
    renamed: &std::path::Path,
) {
    let mut program = Program::start(cx, profile, &[]).await;
    program.wait_for("edit-game-view");
    program.click("enter-move-hit");
    program.press("space");
    program.type_text("e7e5");
    program.press("enter");
    program.press_save();
    program.wait_until("the later move in the renamed file", |_| {
        std::fs::read_to_string(renamed)
            .map(|text| text.contains("e4") && text.contains("e5"))
            .unwrap_or(false)
    });
    assert!(!original.exists(), "the old name is not recreated");
    program.ask_to_quit();
    program.wait_for_end();
}

#[gpui::test]
async fn a_catalogue_engine_archive_is_installed_analysed_and_listed_after_restart(
    cx: &mut TestAppContext,
) {
    let profile = tempdir().expect("profile");
    let folder = tempdir().expect("folder");
    let game = folder.path().join("game.pgn");
    std::fs::write(&game, GAME).expect("game file");
    let servers = LocalEngineSource::servers();
    let paths = std::slice::from_ref(&game);
    let mut program = Program::start_with(cx, profile.path(), paths, |_, _| servers).await;
    program.wait_for("edit-game-view");
    program.click("sidebar-engines");
    program.wait_for("engines-page");
    program.click("engine-catalogue-load");
    program.wait_for("engine-catalogue-entry-0");
    program.click("engine-download-0");
    let binary = profile.path().join("engines/Archive_Engine-1/engine");
    let id = stable_engine_id(&binary).as_str().to_owned();
    program.wait_for(&format!("engine-row-{id}"));
    let archive = profile
        .path()
        .join("engines/downloads/journey-engine-1.archive");
    program.wait_until("the archive is removed", |_| {
        binary.is_file() && !archive.exists()
    });
    program.wait_until("the engine list is stored", |_| {
        std::fs::read_to_string(profile.path().join("choices.json"))
            .map(|text| text.contains("Archive_Engine-1"))
            .unwrap_or(false)
    });
    let leftovers: Vec<_> = std::fs::read_dir(profile.path().join("engines"))
        .expect("engines folder")
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .filter(|name| name.to_string_lossy().starts_with('.'))
        .collect();
    assert!(leftovers.is_empty(), "staging leftovers: {leftovers:?}");
    program.click("sidebar-board");
    program.wait_for("edit-game-view");
    program.click(&format!("analysis-switch-{id}"));
    program.wait_for(&format!("analysis-line-{id}-0"));
    remove_and_reinstall_catalogue_engine(&mut program, profile.path(), &binary, &id);
    program.ask_to_quit();
    program.wait_for_end();

    let mut program = Program::start(cx, profile.path(), &[]).await;
    program.click("sidebar-engines");
    program.wait_for("engines-page");
    program.wait_for(&format!("engine-row-{id}"));
    program.ask_to_quit();
    program.wait_for_end();
}

fn remove_and_reinstall_catalogue_engine(
    program: &mut Program<'_>,
    profile: &std::path::Path,
    binary: &std::path::Path,
    id: &str,
) {
    program.click("sidebar-engines");
    program.wait_for("engines-page");
    program.wait_for(&format!("engine-row-{id}"));
    program.click("engine-remove");
    program.wait_for("engines-dialog");
    program.click("engine-remove-confirm");
    let folder = profile.join("engines/Archive_Engine-1");
    program.wait_until("the engine folder moved to the trash", |_| !folder.exists());
    program.wait_for("engines-empty");
    program.click("engine-catalogue-load");
    program.wait_for("engine-catalogue-entry-0");
    program.click("engine-download-0");
    program.wait_until("the reinstalled engine", |_| binary.is_file());
    program.wait_for(&format!("engine-row-{id}"));
}

struct LocalEngineSource {
    archive: Vec<u8>,
    catalogue: String,
}

impl LocalEngineSource {
    /// A catalogue with the journey engine; nothing else answers.
    fn servers() -> Servers {
        Servers {
            engines: Arc::new(Self::new()),
            ..Servers::unreachable()
        }
    }

    fn new() -> Self {
        let archive = engine_archive();
        let os = std::env::consts::OS;
        let catalogue = format!(
            r#"[{{"name":"{ENGINE_NAME}","version":"1","os":"{os}","bmi2":false,"downloadLink":"https://local.test/journey-engine.tar.gz","path":"journey-engine/engine","downloadSize":{}}}]"#,
            archive.len()
        );
        Self { archive, catalogue }
    }
}

impl EngineHttp for LocalEngineSource {
    fn fetch_catalogue(
        &self,
        _request: CatalogueRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, EngineError>> {
        let body = self.catalogue.as_bytes().to_vec();
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(EngineError::Request(
                    kingfisher_app::allow_network::RequestError::Cancelled,
                ));
            }
            Ok(body)
        })
    }

    fn download_archive(
        &self,
        _request: ArchiveRequest,
        cancel: Cancel,
        sink: Arc<dyn ArchiveSink>,
    ) -> BoxFuture<'static, Result<(), EngineError>> {
        let archive = self.archive.clone();
        Box::pin(async move {
            if cancel.is_cancelled() {
                return Err(EngineError::Request(
                    kingfisher_app::allow_network::RequestError::Cancelled,
                ));
            }
            for chunk in archive.chunks(4096) {
                sink.write(chunk)?;
            }
            Ok(())
        })
    }
}

fn engine_archive() -> Vec<u8> {
    use std::io::Write;
    let executable = std::env::current_exe().expect("test program");
    let script = format!(
        "#!/bin/sh\nexec '{}' --ignored --exact play_uci_engine::acts_as_engine --nocapture\n",
        executable.display()
    );
    let mut tar = tar::Builder::new(Vec::new());
    let mut header = tar::Header::new_gnu();
    header.set_size(script.len() as u64);
    header.set_mode(0o755);
    header.set_cksum();
    tar.append_data(&mut header, "journey-engine/engine", script.as_bytes())
        .expect("tar entry");
    let tar_bytes = tar.into_inner().expect("tar finish");
    let mut gzip = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    gzip.write_all(&tar_bytes).expect("gzip write");
    gzip.finish().expect("gzip finish")
}
