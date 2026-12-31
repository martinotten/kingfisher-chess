//! Local HTTP server and contract tests for the HTTP client.

#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_types,
    clippy::excessive_nesting,
    reason = "tests run a local Tokio server and runtime; production runtimes belong to desktop"
)]

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use kingfisher_app::allow_network::NetworkPermission;
use kingfisher_app::run_jobs::Cancel;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::JoinHandle;

use super::{DownloadProgress, HttpClient, Request, RequestError, USER_AGENT};

type Handler = dyn Fn(&RecordedRequest, usize) -> Reply + Send + Sync;

/// A canned response from the local test server.
pub(crate) struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    chunks: Vec<Vec<u8>>,
    gap: Option<Duration>,
    hang: bool,
}

impl Reply {
    /// Returns a 200 response with the given body.
    pub(crate) fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: 200,
            headers: Vec::new(),
            body: body.into(),
            chunks: Vec::new(),
            gap: None,
            hang: false,
        }
    }

    /// Returns a response with the given status and an empty body.
    pub(crate) fn status(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
            chunks: Vec::new(),
            gap: None,
            hang: false,
        }
    }

    /// Adds a response header.
    pub(crate) fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_owned(), value.to_owned()));
        self
    }

    /// Sets the response body.
    pub(crate) fn body(mut self, body: impl Into<Vec<u8>>) -> Self {
        self.body = body.into();
        self
    }

    /// Streams chunks separated by `gap` seconds instead of one body write.
    pub(crate) fn chunks(chunks: Vec<Vec<u8>>, gap: Duration) -> Self {
        Self {
            status: 200,
            headers: Vec::new(),
            body: Vec::new(),
            chunks,
            gap: Some(gap),
            hang: false,
        }
    }

    /// Accepts the request and never answers.
    pub(crate) fn hang() -> Self {
        Self {
            status: 200,
            headers: Vec::new(),
            body: Vec::new(),
            chunks: Vec::new(),
            gap: None,
            hang: true,
        }
    }
}

/// A request recorded by the local test server.
#[derive(Clone, Debug)]
pub(crate) struct RecordedRequest {
    /// HTTP method.
    pub(crate) method: String,
    /// Request target including its query.
    pub(crate) path: String,
    /// Lower-case header names mapped to their values.
    pub(crate) headers: BTreeMap<String, String>,
    /// Request body bytes.
    pub(crate) body: Vec<u8>,
}

impl RecordedRequest {
    /// Returns a header value by case-insensitive name.
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .get(&name.to_ascii_lowercase())
            .map(String::as_str)
    }

    /// Returns the body as text.
    pub(crate) fn body_text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// A local HTTP server bound to a random loopback port.
pub(crate) struct TestServer {
    addr: SocketAddr,
    connections: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    count: watch::Sender<usize>,
    task: JoinHandle<()>,
}

impl TestServer {
    /// Starts a server with a handler deciding the reply for each request.
    pub(crate) async fn start<F>(handler: F) -> Self
    where
        F: Fn(&RecordedRequest, usize) -> Reply + Send + Sync + 'static,
    {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let connections = Arc::new(AtomicUsize::new(0));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let (count, _) = watch::channel(0usize);
        let handler: Arc<Handler> = Arc::new(handler);
        let task = spawn_accept_loop(
            listener,
            ServerState {
                handler,
                connections: Arc::clone(&connections),
                requests: Arc::clone(&requests),
                count: count.clone(),
            },
        );
        Self {
            addr,
            connections,
            requests,
            count,
            task,
        }
    }

    /// Returns the base URL of the server.
    pub(crate) fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    /// Returns how many TCP connections were accepted.
    pub(crate) fn connections(&self) -> usize {
        self.connections.load(Ordering::SeqCst)
    }

    /// Returns a copy of all recorded requests.
    pub(crate) fn requests(&self) -> Vec<RecordedRequest> {
        self.requests.lock().expect("requests").clone()
    }

    /// Waits until at least `count` requests have been recorded.
    pub(crate) async fn wait_for_requests(&self, count: usize) {
        let wait = async {
            let mut receiver = self.count.subscribe();
            while *receiver.borrow_and_update() < count {
                if receiver.changed().await.is_err() {
                    return;
                }
            }
        };
        if tokio::time::timeout(Duration::from_secs(2), wait)
            .await
            .is_err()
        {
            panic!("timed out waiting for {count} requests");
        }
    }

