//! The servers the program talks to, all through one HTTP client.

use std::sync::Arc;

use futures_util::future::{BoxFuture, ready};
use kingfisher_app::allow_network::{NetworkPermission, RequestError};
use kingfisher_app::explore_online::{ExplorerError, ExplorerHttp, ExplorerRequest};
use kingfisher_app::install_engine::{
    ArchiveRequest, ArchiveSink, CatalogueRequest, EngineError, EngineHttp,
};
use kingfisher_app::probe_tablebase::{TablebaseError, TablebaseHttp, TablebaseRequest};
use kingfisher_app::run_jobs::Cancel;
use kingfisher_network::allow_network::HttpClient;
use kingfisher_network::explore_online::ExplorerClient;
use kingfisher_network::install_engine::EngineClient;
use kingfisher_network::probe_tablebase::TablebaseClient;
use tokio::runtime::Handle;

/// One connection per server.
pub struct Servers {
    /// Lists and downloads engines.
    pub engines: Arc<dyn EngineHttp>,
    /// Tells what was played in a position.
    pub explorer: Arc<dyn ExplorerHttp>,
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
            engines: Arc::new(EngineClient::new(client.clone())),
            explorer: Arc::new(ExplorerClient::new(client.clone())),
            tablebase: Arc::new(TablebaseClient::new(client)),
        }
    }

    /// Servers that never answer.
    pub fn unreachable() -> Self {
        Self {
            engines: Arc::new(Unreachable),
            explorer: Arc::new(Unreachable),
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

impl ExplorerHttp for Unreachable {
    fn fetch(
        &self,
        _: ExplorerRequest,
        _: Cancel,
    ) -> BoxFuture<'static, Result<Vec<u8>, ExplorerError>> {
        offline()
    }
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
