//! The servers the program talks to, all through one HTTP client.

use std::path::Path;
use std::sync::Arc;

use futures_util::future::{BoxFuture, ready};
use kingfisher_app::allow_network::{NetworkPermission, RequestError};
use kingfisher_app::check_update::{UpdateError, UpdateHttp, UpdateRequest};
use kingfisher_app::connect_account::{
    AccessToken, AccountError, AccountFlow, AccountHttp, AccountKey, AccountProfile,
    ArchiveRequest as GamesRequest, ArchivesRequest, DownloadedGame, LichessGamesRequest,
    LoopbackListener, OAuthCallback, PgnSink, ProfileRequest, RevokeRequest, TokenExchangeRequest,
    TokenStorage, TokenVault,
};
use kingfisher_app::explore_online::{ExplorerError, ExplorerHttp, ExplorerRequest};
use kingfisher_app::find_fide_player::{FideError, FideHttp, FideRequest};
use kingfisher_app::import_puzzles::{ImportPuzzlesError, ListJob, PuzzleListPort};
use kingfisher_app::install_engine::{
    ArchiveRequest, ArchiveSink, CatalogueRequest, EngineError, EngineHttp,
};
use kingfisher_app::paste_game::{LinkHttp, LinkRequest, PasteError};
use kingfisher_app::probe_tablebase::{TablebaseError, TablebaseHttp, TablebaseRequest};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_network::allow_network::HttpClient;
use kingfisher_network::check_update::UpdateClient;
use kingfisher_network::connect_account::{ConnectAccountClient, KeyringVault, LoopbackServer};
use kingfisher_network::explore_online::ExplorerClient;
use kingfisher_network::find_fide_player::FideClient;
use kingfisher_network::import_puzzles::PuzzleListClient;
use kingfisher_network::install_engine::EngineClient;
use kingfisher_network::paste_game::LinkClient;
use kingfisher_network::probe_tablebase::TablebaseClient;
use tokio::runtime::Handle;

/// One connection per server.
pub struct Servers {
    /// Knows players and their games.
    pub accounts: AccountFlow,
    /// Lists the releases of Kingfisher.
    pub releases: Arc<dyn UpdateHttp>,
    /// Lists and downloads engines.
    pub engines: Arc<dyn EngineHttp>,
    /// Tells what was played in a position.
    pub explorer: Arc<dyn ExplorerHttp>,
    /// Searches the rating list of FIDE.
    pub fide: Arc<dyn FideHttp>,
    /// Knows single games by their link.
    pub games: Arc<dyn LinkHttp>,
    /// Publishes the puzzles of Lichess.
    pub puzzles: Arc<dyn PuzzleListPort>,
    /// Knows every endgame with few pieces.
    pub tablebase: Arc<dyn TablebaseHttp>,
}

impl Servers {
    /// The real servers, asked on `runtime` and only while `permission` allows it.
    pub fn connect(permission: &NetworkPermission, runtime: &Handle) -> Self {
        let Ok(client) = HttpClient::new(permission.clone()) else {
            return Self::unreachable();
        };
        let client = client.on_runtime(runtime.clone());
        Self {
            accounts: AccountFlow::new(
                Arc::new(ConnectAccountClient::new(client.clone())),
                Arc::new(KeyringVault::new().on_runtime(runtime.clone())),
                Arc::new(LoopbackServer::new().on_runtime(runtime.clone())),
            ),
            releases: Arc::new(UpdateClient::new(client.clone())),
            engines: Arc::new(EngineClient::new(client.clone())),
            explorer: Arc::new(ExplorerClient::new(client.clone())),
            fide: Arc::new(FideClient::new(client.clone())),
            games: Arc::new(LinkClient::new(client.clone())),
            puzzles: Arc::new(PuzzleListClient::new(client.clone())),
            tablebase: Arc::new(TablebaseClient::new(client)),
        }
    }

    /// Servers that never answer.
    pub fn unreachable() -> Self {
        Self {
            accounts: AccountFlow::new(
                Arc::new(Unreachable),
                Arc::new(Unreachable),
                Arc::new(Unreachable),
            ),
            releases: Arc::new(Unreachable),
            engines: Arc::new(Unreachable),
            explorer: Arc::new(Unreachable),
            fide: Arc::new(Unreachable),
            games: Arc::new(Unreachable),
            puzzles: Arc::new(Unreachable),
            tablebase: Arc::new(Unreachable),
        }
    }
}

struct Unreachable;

fn offline<T: Send + 'static, E: From<RequestError> + Send + 'static>()
-> BoxFuture<'static, Result<T, E>> {
    Box::pin(ready(Err(RequestError::Offline.into())))
}

impl EngineHttp for Unreachable {
    fn fetch_catalogue(
        &self,
        _: CatalogueRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, EngineError>> {
        offline()
    }

    fn download_archive(
        &self,
        _: ArchiveRequest,
        _: Cancel,
        _: Arc<dyn ArchiveSink>,
    ) -> BoxFuture<'static, Result<(), EngineError>> {
        offline()
    }
}

impl UpdateHttp for Unreachable {
    fn fetch(
        &self,
        _: UpdateRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, UpdateError>> {
        offline()
    }
}

impl ExplorerHttp for Unreachable {
    fn fetch(
        &self,
        _: ExplorerRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, ExplorerError>> {
        offline()
    }
}

impl FideHttp for Unreachable {
    fn fetch(&self, _: FideRequest, _: Cancel) -> BoxFuture<'static, Result<Vec<u8>, FideError>> {
        offline()
    }
}

impl LinkHttp for Unreachable {
    fn fetch(&self, _: LinkRequest, _: Cancel) -> BoxFuture<'static, Result<Vec<u8>, PasteError>> {
        offline()
    }
}

impl PuzzleListPort for Unreachable {
    fn download(&self, _: ListJob) -> BoxFuture<'static, Result<(), ImportPuzzlesError>> {
        offline()
    }

    fn discard(&self, _: &Path) {}
}

impl TablebaseHttp for Unreachable {
    fn fetch(
        &self,
        _: TablebaseRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, TablebaseError>> {
        offline()
    }
}

impl AccountHttp for Unreachable {
    fn fetch_profile(
        &self,
        _: ProfileRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<AccountProfile, AccountError>> {
        offline()
    }

    fn exchange_code(
        &self,
        _: TokenExchangeRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<AccessToken, AccountError>> {
        offline()
    }

    fn revoke_token(
        &self,
        _: RevokeRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<(), AccountError>> {
        offline()
    }

    fn list_archives(
        &self,
        _: ArchivesRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<String>, AccountError>> {
        offline()
    }

    fn fetch_games(
        &self,
        _: GamesRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<DownloadedGame>, AccountError>> {
        offline()
    }

    fn stream_lichess_games(
        &self,
        _: LichessGamesRequest,
        _: Cancel,
        _: Arc<dyn PgnSink>,
    ) -> BoxFuture<'static, Result<(), AccountError>> {
        offline()
    }
}

impl TokenVault for Unreachable {
    fn save(
        &self,
        _: AccountKey,
        _: AccessToken,
    ) -> BoxFuture<'static, Result<TokenStorage, AccountError>> {
        offline()
    }

    fn load(&self, _: AccountKey) -> BoxFuture<'static, Result<Option<AccessToken>, AccountError>> {
        offline()
    }

    fn delete(&self, _: AccountKey) -> BoxFuture<'static, Result<(), AccountError>> {
        offline()
    }
}

impl LoopbackListener for Unreachable {
    fn bind(&self) -> Result<Box<dyn OAuthCallback>, AccountError> {
        Err(RequestError::Offline.into())
    }
}
