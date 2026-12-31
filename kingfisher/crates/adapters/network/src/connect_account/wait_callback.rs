//! Loopback listener for the OAuth browser callback.

use std::future::Future;
use std::net::TcpListener as StdListener;
use std::pin::Pin;
use std::time::Duration;

use futures_util::future::BoxFuture;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Handle;
use tokio::task::JoinSet;
use url::Url;

use kingfisher_app::allow_network::RequestError;
use kingfisher_app::connect_account::{
    AccountError, CallbackParams, CallbackRequest, LoopbackListener, OAuthCallback,
};
use kingfisher_app::run_jobs::Cancel;

use crate::allow_network::run_inside;

const MAX_HEADER_BYTES: usize = 16_384;
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(10);
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);
const ACCEPT_RETRY_DELAY: Duration = Duration::from_millis(50);

/// Binds random loopback ports for OAuth callbacks.
pub struct LoopbackServer {
    connection_timeout: Duration,
    overall_timeout: Duration,
    runtime: Option<Handle>,
}

impl LoopbackServer {
    /// Creates a loopback server factory.
    pub fn new() -> Self {
        Self {
            connection_timeout: CONNECTION_TIMEOUT,
            overall_timeout: SIGN_IN_TIMEOUT,
            runtime: None,
        }
    }

    /// Listens on `runtime`, for callers that wait outside of it.
    pub fn on_runtime(mut self, runtime: Handle) -> Self {
        self.runtime = Some(runtime);
        self
    }

    #[cfg(test)]
    pub(crate) fn with_timeouts(connection_timeout: Duration, overall_timeout: Duration) -> Self {
        Self {
            connection_timeout,
            overall_timeout,
            runtime: None,
        }
    }
}

impl Default for LoopbackServer {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for LoopbackServer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("LoopbackServer")
    }
}

impl LoopbackListener for LoopbackServer {
    fn bind(&self) -> Result<Box<dyn OAuthCallback>, AccountError> {
        let listener =
            StdListener::bind("127.0.0.1:0").map_err(|_| AccountError::CallbackUnavailable)?;
        listener
            .set_nonblocking(true)
            .map_err(|_| AccountError::CallbackUnavailable)?;
        let address = listener
            .local_addr()
            .map_err(|_| AccountError::CallbackUnavailable)?;
        Ok(Box::new(BoundCallback {
            listener,
            redirect_uri: format!("http://127.0.0.1:{}/callback", address.port()),
            connection_timeout: self.connection_timeout,
            overall_timeout: self.overall_timeout,
            runtime: self.runtime.clone(),
        }))
    }
}

struct BoundCallback {
    listener: StdListener,
    redirect_uri: String,
    connection_timeout: Duration,
    overall_timeout: Duration,
    runtime: Option<Handle>,
}

impl OAuthCallback for BoundCallback {
    fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    fn wait(
        self: Box<Self>,
        request: CallbackRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<CallbackParams, AccountError>> {
        let timeouts = CallbackTimeouts {
            connection: self.connection_timeout,
            overall: self.overall_timeout,
        };
        Box::pin(async move {
            let serving = serve(self.listener, request, cancel, timeouts);
            run_inside(self.runtime.as_ref(), serving).await
        })
    }
}

struct CallbackTimeouts {
    connection: Duration,
    overall: Duration,
}

async fn serve(
    listener: StdListener,
    request: CallbackRequest,
    cancel: Cancel,
    timeouts: CallbackTimeouts,
) -> Result<CallbackParams, AccountError> {
    let listener =
        TcpListener::from_std(listener).map_err(|_| AccountError::CallbackUnavailable)?;
    match tokio::time::timeout(
        timeouts.overall,
        accept_loop(listener, request, cancel, timeouts.connection),
    )
    .await
    {
        Ok(result) => result,
        Err(_) => Err(RequestError::TimedOut.into()),
    }
}

/// Parsed callback query parameters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum CallbackQuery {
    Code { code: String, state: String },
    Error { error: String, state: String },
}

enum CallbackOutcome {
    Params(CallbackParams),
    Denied,
}

trait Acceptor {
    fn accept(&self) -> Pin<Box<dyn Future<Output = std::io::Result<TcpStream>> + Send + '_>>;
}