    /// Returns a client pointing at this server with the given permission.
    pub(crate) fn client(&self, permission: NetworkPermission) -> HttpClient {
        HttpClient::with_base_url(permission, &self.base_url()).expect("client")
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct ServerState {
    handler: Arc<Handler>,
    connections: Arc<AtomicUsize>,
    requests: Arc<Mutex<Vec<RecordedRequest>>>,
    count: watch::Sender<usize>,
}

fn spawn_accept_loop(listener: TcpListener, state: ServerState) -> JoinHandle<()> {
    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            state.connections.fetch_add(1, Ordering::SeqCst);
            let state = ServerState {
                handler: Arc::clone(&state.handler),
                connections: Arc::clone(&state.connections),
                requests: Arc::clone(&state.requests),
                count: state.count.clone(),
            };
            tokio::spawn(handle_connection(stream, state));
        }
    })
}

async fn handle_connection(mut stream: TcpStream, state: ServerState) {
    let Some(raw) = read_request(&mut stream).await else {
        return;
    };
    let request = parse_request(&raw);
    let index = state.requests.lock().expect("requests").len();
    let reply = (state.handler)(&request, index);
    {
        let mut requests = state.requests.lock().expect("requests");
        requests.push(request);
        state.count.send_replace(requests.len());
    }
    if reply.hang {
        wait_for_close(&mut stream).await;
        return;
    }
    write_reply(&mut stream, reply).await;
}

async fn read_request(stream: &mut TcpStream) -> Option<Vec<u8>> {
    let mut raw = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 {
            return None;
        }
        raw.extend_from_slice(&chunk[..read]);
        if let Some(end) = header_end(&raw) {
            let length = content_length(&raw[..end]);
            if raw.len() >= end + 4 + length {
                return Some(raw);
            }
        }
    }
}

fn header_end(raw: &[u8]) -> Option<usize> {
    raw.windows(4).position(|window| window == b"\r\n\r\n")
}

fn content_length(head: &[u8]) -> usize {
    let text = String::from_utf8_lossy(head);
    text.lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            (name.eq_ignore_ascii_case("content-length"))
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0)
}

fn parse_request(raw: &[u8]) -> RecordedRequest {
    let Some(end) = header_end(raw) else {
        return empty_request();
    };
    let head = String::from_utf8_lossy(&raw[..end]);
    let mut lines = head.lines();
    let mut request_line = lines.next().unwrap_or_default().split_whitespace();
    let method = request_line.next().unwrap_or_default().to_owned();
    let path = request_line.next().unwrap_or_default().to_owned();
    let mut headers = BTreeMap::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            headers.insert(name.trim().to_ascii_lowercase(), value.trim().to_owned());
        }
    }
    RecordedRequest {
        method,
        path,
        headers,
        body: raw[end + 4..].to_vec(),
    }
}

fn empty_request() -> RecordedRequest {
    RecordedRequest {
        method: String::new(),
        path: String::new(),
        headers: BTreeMap::new(),
        body: Vec::new(),
    }
}

async fn wait_for_close(stream: &mut TcpStream) {
    let mut byte = [0u8; 1];
    while let Ok(read) = stream.read(&mut byte).await {
        if read == 0 {
            break;
        }
    }
}

async fn write_chunks(
    stream: &mut TcpStream,
    chunks: &[Vec<u8>],
    gap: Option<Duration>,
) -> Result<(), std::io::Error> {
    for (index, chunk) in chunks.iter().enumerate() {
        stream.write_all(chunk).await?;
        stream.flush().await?;
        if index + 1 < chunks.len()
            && let Some(gap) = gap
        {
            tokio::time::sleep(gap).await;
        }
    }
    Ok(())
}

