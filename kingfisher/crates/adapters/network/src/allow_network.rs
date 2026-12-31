//! The only HTTP client. Every request checks the network permission.

use std::fmt;
use std::time::Duration;

use kingfisher_app::allow_network::NetworkPermission;
use kingfisher_app::run_jobs::Cancel;
use tokio::runtime::Handle;
use url::Url;

mod parse_retry;
mod read_response;
mod run_inside;
mod send_request;
mod verify_url;

#[cfg(test)]
pub(crate) mod tests;

pub use kingfisher_app::allow_network::RequestError;
pub(crate) use run_inside::run_inside;

/// Generic identifier sent with every request.
pub const USER_AGENT: &str = concat!("Kingfisher/", env!("CARGO_PKG_VERSION"));

/// Default overall timeout of one request.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

/// Default maximum response body size.
pub const DEFAULT_MAX_BYTES: u64 = 8_388_608;

/// Default time a stream may wait between two body chunks.
pub const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_secs(30);

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// HTTP method of a request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    /// Retrieves a resource.
    Get,
    /// Sends a payload.
    Post,
    /// Removes a resource.
    Delete,
}

/// An outgoing HTTP request without any transport-specific types.
#[derive(Clone)]
pub struct Request {
    method: Method,
    url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    timeout: Duration,
    idle_timeout: Duration,
    max_bytes: u64,
}

impl Request {
    fn new(method: Method, url: impl Into<String>) -> Self {
        Self {
            method,
            url: url.into(),
            headers: Vec::new(),
            body: Vec::new(),
            timeout: DEFAULT_TIMEOUT,
            idle_timeout: DEFAULT_IDLE_TIMEOUT,
            max_bytes: DEFAULT_MAX_BYTES,
        }
    }

    /// Creates a GET request.
    pub fn get(url: impl Into<String>) -> Self {
        Self::new(Method::Get, url)
    }

    /// Creates a POST request.
    pub fn post(url: impl Into<String>) -> Self {
        Self::new(Method::Post, url)
    }

    /// Creates a DELETE request.
    pub fn delete(url: impl Into<String>) -> Self {
        Self::new(Method::Delete, url)
    }

    /// Adds or replaces a header.
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        let name = name.into();
        let value = value.into();
        if let Some((_, existing)) = self
            .headers
            .iter_mut()
            .find(|(key, _)| key.eq_ignore_ascii_case(&name))
        {
            *existing = value;
        } else {
            self.headers.push((name, value));
        }
        self
    }

    /// Sets the request body.
    pub fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self
    }

    /// Sets the response-header timeout and the total timeout of send.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Sets the maximum time a stream waits for the next chunk.
    pub fn idle_timeout(mut self, idle_timeout: Duration) -> Self {
        self.idle_timeout = idle_timeout;
        self
    }

    /// Sets the maximum accepted response size.
    pub fn max_bytes(mut self, max_bytes: u64) -> Self {
        self.max_bytes = max_bytes;
        self
    }
}

impl fmt::Debug for Request {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Request")
            .field("method", &self.method)
            .field("url", &self.url)
            .field("headers", &RedactedHeaders(&self.headers))
            .field("body_len", &self.body.len())
            .field("timeout", &self.timeout)
            .field("idle_timeout", &self.idle_timeout)
            .field("max_bytes", &self.max_bytes)
            .finish()
    }
}

struct RedactedHeaders<'a>(&'a [(String, String)]);

impl fmt::Debug for RedactedHeaders<'_> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut map = formatter.debug_map();
        for (name, value) in self.0 {
            if is_sensitive(name) {
                map.entry(name, &"<redacted>");
            } else {
                map.entry(name, value);
            }
        }
        map.finish()
    }
}

fn is_sensitive(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "authorization" | "proxy-authorization" | "cookie" | "set-cookie"
    )
}