impl Acceptor for TcpListener {
    fn accept(&self) -> Pin<Box<dyn Future<Output = std::io::Result<TcpStream>> + Send + '_>> {
        Box::pin(async move { TcpListener::accept(self).await.map(|(socket, _)| socket) })
    }
}

async fn accept_loop<A: Acceptor>(
    listener: A,
    request: CallbackRequest,
    cancel: Cancel,
    connection_timeout: Duration,
) -> Result<CallbackParams, AccountError> {
    let mut tasks: JoinSet<Option<CallbackOutcome>> = JoinSet::new();
    let mut retry_at: Option<tokio::time::Instant> = None;
    loop {
        let retry_target = retry_at;
        let retry_sleep = async move {
            if let Some(at) = retry_target {
                tokio::time::sleep_until(at).await;
            } else {
                std::future::pending::<()>().await;
            }
        };
        tokio::pin!(retry_sleep);
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {
                tasks.abort_all();
                return Err(RequestError::Cancelled.into());
            }
            Some(joined) = tasks.join_next(), if !tasks.is_empty() => {
                if let Some(outcome) = handle_join(joined) {
                    tasks.abort_all();
                    return match outcome {
                        CallbackOutcome::Params(params) => Ok(params),
                        CallbackOutcome::Denied => Err(AccountError::Denied),
                    };
                }
            }
            () = &mut retry_sleep => {
                retry_at = None;
            }
            accepted = listener.accept(), if retry_at.is_none() => {
                match accepted {
                    Ok(socket) => {
                        let request = request.clone();
                        tasks.spawn(async move {
                            handle_connection(socket, request, connection_timeout).await
                        });
                    }
                    Err(_) => {
                        retry_at = Some(tokio::time::Instant::now() + ACCEPT_RETRY_DELAY);
                    }
                }
            }
        }
    }
}

fn handle_join(
    joined: Result<Option<CallbackOutcome>, tokio::task::JoinError>,
) -> Option<CallbackOutcome> {
    joined.ok().flatten()
}

async fn handle_connection(
    mut socket: TcpStream,
    request: CallbackRequest,
    timeout: Duration,
) -> Option<CallbackOutcome> {
    let read = tokio::time::timeout(timeout, read_callback(&mut socket)).await;
    let query = match read {
        Ok(Ok(Some(query))) => query,
        _ => {
            reply(&mut socket, 400, &request.page.failure, timeout).await;
            return None;
        }
    };
    handle_query(&mut socket, request, query, timeout).await
}

async fn handle_query(
    socket: &mut TcpStream,
    request: CallbackRequest,
    query: CallbackQuery,
    timeout: Duration,
) -> Option<CallbackOutcome> {
    match query {
        CallbackQuery::Code { code, state } if state == request.expected_state => {
            reply(socket, 200, &request.page.success, timeout).await;
            Some(CallbackOutcome::Params(CallbackParams { code, state }))
        }
        CallbackQuery::Error { state, .. } if state == request.expected_state => {
            reply(socket, 200, &request.page.failure, timeout).await;
            Some(CallbackOutcome::Denied)
        }
        _ => {
            reply(socket, 400, &request.page.failure, timeout).await;
            None
        }
    }
}

async fn read_callback(socket: &mut TcpStream) -> Result<Option<CallbackQuery>, ()> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let read = socket.read(&mut chunk).await.map_err(|_| ())?;
        if read == 0 {
            break;
        }
        let bytes = chunk.get(..read).unwrap_or_default();
        buffer.extend_from_slice(bytes);
        if buffer.len() > MAX_HEADER_BYTES {
            return Err(());
        }
        if buffer.ends_with(b"\r\n\r\n") {
            break;
        }
    }
    Ok(parse_callback(&buffer))
}

pub(crate) fn parse_callback(raw: &[u8]) -> Option<CallbackQuery> {
    let text = std::str::from_utf8(raw).ok()?;
    let mut parts = text.lines().next()?.split_whitespace();
    if parts.next()? != "GET" {
        return None;
    }
    let target = parts.next()?;
    let url = Url::parse(&format!("http://127.0.0.1{target}")).ok()?;
    if url.path() != "/callback" {
        return None;
    }
    parse_query(&url)
}

