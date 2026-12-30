//! Reads a response body within its bound, either whole or as a stream.

use futures_util::Stream;
use futures_util::StreamExt;
use kingfisher_app::run_jobs::Cancel;
use reqwest::header::{CONTENT_LENGTH, HeaderMap};

use super::send_request;
use super::{ChunkSink, DownloadProgress, HttpClient, Request, RequestError, Response};

pub(super) async fn send(
    client: &HttpClient,
    request: &Request,
    cancel: &Cancel,
) -> Result<Response, RequestError> {
    let response = send_request::open_response(client, request, cancel).await?;
    let status = response.status().as_u16();
    let url = response.url().to_string();
    let headers = response_headers(response.headers());
    declared_length(response.headers(), request.max_bytes)?;
    let mut stream = Box::pin(response.bytes_stream());
    let mut body = Vec::new();
    let mut received = 0u64;
    while let Some(chunk) = next_chunk(client, cancel, None, &mut stream).await? {
        received = advance(received, chunk.len(), request.max_bytes)?;
        body.extend_from_slice(&chunk);
    }
    Ok(Response {
        status,
        url,
        headers,
        body,
    })
}

pub(super) async fn stream(
    client: &HttpClient,
    request: &Request,
    cancel: &Cancel,
    on_chunk: &mut ChunkSink<'_>,
) -> Result<(), RequestError> {
    let response = send_request::open_response(client, request, cancel).await?;
    let total = declared_length(response.headers(), request.max_bytes)?;
    let mut stream = Box::pin(response.bytes_stream());
    let mut received = 0u64;
    while let Some(chunk) =
        next_chunk(client, cancel, Some(request.idle_timeout), &mut stream).await?
    {
        received = advance(received, chunk.len(), request.max_bytes)?;
        on_chunk(DownloadProgress { received, total }, &chunk)?;
    }
    Ok(())
}

fn response_headers(headers: &HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_owned(),
                value.to_str().map(str::to_owned).unwrap_or_default(),
            )
        })
        .collect()
}

fn declared_length(headers: &HeaderMap, max_bytes: u64) -> Result<Option<u64>, RequestError> {
    let total = headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    if total.is_some_and(|total| total > max_bytes) {
        return Err(RequestError::TooLarge);
    }
    Ok(total)
}

fn advance(received: u64, len: usize, max_bytes: u64) -> Result<u64, RequestError> {
    let len = len as u64;
    received
        .checked_add(len)
        .filter(|total| *total <= max_bytes)
        .ok_or(RequestError::TooLarge)
}

async fn next_chunk<S, B>(
    client: &HttpClient,
    cancel: &Cancel,
    timeout: Option<std::time::Duration>,
    stream: &mut S,
) -> Result<Option<B>, RequestError>
where
    S: Stream<Item = Result<B, reqwest::Error>> + Unpin,
{
    send_request::ensure_allowed(client)?;
    let watch = client.permission.watch();
    let idle = async {
        match timeout {
            Some(timeout) => tokio::time::sleep(timeout).await,
            None => std::future::pending::<()>().await,
        }
    };
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(RequestError::Cancelled),
        _ = send_request::wait_disabled(watch) => Err(RequestError::NotAllowed),
        _ = idle => Err(RequestError::TimedOut),
        item = stream.next() => match item {
            None => Ok(None),
            Some(Ok(chunk)) => Ok(Some(chunk)),
            Some(Err(error)) => Err(send_request::map_reqwest_error(&error)),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advance_accepts_exact_limit_and_rejects_overflow() {
        assert_eq!(advance(3, 2, 5), Ok(5));
        assert_eq!(advance(5, 1, 5), Err(RequestError::TooLarge));
        assert_eq!(advance(u64::MAX, 1, u64::MAX), Err(RequestError::TooLarge));
    }

    #[test]
    fn declared_length_checks_content_length_header() {
        let mut headers = HeaderMap::new();
        assert_eq!(declared_length(&headers, 10), Ok(None));
        headers.insert(CONTENT_LENGTH, "11".parse().unwrap());
        assert_eq!(declared_length(&headers, 10), Err(RequestError::TooLarge));
        headers.insert(CONTENT_LENGTH, "10".parse().unwrap());
        assert_eq!(declared_length(&headers, 10), Ok(Some(10)));
        headers.insert(CONTENT_LENGTH, "not-a-number".parse().unwrap());
        assert_eq!(declared_length(&headers, 10), Ok(None));
    }

    #[test]
    fn response_headers_copy_names_and_values() {
        let mut headers = HeaderMap::new();
        headers.insert("x-test", "value".parse().unwrap());
        assert_eq!(
            response_headers(&headers),
            vec![("x-test".to_owned(), "value".to_owned())]
        );
    }
}
