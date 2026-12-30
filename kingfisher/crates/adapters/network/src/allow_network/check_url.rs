//! URL validation, redirect resolution and the test-only local base override.

use url::Url;

use super::RequestError;

const LOOPBACK_V4: &str = "127.0.0.1";

/// Checks that a test base URL may be used as a loopback override.
#[cfg(test)]
pub(super) fn check_base(base: &Url) -> Result<(), RequestError> {
    let local_http =
        base.scheme() == "http" && base.host_str() == Some(LOOPBACK_V4) && base.port().is_some();
    if local_http || base.scheme() == "https" {
        return Ok(());
    }
    Err(RequestError::Malformed)
}

/// Validates a request URL and applies the test base override.
pub(super) fn prepare_url(raw: &str, base: Option<&Url>) -> Result<Url, RequestError> {
    let parsed = Url::parse(raw).map_err(|_| RequestError::Malformed)?;
    prepare_parsed(parsed, base)
}

fn prepare_parsed(mut url: Url, base: Option<&Url>) -> Result<Url, RequestError> {
    if is_local_http(&url, base) {
        return Ok(url);
    }
    if url.scheme() != "https" {
        return Err(RequestError::Malformed);
    }
    if let Some(base) = base {
        let host = base.host_str().ok_or(RequestError::Malformed)?;
        url.set_scheme(base.scheme())
            .map_err(|_| RequestError::Malformed)?;
        url.set_host(Some(host))
            .map_err(|_| RequestError::Malformed)?;
        url.set_port(base.port())
            .map_err(|_| RequestError::Malformed)?;
    }
    Ok(url)
}

fn is_local_http(url: &Url, base: Option<&Url>) -> bool {
    let Some(base) = base else {
        return false;
    };
    url.scheme() == "http" && url.host_str() == Some(LOOPBACK_V4) && url.port() == base.port()
}

/// Resolves a redirect location against the current request URL.
pub(super) fn resolve_redirect(
    current: &Url,
    location: &str,
    base: Option<&Url>,
) -> Result<Url, RequestError> {
    let joined = current
        .join(location)
        .map_err(|_| RequestError::Malformed)?;
    prepare_parsed(joined, base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_https_without_a_test_base() {
        assert!(prepare_url("https://example.test/a?b=1", None).is_ok());
        assert_eq!(
            prepare_url("http://example.test/a", None),
            Err(RequestError::Malformed)
        );
        assert_eq!(
            prepare_url("http://127.0.0.1:8080/a", None),
            Err(RequestError::Malformed)
        );
        assert_eq!(prepare_url("not a url", None), Err(RequestError::Malformed));
    }

    #[test]
    fn test_base_rewrites_origin_and_allows_only_loopback_http() {
        let base = Url::parse("http://127.0.0.1:9000").unwrap();
        assert_eq!(check_base(&base), Ok(()));
        assert!(check_base(&Url::parse("https://example.test").unwrap()).is_ok());
        assert_eq!(
            check_base(&Url::parse("http://example.test").unwrap()),
            Err(RequestError::Malformed)
        );
        assert_eq!(
            check_base(&Url::parse("http://127.0.0.1").unwrap()),
            Err(RequestError::Malformed)
        );
        let rewritten = prepare_url("https://lichess.org/api/x?y=1", Some(&base)).unwrap();
        assert_eq!(rewritten.as_str(), "http://127.0.0.1:9000/api/x?y=1");
        let unresolved = prepare_url("https://lichess.org", Some(&base)).unwrap();
        assert_eq!(unresolved.as_str(), "http://127.0.0.1:9000/");
    }

    #[test]
    fn redirects_resolve_relative_and_rewrite_absolute_urls() {
        let base = Url::parse("http://127.0.0.1:9000").unwrap();
        let current = prepare_url("https://example.test/a/b", Some(&base)).unwrap();
        assert_eq!(
            resolve_redirect(&current, "/next?q=1", Some(&base))
                .unwrap()
                .as_str(),
            "http://127.0.0.1:9000/next?q=1"
        );
        assert_eq!(
            resolve_redirect(&current, "https://other.test/z", Some(&base))
                .unwrap()
                .as_str(),
            "http://127.0.0.1:9000/z"
        );
        assert_eq!(
            resolve_redirect(&current, "http://other.test/z", Some(&base)),
            Err(RequestError::Malformed)
        );
        assert_eq!(
            resolve_redirect(&current, "http://other.test/a", None),
            Err(RequestError::Malformed)
        );
        assert_eq!(
            resolve_redirect(&current, "https://example.test/a", None)
                .unwrap()
                .as_str(),
            "https://example.test/a"
        );
        assert_eq!(
            resolve_redirect(&current, "http://[::1", Some(&base)),
            Err(RequestError::Malformed)
        );
    }
}
