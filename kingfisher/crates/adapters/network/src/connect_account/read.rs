//! Loopback listener for the OAuth browser callback.

use std::net::TcpListener as StdListener;

use futures_util::future::BoxFuture;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use url::Url;

use kingfisher_app::connect_account::{
    AccountError, CallbackParams, LoopbackListener, OAuthCallback,
};
use kingfisher_app::run_jobs::Cancel;

const MAX_HEADER_BYTES: usize = 16 * 1024;

/// Binds random loopback ports for OAuth callbacks.
pub struct LoopbackServer;

impl LoopbackServer {
    /// Creates a loopback server factory.
    pub fn new() -> Self {
        Self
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
        }))
    }
}

pub(crate) struct BoundCallback {
    listener: StdListener,
    redirect_uri: String,
}

impl OAuthCallback for BoundCallback {
    fn redirect_uri(&self) -> &str {
        &self.redirect_uri
    }

    fn wait(
        self: Box<Self>,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<CallbackParams, AccountError>> {
        Box::pin(serve(self.listener, cancel))
    }
}

async fn serve(listener: StdListener, cancel: Cancel) -> Result<CallbackParams, AccountError> {
    let listener =
        TcpListener::from_std(listener).map_err(|_| AccountError::CallbackUnavailable)?;
    loop {
        if let Some(params) = accept_callback(&listener, &cancel).await? {
            return Ok(params);
        }
    }
}

async fn accept_callback(
    listener: &TcpListener,
    cancel: &Cancel,
) -> Result<Option<CallbackParams>, AccountError> {
    let (mut socket, _) = tokio::select! {
        biased;
        _ = cancel.cancelled() => return Err(AccountError::Cancelled),
        result = listener.accept() => {
            result.map_err(|_| AccountError::CallbackUnavailable)?
        }
    };
    match read_callback(&mut socket, cancel).await {
        Ok(Some(params)) => {
            respond(&mut socket, 200, "authorized").await;
            Ok(Some(params))
        }
        Ok(None) => {
            respond(&mut socket, 400, "bad request").await;
            Ok(None)
        }
        Err(error) => {
            respond(&mut socket, 400, "bad request").await;
            Err(error)
        }
    }
}

async fn read_callback(
    socket: &mut tokio::net::TcpStream,
    cancel: &Cancel,
) -> Result<Option<CallbackParams>, AccountError> {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let read = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(AccountError::Cancelled),
            result = socket.read(&mut chunk) => {
                result.map_err(|_| AccountError::CallbackUnavailable)?
            }
        };
        if read == 0 {
            break;
        }
        let Some(bytes) = chunk.get(..read) else {
            continue;
        };
        buffer.extend_from_slice(bytes);
        if buffer.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
        if buffer.len() > MAX_HEADER_BYTES {
            return Err(AccountError::CallbackUnavailable);
        }
    }
    Ok(parse_callback(&buffer))
}

pub(crate) fn parse_callback(raw: &[u8]) -> Option<CallbackParams> {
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
    let mut code = None;
    let mut state = None;
    for (key, value) in url.query_pairs() {
        match key.as_ref() {
            "code" if !value.is_empty() => code = Some(value.into_owned()),
            "state" if !value.is_empty() => state = Some(value.into_owned()),
            _ => {}
        }
    }
    Some(CallbackParams {
        code: code?,
        state: state?,
    })
}

async fn respond(socket: &mut tokio::net::TcpStream, status: u16, body: &str) {
    let reason = if status == 200 { "OK" } else { "Bad Request" };
    let response = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    drop(socket.write_all(response.as_bytes()).await);
    drop(socket.shutdown().await);
}