async fn write_reply(stream: &mut TcpStream, reply: Reply) {
    let reason = if reply.status < 300 { "OK" } else { "Status" };
    let body_len = if reply.chunks.is_empty() {
        reply.body.len()
    } else {
        reply.chunks.iter().map(Vec::len).sum::<usize>()
    };
    let mut head = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Length: {body_len}\r\nConnection: close\r\n",
        reply.status
    );
    for (name, value) in &reply.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let _ = async {
        stream.write_all(head.as_bytes()).await.ok()?;
        if reply.chunks.is_empty() {
            stream.write_all(&reply.body).await.ok()?;
        } else {
            write_chunks(stream, &reply.chunks, reply.gap).await.ok()?;
        }
        stream.shutdown().await.ok()
    }
    .await;
}

fn request(url: &str) -> Request {
    Request::get(url)
}

async fn send_timed(
    client: &HttpClient,
    request: Request,
    cancel: &Cancel,
) -> Result<super::Response, RequestError> {
    match tokio::time::timeout(Duration::from_secs(2), client.send(request, cancel)).await {
        Ok(result) => result,
        Err(_) => panic!("send timed out"),
    }
}

async fn await_task<T>(task: tokio::task::JoinHandle<T>) -> T {
    tokio::time::timeout(Duration::from_secs(2), task)
        .await
        .expect("task timed out")
        .expect("task panicked")
}

async fn stream_without_chunks(client: HttpClient) -> Result<(), RequestError> {
    let mut ignore = |_: DownloadProgress, _: &[u8]| Ok(());
    client
        .stream(
            request("https://example.test/a"),
            &Cancel::new(),
            &mut ignore,
        )
        .await
}

async fn stream_with_cancel(client: HttpClient, cancel: Cancel) -> Result<(), RequestError> {
    let mut ignore = |_: DownloadProgress, _: &[u8]| Ok(());
    client
        .stream(request("https://example.test/a"), &cancel, &mut ignore)
        .await
}

async fn denied_client(server: &TestServer) -> HttpClient {
    server.client(NetworkPermission::new(false))
}

#[tokio::test]
async fn permission_off_returns_not_allowed_without_connecting() {
    let server = TestServer::start(|_, _| Reply::ok("x")).await;
    let client = denied_client(&server).await;
    let error = send_timed(&client, request("https://example.test/a"), &Cancel::new())
        .await
        .unwrap_err();
    assert_eq!(error, RequestError::NotAllowed);
    assert_eq!(server.connections(), 0);
}

