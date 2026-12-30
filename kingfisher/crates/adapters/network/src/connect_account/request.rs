//! Requests of the account HTTP client.

use std::sync::Arc;

use futures_util::future::BoxFuture;
use url::form_urlencoded::Serializer;

use kingfisher_app::connect_account::{
    AccessToken, AccountError, AccountHttp, AccountProfile, ArchiveRequest, ArchivesRequest,
    DownloadedGame, LichessGamesRequest, PgnSink, ProfileRequest, RevokeRequest,
    TokenExchangeRequest, parse_access_token, parse_archives, parse_chess_com_games, parse_profile,
};
use kingfisher_app::run_jobs::Cancel;

use crate::allow_network::{Request, RequestError};

use super::ConnectAccountClient;

impl AccountHttp for ConnectAccountClient {
    fn fetch_profile(
        &self,
        request: ProfileRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<AccountProfile, AccountError>> {
        let http = self.http.clone();
        Box::pin(async move {
            let outgoing = authorized_get(&request.url, request.token.as_ref(), "application/json");
            let response = http
                .send(outgoing, &cancel)
                .await
                .map_err(|error| map_error(&error))?;
            parse_profile(
                request.provider,
                response.body(),
                request.username.as_deref(),
            )
        })
    }

    fn exchange_code(
        &self,
        request: TokenExchangeRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<AccessToken, AccountError>> {
        let http = self.http.clone();
        Box::pin(async move {
            let form = Serializer::new(String::new())
                .append_pair("grant_type", "authorization_code")
                .append_pair("code", &request.code)
                .append_pair("redirect_uri", &request.redirect_uri)
                .append_pair("client_id", &request.client_id)
                .append_pair("code_verifier", &request.code_verifier)
                .finish();
            let outgoing = Request::post(request.url)
                .header("Accept", "application/json")
                .header("Content-Type", "application/x-www-form-urlencoded")
                .body(form);
            let response = http
                .send(outgoing, &cancel)
                .await
                .map_err(|error| map_error(&error))?;
            parse_access_token(response.body())
        })
    }

    fn revoke_token(
        &self,
        request: RevokeRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<(), AccountError>> {
        let http = self.http.clone();
        Box::pin(async move {
            let authorization = request
                .token
                .authorization_header()
                .ok_or(AccountError::InvalidToken)?;
            let outgoing = Request::delete(request.url)
                .header("Accept", "application/json")
                .header("Authorization", authorization);
            http.send(outgoing, &cancel)
                .await
                .map_err(|error| map_error(&error))?;
            Ok(())
        })
    }

    fn list_archives(
        &self,
        request: ArchivesRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<String>, AccountError>> {
        let http = self.http.clone();
        Box::pin(async move {
            let outgoing = Request::get(request.url).header("Accept", "application/json");
            let response = http
                .send(outgoing, &cancel)
                .await
                .map_err(|error| map_error(&error))?;
            parse_archives(response.body())
        })
    }

    fn fetch_games(
        &self,
        request: ArchiveRequest,
        cancel: Cancel,
    ) -> BoxFuture<'static, Result<Vec<DownloadedGame>, AccountError>> {
        let http = self.http.clone();
        Box::pin(async move {
            let outgoing = Request::get(request.url).header("Accept", "application/json");
            let response = http
                .send(outgoing, &cancel)
                .await
                .map_err(|error| map_error(&error))?;
            parse_chess_com_games(response.body())
        })
    }

    fn stream_lichess_games(
        &self,
        request: LichessGamesRequest,
        cancel: Cancel,
        sink: Arc<dyn PgnSink>,
    ) -> BoxFuture<'static, Result<(), AccountError>> {
        let http = self.http.clone();
        Box::pin(async move {
            let outgoing = authorized_get(
                &request.url,
                request.token.as_ref(),
                "application/x-chess-pgn",
            );
            let mut sink_error = None;
            let result = http
                .stream(outgoing, &cancel, &mut |_, chunk| match sink.write(chunk) {
                    Ok(()) => Ok(()),
                    Err(error) => {
                        sink_error = Some(error);
                        Err(RequestError::Cancelled)
                    }
                })
                .await;
            if let Some(error) = sink_error {
                return Err(error);
            }
            result.map_err(|error| map_error(&error))
        })
    }
}

fn authorized_get(url: &str, token: Option<&AccessToken>, accept: &str) -> Request {
    let mut request = Request::get(url).header("Accept", accept);
    if let Some(authorization) = token.and_then(AccessToken::authorization_header) {
        request = request.header("Authorization", authorization);
    }
    request
}

pub(crate) fn map_error(error: &RequestError) -> AccountError {
    match error {
        RequestError::NotAllowed => AccountError::NotAllowed,
        RequestError::Offline => AccountError::Offline,
        RequestError::TimedOut => AccountError::TimedOut,
        RequestError::RateLimited { retry_after } => AccountError::RateLimited {
            retry_after: *retry_after,
        },
        RequestError::Status(status) => AccountError::Status { status: *status },
        RequestError::TooLarge => AccountError::TooLarge,
        RequestError::Cancelled => AccountError::Cancelled,
        RequestError::Malformed => AccountError::Malformed,
    }
}
