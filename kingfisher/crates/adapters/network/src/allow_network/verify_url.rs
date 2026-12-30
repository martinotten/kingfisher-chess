//! URL validation, redirect resolution and the test-only local base override.

use url::Url;

use super::RequestError;

const LOOPBACK_V4: &str = "127.0.0.1";

/// Logical origin of a request, before any test-base rewriting.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Origin {
    scheme: String,
    host: String,
    port: Option<u16>,
}

impl Origin {
    fn from_url(url: &Url) -> Result<Self, RequestError> {
        let host = url.host_str().ok_or(RequestError::Malformed)?;
        Ok(Self {
            scheme: url.scheme().to_owned(),
            host: host.to_owned(),
            port: url.port_or_known_default(),
        })
    }
}

/// A validated URL with its original identity and the actual request target.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct PreparedUrl {
    pub(super) logical: Url,
    pub(super) target: Url,
    pub(super) origin: Origin,
}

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
pub(super) fn prepare_url(raw: &str, base: Option<&Url>) -> Result<PreparedUrl, RequestError> {
    let parsed = Url::parse(raw).map_err(|_| RequestError::Malformed)?;
    prepare_parsed(parsed, base)
}

fn prepare_parsed(logical: Url, base: Option<&Url>) -> Result<PreparedUrl, RequestError> {
    let local = is_local_http(&logical, base);
    if !local && logical.scheme() != "https" {
        return Err(RequestError::Malformed);
    }
    let origin = Origin::from_url(&logical)?;
    let target = rewrite(&logical, base, local)?;
    Ok(PreparedUrl {
        logical,
        target,
        origin,
    })
}

fn rewrite(logical: &Url, base: Option<&Url>, local: bool) -> Result<Url, RequestError> {
    let Some(base) = base.filter(|_| !local) else {
        return Ok(logical.clone());
    };
    let mut target = logical.clone();
    let host = base.host_str().ok_or(RequestError::Malformed)?;
    target
        .set_scheme(base.scheme())
        .map_err(|_| RequestError::Malformed)?;
    target
        .set_host(Some(host))
        .map_err(|_| RequestError::Malformed)?;
    target
        .set_port(base.port())
        .map_err(|_| RequestError::Malformed)?;
    Ok(target)
}

fn is_local_http(url: &Url, base: Option<&Url>) -> bool {
    let Some(base) = base else {
        return false;
    };
    url.scheme() == "http" && url.host_str() == Some(LOOPBACK_V4) && url.port() == base.port()
}

/// Resolves a redirect location against the current logical URL.
pub(super) fn resolve_redirect(
    current: &PreparedUrl,
    location: &str,
    base: Option<&Url>,
) -> Result<PreparedUrl, RequestError> {
    let joined = current
        .logical
        .join(location)
        .map_err(|_| RequestError::Malformed)?;
    prepare_parsed(joined, base)
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::cognitive_complexity,
        reason = "tests cover redirect resolution cases together"
    )]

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
        assert_eq!(rewritten.target.as_str(), "http://127.0.0.1:9000/api/x?y=1");
        assert_eq!(rewritten.logical.as_str(), "https://lichess.org/api/x?y=1");
        assert_eq!(rewritten.origin.port, Some(443));
        let unresolved = prepare_url("https://lichess.org", Some(&base)).unwrap();
        assert_eq!(unresolved.target.as_str(), "http://127.0.0.1:9000/");
        let local = prepare_url("http://127.0.0.1:9000/local", Some(&base)).unwrap();
        assert_eq!(local.target.as_str(), "http://127.0.0.1:9000/local");
        assert_eq!(local.logical.as_str(), "http://127.0.0.1:9000/local");
        assert!(is_local_http(
            &Url::parse("http://127.0.0.1:9000/a").unwrap(),
            Some(&base)
        ));
        assert!(!is_local_http(
            &Url::parse("https://127.0.0.1:9000/a").unwrap(),
            Some(&base)
        ));
        assert!(!is_local_http(
            &Url::parse("http://localhost:9000/a").unwrap(),
            Some(&base)
        ));
        assert!(!is_local_http(
            &Url::parse("http://127.0.0.1:9001/a").unwrap(),
            Some(&base)
        ));
        assert!(!is_local_http(
            &Url::parse("http://127.0.0.1:9000/a").unwrap(),
            None
        ));
    }

    #[test]
    fn redirects_resolve_relative_and_rewrite_absolute_urls() {
        let base = Url::parse("http://127.0.0.1:9000").unwrap();
        let current = prepare_url("https://example.test/a/b", Some(&base)).unwrap();
        let relative = resolve_redirect(&current, "/next?q=1", Some(&base)).unwrap();
        assert_eq!(relative.target.as_str(), "http://127.0.0.1:9000/next?q=1");
        assert_eq!(relative.logical.as_str(), "https://example.test/next?q=1");
        assert_eq!(relative.origin, current.origin);
        let other = resolve_redirect(&current, "https://other.test/z", Some(&base)).unwrap();
        assert_eq!(other.target.as_str(), "http://127.0.0.1:9000/z");
        assert_eq!(other.logical.as_str(), "https://other.test/z");
        assert_ne!(other.origin, current.origin);
        assert_eq!(
            resolve_redirect(&current, "http://other.test/z", Some(&base)),
            Err(RequestError::Malformed)
        );
        assert_eq!(
            resolve_redirect(&current, "http://other.test/a", None),
            Err(RequestError::Malformed)
        );
        let direct = resolve_redirect(&current, "https://example.test/a", None).unwrap();
        assert_eq!(direct.target.as_str(), "https://example.test/a");
        assert_eq!(
            resolve_redirect(&current, "http://[::1", Some(&base)),
            Err(RequestError::Malformed)
        );
    }

    #[test]
    fn origins_compare_scheme_host_and_effective_port() {
        let default = Url::parse("https://example.test/a").unwrap();
        let explicit = Url::parse("https://example.test:443/b").unwrap();
        assert_eq!(
            Origin::from_url(&default).unwrap(),
            Origin::from_url(&explicit).unwrap()
        );
        let port = Url::parse("https://example.test:8443/b").unwrap();
        assert_ne!(
            Origin::from_url(&default).unwrap(),
            Origin::from_url(&port).unwrap()
        );
    }
}