#[tokio::test]
async fn get_sends_headers_and_returns_response() {
    let server = TestServer::start(|_, _| Reply::ok("hello").header("X-Reply", "yes")).await;
    let client = server.client(NetworkPermission::default());
    let response = client
        .send(
            Request::get("https://example.test/path?q=1")
                .header("Accept", "text/plain")
                .header("accept", "application/json"),
            &Cancel::new(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.body(), b"hello");
    assert_eq!(response.header("x-reply"), Some("yes"));
    assert_eq!(response.url(), format!("{}/path?q=1", server.base_url()));
    let recorded = &server.requests()[0];
    assert_eq!(recorded.method, "GET");
    assert_eq!(recorded.path, "/path?q=1");
    assert_eq!(recorded.header("accept"), Some("application/json"));
    assert_eq!(recorded.header("user-agent"), Some(USER_AGENT));
    assert_eq!(response.header("missing"), None);
}

#[tokio::test]
async fn post_and_delete_send_body_and_method() {
    let server = TestServer::start(|_, _| Reply::ok("ok")).await;
    let client = server.client(NetworkPermission::default());
    let cancel = Cancel::new();
    client
        .send(
            Request::post("https://example.test/form")
                .body("a=1")
                .header("Content-Type", "application/x-www-form-urlencoded"),
            &cancel,
        )
        .await
        .unwrap();
    client
        .send(Request::delete("https://example.test/item"), &cancel)
        .await
        .unwrap();
    let requests = server.requests();
    assert_eq!(requests[0].method, "POST");
    assert_eq!(requests[0].body_text(), "a=1");
    assert_eq!(
        requests[0].header("content-type"),
        Some("application/x-www-form-urlencoded")
    );
    assert_eq!(requests[1].method, "DELETE");
    assert_eq!(requests[1].path, "/item");
}

#[tokio::test]
async fn cancelling_before_send_returns_cancelled_without_connecting() {
    let server = TestServer::start(|_, _| Reply::ok("x")).await;
    let client = server.client(NetworkPermission::default());
    let cancel = Cancel::new();
    cancel.cancel();
    let error = client
        .send(request("https://example.test/a"), &cancel)
        .await
        .unwrap_err();
    assert_eq!(error, RequestError::Cancelled);
    assert_eq!(server.connections(), 0);
}

#[tokio::test]
async fn cancelling_in_flight_aborts_the_request() {
    let server = TestServer::start(|_, _| Reply::hang()).await;
    let client = server.client(NetworkPermission::default());
    let cancel = Cancel::new();
    let task = tokio::spawn({
        let client = client.clone();
        let cancel = cancel.clone();
        async move {
            client
                .send(request("https://example.test/slow"), &cancel)
                .await
        }
    });
    server.wait_for_requests(1).await;
    cancel.cancel();
    assert_eq!(await_task(task).await, Err(RequestError::Cancelled));
}

#[tokio::test]
async fn withdrawing_permission_in_flight_aborts_the_request() {
    let server = TestServer::start(|_, _| Reply::hang()).await;
    let permission = NetworkPermission::default();
    let client = server.client(permission.clone());
    let task = tokio::spawn({
        let client = client.clone();
        async move {
            client
                .send(request("https://example.test/slow"), &Cancel::new())
                .await
        }
    });
    server.wait_for_requests(1).await;
    permission.set(false);
    assert_eq!(await_task(task).await, Err(RequestError::NotAllowed));
}

#[tokio::test]
async fn request_timeout_reports_timed_out() {
    let server = TestServer::start(|_, _| Reply::hang()).await;
    let client = server.client(NetworkPermission::default());
    let request = request("https://example.test/slow").timeout(Duration::from_millis(30));
    let error = client.send(request, &Cancel::new()).await.unwrap_err();
    assert_eq!(error, RequestError::TimedOut);
}

#[tokio::test]
async fn connection_refused_reports_offline() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    drop(listener);
    let client =
        HttpClient::with_base_url(NetworkPermission::default(), &format!("http://{addr}")).unwrap();
    let error = send_timed(&client, request("https://example.test/a"), &Cancel::new())
        .await
        .unwrap_err();
    assert_eq!(error, RequestError::Offline);
}

#[tokio::test]
async fn non_https_urls_and_bad_headers_are_malformed() {
    let client = HttpClient::new(NetworkPermission::default()).unwrap();
    assert_eq!(
        send_timed(&client, request("http://example.test/a"), &Cancel::new()).await,
        Err(RequestError::Malformed)
    );
    let server = TestServer::start(|_, _| Reply::ok("x")).await;
    let client = server.client(NetworkPermission::default());
    let bad_name = Request::get("https://example.test/a").header("bad name", "x");
    assert_eq!(
        client.send(bad_name, &Cancel::new()).await,
        Err(RequestError::Malformed)
    );
    let bad_value = Request::get("https://example.test/a").header("x", "bad\nvalue");
    assert_eq!(
        client.send(bad_value, &Cancel::new()).await,
        Err(RequestError::Malformed)
    );
    assert_eq!(server.connections(), 0);
}

#[tokio::test]
async fn invalid_test_base_urls_are_rejected() {
    let permission = NetworkPermission::default();
    for base in ["not a url", "http://example.test", "http://127.0.0.1"] {
        assert_eq!(
            HttpClient::with_base_url(permission.clone(), base).unwrap_err(),
            RequestError::Malformed,
            "{base}"
        );
    }
    assert!(HttpClient::with_base_url(permission, "https://example.test").is_ok());
}

#[tokio::test]
async fn get_retries_rate_limit_when_retry_after_is_present() {
    let server = TestServer::start(|_, index| {
        if index == 0 {
            Reply::status(429).header("Retry-After", "0")
        } else {
            Reply::ok("done")
        }
    })
    .await;
    let client = server.client(NetworkPermission::default());
    let response = send_timed(&client, request("https://example.test/a"), &Cancel::new())
        .await
        .unwrap();
    assert_eq!(response.body(), b"done");
    assert_eq!(server.requests().len(), 2);
}

