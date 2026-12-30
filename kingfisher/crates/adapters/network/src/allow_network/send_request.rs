//! Opens a response, following redirects and retrying rate-limited GETs.

use std::future::Future;
use std::time::Duration;

use kingfisher_app::allow_network::PermissionWatch;
use kingfisher_app::run_jobs::Cancel;
use reqwest::StatusCode;
use reqwest::header::{HeaderName, HeaderValue, LOCATION, RETRY_AFTER};
use url::Url;

use super::{HttpClient, Method, Request, RequestError, is_sensitive, parse_retry, verify_url};

const MAX_REDIRECTS: u32 = 10;
const MAX_ATTEMPTS: u32 = 3;

struct Hop {
    logical: Url,
    url: Url,
    origin: verify_url::Origin,
    method: Method,
    with_body: bool,
    sensitive_headers: bool,
}

pub(super) async fn open_response(
    client: &HttpClient,
    request: &Request,
    cancel: &Cancel,
) -> Result<reqwest::Response, RequestError> {
    let prepared = verify_url::prepare_url(&request.url, client.base.as_ref())?;
    let mut state = Hop {
        logical: prepared.logical,
        url: prepared.target,
        origin: prepared.origin,
        method: request.method,
        with_body: request.method == Method::Post,
        sensitive_headers: true,
    };
    let mut redirects = 0u32;
    let mut attempts = 1u32;
    loop {
        ensure_allowed(client)?;
        let response = send_hop(client, request, &state, cancel).await?;
        if let Some(next) = follow_redirect(client, &state, &response)? {
            redirects += 1;
            if redirects > MAX_REDIRECTS {
                return Err(RequestError::Malformed);
            }
            state = next;
            continue;
        }
        if let Some(delay) = retry_delay(&response, state.method, attempts)? {
            wait_retry(client, cancel, delay).await?;
            attempts += 1;
            continue;
        }
        if response.status().is_success() {
            return Ok(response);
        }
        return Err(RequestError::Status(response.status().as_u16()));
    }
}

fn follow_redirect(
    client: &HttpClient,
    state: &Hop,
    response: &reqwest::Response,
) -> Result<Option<Hop>, RequestError> {
    let status = response.status();
    if !status.is_redirection() {
        return Ok(None);
    }
    let location = response
        .headers()
        .get(LOCATION)
        .and_then(|value| value.to_str().ok())
        .ok_or(RequestError::Status(status.as_u16()))?;
    let current = verify_url::PreparedUrl {
        logical: state.logical.clone(),
        target: state.url.clone(),
        origin: state.origin.clone(),
    };
    let next = verify_url::resolve_redirect(&current, location, client.base.as_ref())?;
    let same_origin = next.origin == state.origin;
    if !same_origin && state.method != Method::Get {
        return Err(RequestError::Malformed);
    }
    let switch_to_get = status == StatusCode::SEE_OTHER
        || (state.method == Method::Post && matches!(status.as_u16(), 301 | 302));
    let method = if switch_to_get {
        Method::Get
    } else {
        state.method
    };
    Ok(Some(Hop {
        logical: next.logical,
        url: next.target,
        origin: next.origin,
        method,
        with_body: !switch_to_get && state.with_body,
        sensitive_headers: state.sensitive_headers && same_origin,
    }))
}

fn retry_delay(
    response: &reqwest::Response,
    method: Method,
    attempts: u32,
) -> Result<Option<Duration>, RequestError> {
    if response.status() != StatusCode::TOO_MANY_REQUESTS {
        return Ok(None);
    }
    let retry_after = response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(parse_retry::parse_retry_after);
    if method == Method::Get
        && attempts < MAX_ATTEMPTS
        && let Some(delay) = retry_after
    {
        return Ok(Some(parse_retry::retry_wait(delay)));
    }
    Err(RequestError::RateLimited { retry_after })
}

async fn wait_retry(
    client: &HttpClient,
    cancel: &Cancel,
    delay: Duration,
) -> Result<(), RequestError> {
    ensure_allowed(client)?;
    let watch = client.permission.watch();
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(RequestError::Cancelled),
        _ = wait_disabled(watch) => Err(RequestError::NotAllowed),
        _ = tokio::time::sleep(delay) => Ok(()),
    }
}

async fn send_hop(
    client: &HttpClient,
    request: &Request,
    state: &Hop,
    cancel: &Cancel,
) -> Result<reqwest::Response, RequestError> {
    let method = match state.method {
        Method::Get => reqwest::Method::GET,
        Method::Post => reqwest::Method::POST,
        Method::Delete => reqwest::Method::DELETE,
    };
    let mut builder = client.inner.request(method, state.url.clone());
    for (name, value) in &request.headers {
        if !state.sensitive_headers && is_sensitive(name) {
            continue;
        }
        let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| RequestError::Malformed)?;
        let value = HeaderValue::from_str(value).map_err(|_| RequestError::Malformed)?;
        builder = builder.header(name, value);
    }
    if state.with_body {
        builder = builder.body(request.body.clone());
    }
    race(client, cancel, request.timeout, builder.send()).await
}

async fn race<F>(
    client: &HttpClient,
    cancel: &Cancel,
    timeout: Duration,
    future: F,
) -> Result<reqwest::Response, RequestError>
where
    F: Future<Output = Result<reqwest::Response, reqwest::Error>>,
{
    ensure_allowed(client)?;
    let watch = client.permission.watch();
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(RequestError::Cancelled),
        _ = wait_disabled(watch) => Err(RequestError::NotAllowed),
        result = tokio::time::timeout(timeout, future) => match result {
            Ok(result) => result.map_err(|error| map_reqwest_error(&error)),
            Err(_) => Err(RequestError::TimedOut),
        },
    }
}

pub(super) fn ensure_allowed(client: &HttpClient) -> Result<(), RequestError> {
    if client.permission.enabled() {
        Ok(())
    } else {
        Err(RequestError::NotAllowed)
    }
}

pub(super) async fn wait_disabled(mut watch: PermissionWatch) {
    while watch.enabled() && watch.changed().await {}
}

pub(super) fn map_reqwest_error(error: &reqwest::Error) -> RequestError {
    if error.is_timeout() {
        RequestError::TimedOut
    } else {
        RequestError::Offline
    }
}
