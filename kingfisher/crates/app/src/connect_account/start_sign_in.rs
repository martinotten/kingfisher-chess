//! Creation of the PKCE values and the authorization URL.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use rand::RngCore;
use sha2::{Digest, Sha256};

use super::build_urls::{authorization_url, validate_username};
use super::error::AccountError;
use super::wait_callback::{LoopbackListener, OAuthCallback};

pub(crate) struct OAuthStart {
    pub(crate) state: String,
    pub(crate) verifier: String,
    pub(crate) auth_url: String,
    pub(crate) redirect_uri: String,
}

pub(crate) fn begin(
    listener: &dyn LoopbackListener,
    username: Option<&str>,
) -> Result<(OAuthStart, Box<dyn OAuthCallback>), AccountError> {
    if let Some(username) = username {
        validate_username(username)?;
    }
    let callback = listener.bind()?;
    let redirect_uri = callback.redirect_uri().to_owned();
    let verifier = random_token(32);
    let challenge = challenge_for(&verifier);
    let state = random_token(16);
    let auth_url = authorization_url(&redirect_uri, &state, &challenge, username);
    Ok((
        OAuthStart {
            state,
            verifier,
            auth_url,
            redirect_uri,
        },
        callback,
    ))
}

fn random_token(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    rand::rngs::OsRng.fill_bytes(&mut buffer);
    URL_SAFE_NO_PAD.encode(buffer)
}

pub(crate) fn challenge_for(verifier: &str) -> String {
    let digest = Sha256::digest(verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

pub(crate) fn state_matches(received: &str, expected: &str) -> bool {
    let left = received.as_bytes();
    let right = expected.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |difference, (a, b)| difference | (a ^ b))
        == 0
}