#[tokio::test]
async fn rate_limit_without_header_or_after_attempts_is_reported() {
    let server = TestServer::start(|_, _| Reply::status(429).header("Retry-After", "0")).await;
    let client = server.client(NetworkPermission::default());
    let error = send_timed(&client, request("https://example.test/a"), &Cancel::new())
        .await
        .unwrap_err();
    assert_eq!(
        error,
        RequestError::RateLimited {
            retry_after: Some(Duration::ZERO)
        }
    );
    assert_eq!(server.requests().len(), 3);
    let server = TestServer::start(|_, _| Reply::status(429)).await;
    let client = server.client(NetworkPermission::default());
    let error = send_timed(&client, request("https://example.test/a"), &Cancel::new())
        .await
        .unwrap_err();
    assert_eq!(error, RequestError::RateLimited { retry_after: None });
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn non_get_requests_are_never_retried() {
    let server = TestServer::start(|_, _| Reply::status(429).header("Retry-After", "0")).await;
    let client = server.client(NetworkPermission::default());
    let error = send_timed(
        &client,
        Request::post("https://example.test/a").body("x"),
        &Cancel::new(),
    )
    .await
    .unwrap_err();
    assert_eq!(
        error,
        RequestError::RateLimited {
            retry_after: Some(Duration::ZERO)
        }
    );
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn a_retry_waits_as_long_as_asked_even_when_access_is_allowed_again() {
    let server = TestServer::start(|_, index| match index {
        0 => Reply::status(429).header("Retry-After", "1"),
        _ => Reply::ok("done"),
    })
    .await;
    let permission = NetworkPermission::default();
    let client = server.client(permission.clone());
    let begin = std::time::Instant::now();
    let task = tokio::spawn(async move {
        let asked = request("https://example.test/a");
        client.send(asked, &Cancel::new()).await
    });
    server.wait_for_requests(1).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    permission.set(true);
    assert_eq!(await_task(task).await.unwrap().body(), b"done");
    assert!(begin.elapsed() >= Duration::from_secs(1));
}

#[tokio::test]
async fn retry_wait_is_cancelled_and_permission_checked() {
    let server = TestServer::start(|_, _| Reply::status(429).header("Retry-After", "5")).await;
    let permission = NetworkPermission::default();
    let client = server.client(permission.clone());
    let cancel = Cancel::new();
    let task = tokio::spawn({
        let client = client.clone();
        let cancel = cancel.clone();
        async move {
            client
                .send(request("https://example.test/a"), &cancel)
                .await
        }
    });
    server.wait_for_requests(1).await;
    cancel.cancel();
    assert_eq!(await_task(task).await, Err(RequestError::Cancelled));

    let task = tokio::spawn({
        let client = client.clone();
        async move {
            client
                .send(request("https://example.test/a"), &Cancel::new())
                .await
        }
    });
    server.wait_for_requests(2).await;
    permission.set(false);
    assert_eq!(await_task(task).await, Err(RequestError::NotAllowed));
}

#[tokio::test]
async fn other_error_statuses_are_reported_without_body() {
    let server = TestServer::start(|_, _| Reply::status(418).body("teapot")).await;
    let client = server.client(NetworkPermission::default());
    let error = send_timed(&client, request("https://example.test/a"), &Cancel::new())
        .await
        .unwrap_err();
    assert_eq!(error, RequestError::Status(418));
}

#[tokio::test]
async fn content_length_over_limit_is_too_large() {
    let server = TestServer::start(|_, _| Reply::ok("12345")).await;
    let client = server.client(NetworkPermission::default());
    let error = client
        .send(
            Request::get("https://example.test/a").max_bytes(4),
            &Cancel::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(error, RequestError::TooLarge);
    let ok = client
        .send(
            Request::get("https://example.test/a").max_bytes(5),
            &Cancel::new(),
        )
        .await
        .unwrap();
    assert_eq!(ok.body(), b"12345");
}

#[tokio::test]
async fn redirects_follow_relative_locations_and_change_post_to_get() {
    let server = TestServer::start(|request, _| match request.path.as_str() {
        "/start" => Reply::status(302).header("Location", "/next"),
        "/method" => Reply::status(303).header("Location", "/next"),
        _ => Reply::ok("landed"),
    })
    .await;
    let client = server.client(NetworkPermission::default());
    let response = client
        .send(request("https://example.test/start"), &Cancel::new())
        .await
        .unwrap();
    assert_eq!(response.body(), b"landed");
    client
        .send(
            Request::post("https://example.test/method").body("payload"),
            &Cancel::new(),
        )
        .await
        .unwrap();
    let requests = server.requests();
    assert_eq!(requests[1].method, "GET");
    assert_eq!(requests[1].path, "/next");
    assert!(requests[1].body.is_empty());
    assert_eq!(requests[3].method, "GET");
    assert!(requests[3].body.is_empty());
}

#[tokio::test]
async fn a_moved_address_turns_only_a_post_into_a_get() {
    let server = TestServer::start(|request, _| match request.path.as_str() {
        "/moved" => Reply::status(301).header("Location", "/next"),
        _ => Reply::ok("ok"),
    })
    .await;
    let client = server.client(NetworkPermission::default());
    let address = "https://example.test/moved";
    for (sent, followed) in [
        (Request::post(address), "GET"),
        (Request::delete(address), "DELETE"),
    ] {
        client.send(sent, &Cancel::new()).await.unwrap();
        let requests = server.requests();
        assert_eq!(requests.last().unwrap().method, followed);
    }
}

#[tokio::test]
async fn redirects_preserve_method_for_temporary_redirects() {
    let server = TestServer::start(|request, _| match request.path.as_str() {
        "/start" => Reply::status(307).header("Location", "/next"),
        _ => Reply::ok("ok"),
    })
    .await;
    let client = server.client(NetworkPermission::default());
    client
        .send(
            Request::post("https://example.test/start").body("payload"),
            &Cancel::new(),
        )
        .await
        .unwrap();
    let requests = server.requests();
    assert_eq!(requests[1].method, "POST");
    assert_eq!(requests[1].body_text(), "payload");
}

#[tokio::test]
async fn redirect_without_location_is_a_status_error() {
    let server = TestServer::start(|_, _| Reply::status(302)).await;
    let client = server.client(NetworkPermission::default());
    let error = send_timed(&client, request("https://example.test/a"), &Cancel::new())
        .await
        .unwrap_err();
    assert_eq!(error, RequestError::Status(302));
}

#[tokio::test]
async fn redirect_loops_and_bad_locations_are_malformed() {
    let server = TestServer::start(|_, _| Reply::status(307).header("Location", "/loop")).await;
    let client = server.client(NetworkPermission::default());
    let error = send_timed(
        &client,
        request("https://example.test/loop"),
        &Cancel::new(),
    )
    .await
    .unwrap_err();
    assert_eq!(error, RequestError::Malformed);
    assert_eq!(server.requests().len(), 11);
    let server =
        TestServer::start(|_, _| Reply::status(307).header("Location", "http://[::1")).await;
    let client = server.client(NetworkPermission::default());
    assert_eq!(
        send_timed(&client, request("https://example.test/a"), &Cancel::new()).await,
        Err(RequestError::Malformed)
    );
    let server =
        TestServer::start(|_, _| Reply::status(307).header("Location", "http://other.test")).await;
    let client = server.client(NetworkPermission::default());
    assert_eq!(
        send_timed(&client, request("https://example.test/a"), &Cancel::new()).await,
        Err(RequestError::Malformed)
    );
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn stream_reports_chunks_progress_and_total() {
    let server = TestServer::start(|_, _| Reply::ok("abcdef")).await;
    let client = server.client(NetworkPermission::default());
    let mut chunks = Vec::new();
    let mut progress = Vec::new();
    client
        .stream(
            request("https://example.test/a"),
            &Cancel::new(),
            &mut |state, chunk| {
                progress.push(state);
                chunks.push(chunk.to_vec());
                Ok(())
            },
        )
        .await
        .unwrap();
    assert_eq!(chunks.concat(), b"abcdef");
    assert!(
        progress
            .windows(2)
            .all(|pair| pair[1].received >= pair[0].received)
    );
    assert_eq!(progress.last().unwrap().received, 6);
    assert_eq!(progress.last().unwrap().total, Some(6));
    assert_eq!(
        progress.last().unwrap(),
        &DownloadProgress {
            received: 6,
            total: Some(6)
        }
    );
}

#[tokio::test]
async fn stream_enforces_bound_and_propagates_callback_errors() {
    let server = TestServer::start(|_, _| Reply::ok("abcdef")).await;
    let client = server.client(NetworkPermission::default());
    let error = client
        .stream(
            Request::get("https://example.test/a").max_bytes(5),
            &Cancel::new(),
            &mut |_, _| Ok(()),
        )
        .await
        .unwrap_err();
    assert_eq!(error, RequestError::TooLarge);

    let server = TestServer::start(|_, _| Reply::ok("abcdef")).await;
    let client = server.client(NetworkPermission::default());
    let error = client
        .stream(
            request("https://example.test/a"),
            &Cancel::new(),
            &mut |_, _| Err(RequestError::Cancelled),
        )
        .await
        .unwrap_err();
    assert_eq!(error, RequestError::Cancelled);
}

#[tokio::test]
async fn stream_can_be_cancelled_or_denied_while_reading() {
    let server = TestServer::start(|_, _| Reply::hang()).await;
    let client = server.client(NetworkPermission::default());
    let cancel = Cancel::new();
    let task = tokio::spawn(stream_with_cancel(client.clone(), cancel.clone()));
    server.wait_for_requests(1).await;
    cancel.cancel();
    assert_eq!(await_task(task).await, Err(RequestError::Cancelled));

    let permission = NetworkPermission::default();
    let client = server.client(permission.clone());
    let task = tokio::spawn(stream_without_chunks(client.clone()));
    server.wait_for_requests(2).await;
    permission.set(false);
    assert_eq!(await_task(task).await, Err(RequestError::NotAllowed));

    let error = server
        .client(NetworkPermission::new(false))
        .stream(
            request("https://example.test/a"),
            &Cancel::new(),
            &mut |_, _| Ok(()),
        )
        .await
        .unwrap_err();
    assert_eq!(error, RequestError::NotAllowed);
}

#[tokio::test]
async fn debug_output_redacts_credentials_and_body() {
    let request = Request::post("https://example.test/a")
        .header("Authorization", "Bearer secret-token")
        .header("X-Test", "visible")
        .header("Cookie", "session=abc")
        .body("secret-body");
    let debug = format!("{request:?}");
    assert!(!debug.contains("secret-token"));
    assert!(!debug.contains("secret-body"));
    assert!(debug.contains("<redacted>"));
    assert!(debug.contains("visible"));
    let response = super::Response {
        status: 200,
        url: "https://example.test".to_owned(),
        headers: vec![("authorization".to_owned(), "secret".to_owned())],
        body: b"secret-body".to_vec(),
    };
    let debug = format!("{response:?}");
    assert!(!debug.contains("secret"));
    assert!(debug.contains("body_len: 11"));
    let server = TestServer::start(|_, _| Reply::ok("x")).await;
    let client = server.client(NetworkPermission::default());
    let debug = format!("{client:?}");
    assert!(debug.contains("HttpClient"));
    assert!(debug.contains("allowed: true"));
}

#[tokio::test]
async fn server_ignores_connections_without_a_request() {
    let server = TestServer::start(|_, _| Reply::ok("x")).await;
    let addr = server.addr;
    let mut stream = TcpStream::connect(addr).await.unwrap();
    stream.shutdown().await.unwrap();
    drop(stream);
    let client = server.client(NetworkPermission::default());
    client
        .send(request("https://example.test/a"), &Cancel::new())
        .await
        .unwrap();
    assert_eq!(server.connections(), 2);
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn redirects_drop_sensitive_headers_across_origins_but_keep_them_same_origin() {
    let server = TestServer::start(|request, _| match request.path.as_str() {
        "/start" => Reply::status(302).header("Location", "https://other.test/next"),
        "/same" => Reply::status(302).header("Location", "/next"),
        _ => Reply::ok("landed"),
    })
    .await;
    let client = server.client(NetworkPermission::default());
    let request_with_secrets = |path: &str| {
        Request::get(format!("https://example.test{path}"))
            .header("Authorization", "Bearer secret")
            .header("Cookie", "session=abc")
            .header("X-Test", "visible")
    };
    client
        .send(request_with_secrets("/start"), &Cancel::new())
        .await
        .unwrap();
    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].header("authorization"), Some("Bearer secret"));
    assert_eq!(requests[0].header("cookie"), Some("session=abc"));
    assert_eq!(requests[1].header("authorization"), None);
    assert_eq!(requests[1].header("cookie"), None);
    assert_eq!(requests[1].header("x-test"), Some("visible"));

    let before = server.requests().len();
    client
        .send(request_with_secrets("/same"), &Cancel::new())
        .await
        .unwrap();
    let requests = server.requests();
    assert_eq!(requests.len(), before + 2);
    assert_eq!(
        requests[before + 1].header("authorization"),
        Some("Bearer secret")
    );
    assert_eq!(requests[before + 1].header("cookie"), Some("session=abc"));
}

#[tokio::test]
async fn cross_origin_post_and_delete_redirects_are_refused() {
    let server =
        TestServer::start(|_, _| Reply::status(307).header("Location", "https://other.test/next"))
            .await;
    let client = server.client(NetworkPermission::default());
    for request in [
        Request::post("https://example.test/start")
            .header("Authorization", "Bearer secret")
            .body("payload"),
        Request::delete("https://example.test/start").header("Authorization", "Bearer secret"),
    ] {
        assert_eq!(
            client.send(request, &Cancel::new()).await,
            Err(RequestError::Malformed)
        );
    }
    assert_eq!(server.requests().len(), 2);
    assert!(
        server
            .requests()
            .iter()
            .all(|request| request.path == "/start")
    );
}

#[tokio::test(start_paused = true)]
async fn streams_use_an_idle_timeout_instead_of_a_total_timeout() {
    let server = TestServer::start(|_, _| {
        Reply::chunks(
            vec![b"aa".to_vec(), b"bb".to_vec(), b"cc".to_vec()],
            Duration::from_millis(20),
        )
    })
    .await;
    let client = server.client(NetworkPermission::default());
    let mut received = Vec::new();
    client
        .stream(
            Request::get("https://example.test/chunks")
                .timeout(Duration::from_millis(10))
                .idle_timeout(Duration::from_millis(30)),
            &Cancel::new(),
            &mut |_, chunk| {
                received.extend_from_slice(chunk);
                Ok(())
            },
        )
        .await
        .unwrap();
    assert_eq!(received, b"aabbcc");

    let server = TestServer::start(|_, _| Reply::ok("body")).await;
    let client = server.client(NetworkPermission::default());
    let error = client
        .stream(
            Request::get("https://example.test/chunks").idle_timeout(Duration::ZERO),
            &Cancel::new(),
            &mut |_, _| Ok(()),
        )
        .await
        .unwrap_err();
    assert_eq!(error, RequestError::TimedOut);
}

#[tokio::test(start_paused = true)]
async fn send_uses_a_total_timeout_across_dripping_chunks() {
    let server = TestServer::start(|_, _| {
        Reply::chunks(
            vec![b"aa".to_vec(), b"bb".to_vec(), b"cc".to_vec()],
            Duration::from_millis(30),
        )
    })
    .await;
    let client = server.client(NetworkPermission::default());
    let error = client
        .send(
            Request::get("https://example.test/chunks").timeout(Duration::from_millis(50)),
            &Cancel::new(),
        )
        .await
        .unwrap_err();
    assert_eq!(error, RequestError::TimedOut);
}

#[test]
fn a_caller_outside_the_runtime_gets_its_answer() {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let server = runtime.block_on(TestServer::start(|_, _| Reply::ok("hello")));
    let client = server
        .client(NetworkPermission::default())
        .on_runtime(runtime.handle().clone());
    // This runtime offers neither network nor time, like the executor of the window.
    let bare = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let cancel = Cancel::new();
    let response = bare.block_on(client.send(request("https://example.org/a"), &cancel));
    assert_eq!(response.unwrap().body(), b"hello");
    cancel.cancel();
    let refused = bare.block_on(client.send(request("https://example.org/a"), &cancel));
    assert_eq!(refused, Err(RequestError::Cancelled));
}
