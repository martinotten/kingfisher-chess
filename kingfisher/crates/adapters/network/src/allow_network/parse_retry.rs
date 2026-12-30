//! Retry-After parsing and the cap on retry waits.

use std::time::Duration;

/// Longest wait before a retry, so a server cannot stall the client forever.
pub(super) const MAX_RETRY_WAIT: Duration = Duration::from_secs(5);

/// Parses a numeric Retry-After header value in seconds.
pub(super) fn parse_retry_after(value: &str) -> Option<Duration> {
    value.trim().parse::<u64>().ok().map(Duration::from_secs)
}

/// Bounds the delay requested by the server.
pub(super) fn retry_wait(delay: Duration) -> Duration {
    delay.min(MAX_RETRY_WAIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_seconds_and_rejects_other_values() {
        assert_eq!(parse_retry_after(" 12 "), Some(Duration::from_secs(12)));
        assert_eq!(parse_retry_after("0"), Some(Duration::ZERO));
        assert_eq!(parse_retry_after("-1"), None);
        assert_eq!(parse_retry_after("Wed, 21 Oct 2015 07:28:00 GMT"), None);
        assert_eq!(parse_retry_after(""), None);
    }

    #[test]
    fn caps_the_wait_at_five_seconds() {
        assert_eq!(retry_wait(Duration::from_secs(2)), Duration::from_secs(2));
        assert_eq!(retry_wait(Duration::from_secs(9)), MAX_RETRY_WAIT);
    }
}
