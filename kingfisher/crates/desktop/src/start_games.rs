//! Starts and stops play games on the desktop runtime.

use std::hash::{BuildHasher, Hash, Hasher};
use std::sync::Arc;

use futures_util::future::BoxFuture;
use kingfisher_app::play_engine::{
    OpeningBookFiles, PlayDeps, PlayError, PlayGame, PlayTab, RandomSource, StartedGame,
};
use kingfisher_app::run_engine::EngineLauncher;
use kingfisher_ui::open_window::{PlayRequest, PlayRuntime};
use tokio::runtime::Handle;

/// Starts and stops play games on the desktop runtime.
pub struct LocalPlay {
    runtime: Handle,
    launcher: Arc<dyn EngineLauncher>,
    books: Arc<dyn OpeningBookFiles>,
}

impl LocalPlay {
    /// Creates the play runtime port with the engine launcher and opening books.
    pub fn new(
        runtime: Handle,
        launcher: Arc<dyn EngineLauncher>,
        books: Arc<dyn OpeningBookFiles>,
    ) -> Self {
        Self {
            runtime,
            launcher,
            books,
        }
    }
}

impl PlayRuntime for LocalPlay {
    fn start(&self, request: PlayRequest) -> BoxFuture<'static, Result<StartedGame, PlayError>> {
        let runtime = self.runtime.clone();
        let launcher = Arc::clone(&self.launcher);
        let books = Arc::clone(&self.books);
        let task = self.runtime.spawn(async move {
            let PlayRequest { setup, cancel } = request;
            let deps = PlayDeps::new(
                launcher,
                books,
                runtime,
                RandomSource::seeded(entropy_seed()),
            );
            let (game, events) = PlayGame::prepare(setup, deps, &cancel).await?;
            Ok(StartedGame { game, events })
        });
        Box::pin(async move { task.await.unwrap_or(Err(PlayError::StartFailed)) })
    }

    fn close(&self, tab: PlayTab) -> BoxFuture<'static, ()> {
        let task = self.runtime.spawn(async move {
            tab.close().await;
        });
        Box::pin(async move {
            task.await.unwrap_or(());
        })
    }

    fn close_game(&self, game: PlayGame) -> BoxFuture<'static, ()> {
        let task = self.runtime.spawn(async move {
            game.close().await;
        });
        Box::pin(async move {
            task.await.unwrap_or(());
        })
    }
}