fn parse_query(url: &Url) -> Option<CallbackQuery> {
    let mut code = None;
    let mut state = None;
    let mut error = None;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "code" if !value.is_empty() => code = Some(value.into_owned()),
            "state" if !value.is_empty() => state = Some(value.into_owned()),
            "error" if !value.is_empty() => error = Some(value.into_owned()),
            _ => {}
        }
    }
    if let Some(error) = error {
        return Some(CallbackQuery::Error {
            error,
            state: state.unwrap_or_default(),
        });
    }
    Some(CallbackQuery::Code {
        code: code?,
        state: state?,
    })
}

async fn reply(socket: &mut TcpStream, status: u16, body: &str, timeout: Duration) {
    let reason = if status == 200 { "OK" } else { "Bad Request" };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    drop(
        tokio::time::timeout(timeout, async {
            drop(socket.write_all(response.as_bytes()).await);
            drop(socket.shutdown().await);
        })
        .await,
    );
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::disallowed_methods,
        clippy::disallowed_types,
        clippy::excessive_nesting,
        reason = "tests use paused Tokio time and assert accept retry behaviour"
    )]

    use super::*;
    use kingfisher_app::connect_account::CallbackPage;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    struct FailingOnce {
        inner: TcpListener,
        calls: Arc<AtomicUsize>,
        fail: AtomicBool,
    }

    impl Acceptor for FailingOnce {
        fn accept(&self) -> Pin<Box<dyn Future<Output = std::io::Result<TcpStream>> + Send + '_>> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                if self.fail.swap(false, Ordering::SeqCst) {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::ConnectionAborted,
                        "browser closed the connection",
                    ));
                }
                self.inner.accept().await.map(|(socket, _)| socket)
            })
        }
    }

    #[tokio::test]
    async fn exact_header_limit_accepts_a_valid_callback() {
        let callback = LoopbackServer::new().bind().unwrap();
        let address = callback.redirect_uri().to_owned();
        let address: std::net::SocketAddr = address
            .strip_prefix("http://")
            .unwrap()
            .strip_suffix("/callback")
            .unwrap()
            .parse()
            .unwrap();
        let request = CallbackRequest {
            expected_state: "expected".to_owned(),
            page: CallbackPage::new("ok", "failed"),
        };
        let task = tokio::spawn(async move { callback.wait(request, Cancel::new()).await });
        let prefix = b"GET /callback?code=exact&state=expected HTTP/1.1\r\nX-Pad: ";
        let suffix = b"\r\n\r\n";
        let mut raw = prefix.to_vec();
        raw.extend(std::iter::repeat_n(
            b'a',
            MAX_HEADER_BYTES - prefix.len() - suffix.len(),
        ));
        raw.extend_from_slice(suffix);
        assert_eq!(raw.len(), MAX_HEADER_BYTES);
        let mut browser = TcpStream::connect(address).await.unwrap();
        browser.write_all(&raw).await.unwrap();
        let mut response = Vec::new();
        browser.read_to_end(&mut response).await.unwrap();
        assert!(String::from_utf8_lossy(&response).starts_with("HTTP/1.1 200 OK"));
        let params = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(params.code, "exact");
    }

    #[tokio::test(start_paused = true)]
    async fn failed_accept_waits_then_accepts_the_next_connection() {
        let inner = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = inner.local_addr().unwrap();
        let mut browser = TcpStream::connect(address).await.unwrap();
        browser
            .write_all(b"GET /callback?code=ok&state=expected HTTP/1.1\r\nHost: x\r\n\r\n")
            .await
            .unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let acceptor = FailingOnce {
            inner,
            calls: Arc::clone(&calls),
            fail: AtomicBool::new(true),
        };
        let request = CallbackRequest {
            expected_state: "expected".to_owned(),
            page: CallbackPage::new("ok", "failed"),
        };
        let task = tokio::spawn(accept_loop(
            acceptor,
            request,
            Cancel::new(),
            Duration::from_secs(1),
        ));
        tokio::task::yield_now().await;
        tokio::task::yield_now().await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        tokio::time::advance(ACCEPT_RETRY_DELAY).await;
        let result = tokio::time::timeout(Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(result.code, "ok");
        assert_eq!(result.state, "expected");
        assert!(calls.load(Ordering::SeqCst) >= 2);
    }
}