/// A successful HTTP response.
#[derive(Clone, PartialEq, Eq)]
pub struct Response {
    status: u16,
    url: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Response {
    /// Returns the HTTP status code.
    pub fn status(&self) -> u16 {
        self.status
    }

    /// Returns the final URL after redirects.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Returns the first value of a response header, case-insensitively.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// Returns the response body.
    pub fn body(&self) -> &[u8] {
        &self.body
    }
}

impl fmt::Debug for Response {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("Response")
            .field("status", &self.status)
            .field("url", &self.url)
            .field("headers", &RedactedHeaders(&self.headers))
            .field("body_len", &self.body.len())
            .finish()
    }
}

/// Progress of a streamed response.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DownloadProgress {
    /// Bytes received so far.
    pub received: u64,
    /// Total size announced by the server, when known.
    pub total: Option<u64>,
}

/// Receives chunks of a streamed response.
pub type ChunkSink<'a> = dyn FnMut(DownloadProgress, &[u8]) -> Result<(), RequestError> + Send + 'a;

/// The client shared by all network flows.
#[derive(Clone)]
pub struct HttpClient {
    inner: reqwest::Client,
    permission: NetworkPermission,
    base: Option<Url>,
    runtime: Option<Handle>,
}

impl HttpClient {
    /// Creates the HTTP client bound to a network permission.
    pub fn new(permission: NetworkPermission) -> Result<Self, RequestError> {
        Self::build(permission, None)
    }

    fn build(permission: NetworkPermission, base: Option<Url>) -> Result<Self, RequestError> {
        install_crypto_provider();
        let mut builder = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .user_agent(USER_AGENT)
            .connect_timeout(CONNECT_TIMEOUT);
        if base.is_some() {
            // The loopback test server must be reached directly.
            builder = builder.no_proxy();
        }
        let inner = builder.build().map_err(|_| RequestError::Malformed)?;
        Ok(Self {
            inner,
            permission,
            base,
            runtime: None,
        })
    }

    #[cfg(test)]
    pub(crate) fn with_base_url(
        permission: NetworkPermission,
        base: &str,
    ) -> Result<Self, RequestError> {
        let base = Url::parse(base).map_err(|_| RequestError::Malformed)?;
        verify_url::check_base(&base)?;
        Self::build(permission, Some(base))
    }

    /// Runs every request on `runtime`, for callers that wait outside of it.
    pub fn on_runtime(mut self, runtime: Handle) -> Self {
        self.runtime = Some(runtime);
        self
    }

    /// Sends a request and returns its bounded body within the total timeout.
    pub async fn send(&self, request: Request, cancel: &Cancel) -> Result<Response, RequestError> {
        let Some(runtime) = &self.runtime else {
            return self.send_here(request, cancel).await;
        };
        let (client, cancel) = (self.clone(), cancel.clone());
        let sent = runtime.spawn(async move { client.send_here(request, &cancel).await });
        // The task is only lost when the program ends.
        sent.await.unwrap_or(Err(RequestError::Cancelled))
    }

    async fn send_here(&self, request: Request, cancel: &Cancel) -> Result<Response, RequestError> {
        let timeout = request.timeout;
        match tokio::time::timeout(timeout, read_response::send(self, &request, cancel)).await {
            Ok(result) => result,
            Err(_) => Err(RequestError::TimedOut),
        }
    }

    /// Sends a request and forwards chunks of its body with progress.
    pub async fn stream(
        &self,
        request: Request,
        cancel: &Cancel,
        on_chunk: &mut ChunkSink<'_>,
    ) -> Result<(), RequestError> {
        let stream = read_response::stream(self, &request, cancel, on_chunk);
        run_inside(self.runtime.as_ref(), stream).await
    }
}

#[allow(
    deprecated,
    reason = "the ring provider avoids a C toolchain build dependency"
)]
fn install_crypto_provider() {
    // A process-wide provider may already be installed.
    let _installed = rustls::crypto::ring::default_provider().install_default();
}

impl fmt::Debug for HttpClient {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("HttpClient")
            .field("allowed", &self.permission.enabled())
            .field("has_base", &self.base.is_some())
            .finish_non_exhaustive()
    }
}