fn entropy_seed() -> u64 {
    let mut hasher = std::collections::hash_map::RandomState::new().build_hasher();
    std::process::id().hash(&mut hasher);
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0)
        .hash(&mut hasher);
    (&hasher as *const _ as usize).hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::sync::atomic::{AtomicUsize, Ordering};

    use kingfisher_app::play_engine::{
        ClockSetting, PlaySettings, PlayerSetting, SideSettings, StrengthSetting, Timestamp,
    };
    use kingfisher_app::run_engine::{
        EngineBinary, EngineDescription, EngineError, EngineLog, EngineSession, LineSink,
        OptionValue, SearchEnd, SearchRequest,
    };
    use kingfisher_app::run_jobs::Cancel;

    struct SlowLauncher {
        closed: Arc<AtomicUsize>,
    }

    struct DummySession {
        description: EngineDescription,
        closed: Arc<AtomicUsize>,
    }

    impl EngineSession for DummySession {
        fn description(&self) -> &EngineDescription {
            &self.description
        }

        fn configure<'a>(
            &'a mut self,
            _options: &'a [OptionValue],
        ) -> BoxFuture<'a, Result<(), EngineError>> {
            Box::pin(async { Ok(()) })
        }

        fn search<'a>(
            &'a mut self,
            _request: SearchRequest,
            _cancel: Cancel,
            _on_line: LineSink,
        ) -> BoxFuture<'a, Result<SearchEnd, EngineError>> {
            Box::pin(async { Err(EngineError::NotAnEngine) })
        }

        fn log(&self) -> EngineLog {
            EngineLog::new(1)
        }

        fn close(self: Box<Self>) -> BoxFuture<'static, ()> {
            self.closed.fetch_add(1, Ordering::SeqCst);
            Box::pin(async {})
        }
    }

    impl EngineLauncher for SlowLauncher {
        fn launch(
            &self,
            _engine: EngineBinary,
            _cancel: Cancel,
        ) -> BoxFuture<'static, Result<Box<dyn EngineSession>, EngineError>> {
            let closed = Arc::clone(&self.closed);
            Box::pin(async move {
                tokio::time::sleep(std::time::Duration::from_secs(2)).await;
                let session = DummySession {
                    description: EngineDescription {
                        name: "Slow".to_owned(),
                        author: String::new(),
                        options: Vec::new(),
                    },
                    closed,
                };
                Ok(Box::new(session) as Box<dyn EngineSession>)
            })
        }
    }

    struct PanicLauncher;

    impl EngineLauncher for PanicLauncher {
        fn launch(
            &self,
            _engine: EngineBinary,
            _cancel: Cancel,
        ) -> BoxFuture<'static, Result<Box<dyn EngineSession>, EngineError>> {
            panic!("launcher panicked")
        }
    }

    struct NoBooks;

    impl OpeningBookFiles for NoBooks {
        fn read_text(
            &self,
            path: &std::path::Path,
        ) -> Result<String, kingfisher_app::play_engine::BookError> {
            Err(kingfisher_app::play_engine::BookError::NotFound(
                path.to_path_buf(),
            ))
        }

        fn polyglot_len(
            &self,
            path: &std::path::Path,
        ) -> Result<u64, kingfisher_app::play_engine::BookError> {
            Err(kingfisher_app::play_engine::BookError::NotFound(
                path.to_path_buf(),
            ))
        }

        fn read_polyglot_chunk(
            &self,
            path: &std::path::Path,
            _offset: u64,
            _length: usize,
        ) -> Result<Vec<u8>, kingfisher_app::play_engine::BookError> {
            Err(kingfisher_app::play_engine::BookError::NotFound(
                path.to_path_buf(),
            ))
        }
    }

    fn engine_setup() -> kingfisher_app::play_engine::GameSetup {
        let clock = ClockSetting::Timed {
            initial_millis: 60_000,
            increment_millis: 0,
        };
        let settings = PlaySettings {
            colours: kingfisher_app::play_engine::ColourChoice::FirstWhite,
            first: SideSettings {
                name: "White".into(),
                player: PlayerSetting::Human,
                clock,
            },
            second: SideSettings {
                name: "Engine".into(),
                player: PlayerSetting::Engine {
                    binary: EngineBinary::new("/slow"),
                    options: Vec::new(),
                    strength: StrengthSetting::TimeControl,
                },
                clock,
            },
            start: kingfisher_app::play_engine::StartChoice::Standard,
            book: kingfisher_app::play_engine::BookSettings::Disabled,
            turns_board: false,
        };
        kingfisher_app::play_engine::SetupForm::from_settings(&settings)
            .setup("2026.12.30".into())
            .expect("a complete form")
    }

    #[tokio::test(start_paused = true)]
    async fn slow_launcher_does_not_consume_white_clock_time() {
        let closed = Arc::new(AtomicUsize::new(0));
        let launcher = Arc::new(SlowLauncher {
            closed: Arc::clone(&closed),
        });
        let play = LocalPlay::new(
            tokio::runtime::Handle::current(),
            launcher,
            Arc::new(NoBooks),
        );
        let request = PlayRequest {
            setup: engine_setup(),
            cancel: Cancel::new(),
        };
        let mut started = play
            .start(request)
            .await
            .expect("game starts after slow launch");
        assert_eq!(
            started.game.state(),
            &kingfisher_app::play_engine::GameState::SettingUp
        );
        assert_eq!(
            started
                .game
                .snapshot(Timestamp(5_000), false)
                .white_clock
                .as_ref()
                .map(|clock| clock.remaining),
            Some(kingfisher_app::play_engine::Millis(60_000))
        );
        started.game.begin(Timestamp(2_000)).expect("clock begins");
        let shown = started.game.snapshot(Timestamp(2_000), false);
        assert_eq!(
            shown.white_clock.as_ref().map(|clock| clock.remaining),
            Some(kingfisher_app::play_engine::Millis(60_000))
        );
        let later = started.game.snapshot(Timestamp(3_000), false);
        assert_eq!(
            later.white_clock.as_ref().map(|clock| clock.remaining),
            Some(kingfisher_app::play_engine::Millis(59_000))
        );
        started.game.close().await;
        assert_eq!(closed.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn a_panicking_start_job_reports_a_visible_failure() {
        let play = LocalPlay::new(
            tokio::runtime::Handle::current(),
            Arc::new(PanicLauncher),
            Arc::new(NoBooks),
        );
        let request = PlayRequest {
            setup: engine_setup(),
            cancel: Cancel::new(),
        };
        let result = play.start(request).await;
        assert!(matches!(result, Err(PlayError::StartFailed)));
    }
}
