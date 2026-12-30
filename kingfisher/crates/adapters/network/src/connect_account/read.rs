//! Loopback listener for the OAuth browser callback.

use std::net::TcpListener as StdListener;
use std::time::Duration;

use futures_util::future::BoxFuture;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use url::Url;

use kingfisher_app::allow_network::RequestError;
use kingfisher_app::connect_account::{
    AccountError, CallbackParams, CallbackRequest, LoopbackListener, OAuthCallback,
};
use kingfisher_app::run_jobs::Cancel;

const MAX_HEADER_BYTES: usize = 16 * 1024;
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(10);
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);

/// Binds random loopback ports for OAuth callbacks.
pub struct LoopbackServer {
    connection_timeout: Duration,
    overall_timeout: Duration,
}

impl LoopbackServer {
    /// Creates a loopback server factory.
    pub fn new() -> Self {
        Self {
            connection_timeout: CONNECTION_TIMEOUT,
            overall_timeout: SIGN_IN_TIMEOUT,
        }
    }

    #[cfg(test)]
    pub(crate) fn with_timeouts(connection_timeout: Duration, overall_timeout: Duration) -> Self {
        Self {
            connection_timeout,
            overall_timeout,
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
        }))
    }
}

struct BoundCallback {
    listener: StdListener,
    redirect_uri: String,
    connection_timeout: Duration,
    overall_timeout: Duration,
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
        Box::pin(serve(
            self.listener,
            request,
            cancel,
            CallbackTimeouts {
                connection: self.connection_timeout,
                overall: self.overall_timeout,
            },
        ))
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

async fn accept_loop(
    listener: TcpListener,
    request: CallbackRequest,
    cancel: Cancel,
    connection_timeout: Duration,
) -> Result<CallbackParams, AccountError> {
    let mut tasks: JoinSet<Option<CallbackOutcome>> = JoinSet::new();
    loop {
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
            accepted = listener.accept() => {
                let (socket, _) =
                    accepted.map_err(|_| AccountError::CallbackUnavailable)?;
                let request = request.clone();
                let cancel = cancel.clone();
                tasks.spawn(async move {
                    handle_connection(socket, request, cancel, connection_timeout).await
                });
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
    _cancel: Cancel,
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
        if buffer.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
        if buffer.len() > MAX_HEADER_BYTES {
            return Err(());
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
