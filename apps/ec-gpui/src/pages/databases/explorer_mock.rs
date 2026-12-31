//! File-backed answers for the Lichess explorer in debug builds.

use ec_accounts::HttpClient;
#[cfg(debug_assertions)]
use ec_accounts::{CancelToken, HttpError, HttpHeaders, HttpRequest, HttpResponse, HttpStream};
use std::path::PathBuf;
use std::sync::Arc;

#[cfg(debug_assertions)]
pub(super) fn explorer_mock_dir() -> Option<PathBuf> {
    std::env::var_os("EC_GPUI_EXPLORER_MOCK")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

#[cfg(not(debug_assertions))]
pub(super) fn explorer_mock_dir() -> Option<PathBuf> {
    None
}

#[cfg(debug_assertions)]
pub(crate) fn explorer_mock_http() -> Option<Arc<dyn HttpClient>> {
    explorer_mock_dir().map(|dir| Arc::new(MockExplorerHttp { dir }) as Arc<dyn HttpClient>)
}

#[cfg(not(debug_assertions))]
pub(crate) fn explorer_mock_http() -> Option<Arc<dyn HttpClient>> {
    None
}

/// Debug-only file-backed explorer HTTP client used by the visual smoke
/// script (`EC_GPUI_EXPLORER_MOCK=<dir>`): `explorer.json` / `lichess.json` /
/// `masters.json` answer explorer requests and `<id>.pgn` or `game.pgn`
/// answers Lichess game export requests. Tests use their own mock HTTP.
#[cfg(debug_assertions)]
pub(super) struct MockExplorerHttp {
    pub(super) dir: PathBuf,
}

#[cfg(debug_assertions)]
impl MockExplorerHttp {
    pub(super) fn reply(&self, request: &str) -> (u16, &'static str, Vec<u8>) {
        let files = match request.split_once("/game/export/") {
            Some((_, id)) => {
                let id: String = id.chars().take(8).collect();
                [format!("{id}.pgn"), "game.pgn".into()]
            }
            None if request.contains("/masters") => ["masters.json".into(), "explorer.json".into()],
            None => ["lichess.json".into(), "explorer.json".into()],
        };
        let mut bodies = files
            .iter()
            .filter_map(|file| std::fs::read(self.dir.join(file)).ok());
        match bodies.next() {
            Some(body) => (200, "OK", body),
            None => (404, "Not Found", Vec::new()),
        }
    }
}

#[cfg(debug_assertions)]
#[async_trait::async_trait]
impl HttpClient for MockExplorerHttp {
    async fn send(
        &self,
        request: HttpRequest,
        cancel: &CancelToken,
    ) -> Result<HttpResponse, HttpError> {
        if cancel.is_cancelled() {
            return Err(HttpError::Cancelled);
        }
        let (status, status_text, body) = self.reply(&request.url);
        Ok(HttpResponse {
            status,
            status_text: status_text.into(),
            url: request.url,
            headers: HttpHeaders::new().with("Content-Type", "application/json"),
            body,
        })
    }

    async fn stream(
        &self,
        _request: HttpRequest,
        _cancel: &CancelToken,
    ) -> Result<HttpStream, HttpError> {
        Err(HttpError::Transport(
            "stream is not used by the explorer mock".into(),
        ))
    }
}
