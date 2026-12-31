//! Port for the page in the browser that ends a sign-in.

use std::fmt;

use futures_util::future::BoxFuture;

use super::error::AccountError;
use crate::run_jobs::Cancel;

/// Translated text shown on the browser callback page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallbackPage {
    /// Text shown when sign-in succeeded.
    pub success: String,
    /// Text shown when sign-in failed or was denied.
    pub failure: String,
}

impl CallbackPage {
    /// Creates callback page texts.
    pub fn new(success: impl Into<String>, failure: impl Into<String>) -> Self {
        Self {
            success: success.into(),
            failure: failure.into(),
        }
    }
}

/// Expected state and page text for one callback wait.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CallbackRequest {
    /// State value generated for this sign-in attempt.
    pub expected_state: String,
    /// Translated text shown in the browser.
    pub page: CallbackPage,
}

/// Values sent by the OAuth loopback callback.
#[derive(Clone, PartialEq, Eq)]
pub struct CallbackParams {
    /// Authorization code.
    pub code: String,
    /// State value echoed from the authorization request.
    pub state: String,
}

impl fmt::Debug for CallbackParams {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("CallbackParams")
            .field("code", &"<redacted>")
            .field("state", &self.state)
            .finish()
    }
}

/// One bound loopback callback waiting for the browser.
pub trait OAuthCallback: Send {
    /// Returns the redirect URI pointing at the bound port.
    fn redirect_uri(&self) -> &str;

    /// Waits for the matching callback and returns its parameters.
    fn wait(
        self: Box<Self>,
        request: CallbackRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<CallbackParams, AccountError>>;
}

/// Binds a random loopback port for an OAuth callback.
pub trait LoopbackListener: Send + Sync {
    /// Binds a callback listener on `127.0.0.1`.
    fn bind(&self) -> Result<Box<dyn OAuthCallback>, AccountError>;
}
