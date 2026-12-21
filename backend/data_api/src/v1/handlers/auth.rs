use crate::state::{HttpClients, Oauth};
use crate::v1::error::ApiError;
use crate::v1::session;
use crate::v1::session::AuthUser;
use axum::{
    Json,
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Redirect},
};
use oauth2::{AuthorizationCode, CsrfToken, PkceCodeChallenge, Scope, TokenResponse};
use serde::Deserialize;
use shared::vatsim;
use tower_sessions::Session;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginParams {
    return_to: Option<String>,
}

fn destination(frontend: &reqwest::Url, path: Option<&str>) -> reqwest::Url {
    path.filter(|path| {
        path.starts_with('/')
            && !path.starts_with("//")
            && !path.contains('\\')
            && !path.chars().any(char::is_control)
    })
    .and_then(|path| frontend.join(path).ok())
    .filter(|url| url.origin() == frontend.origin() && !url.path().contains("/share/"))
    .unwrap_or_else(|| frontend.clone())
}

pub async fn login(
    State(oauth): State<Oauth>,
    session: Session,
    Query(params): Query<LoginParams>,
) -> Result<impl IntoResponse, ApiError> {
    let (pkce_challenge, pkce_verifier) = PkceCodeChallenge::new_random_sha256();

    let (auth_url, csrf_token) = oauth
        .client
        .authorize_url(CsrfToken::new_random)
        .add_scope(Scope::new(vatsim::Scope::VatsimDetails.to_string()))
        .set_pkce_challenge(pkce_challenge)
        .url();

    session::begin_login(
        &session,
        session::PendingLogin {
            state: csrf_token.secret().clone(),
            verifier: pkce_verifier,
            return_to: params.return_to,
        },
    )
    .await?;

    Ok(Redirect::to(auth_url.as_str()))
}

#[derive(Deserialize)]
pub struct AuthCallbackParams {
    code: Option<String>,
    error: Option<String>,
    state: String,
}

pub async fn callback(
    State(oauth): State<Oauth>,
    State(http_clients): State<HttpClients>,
    session: Session,
    Query(params): Query<AuthCallbackParams>,
) -> Result<impl IntoResponse, ApiError> {
    let login = session::take_login(&session)
        .await?
        .ok_or(ApiError::MissingCsrfToken)?;
    if login.state != params.state {
        return Err(ApiError::InvalidCsrfToken);
    }

    let url = destination(
        &oauth.frontend_login_success_url,
        login.return_to.as_deref(),
    );
    let code = match (params.code, params.error.as_deref()) {
        (None, Some("access_denied")) => return Ok(Redirect::to(url.as_str())),
        (Some(code), None) if !code.is_empty() => code,
        _ => return Err(ApiError::InvalidCallback),
    };

    // Exchange code
    let token_result = oauth
        .client
        .exchange_code(AuthorizationCode::new(code))
        .set_pkce_verifier(login.verifier)
        .request_async(&http_clients.no_redirect)
        .await?;

    // Fetch VATSIM user details
    let user_data = vatsim::fetch_user_details(
        &http_clients.standard,
        &oauth.user_details_url,
        token_result.access_token().secret(),
    )
    .await?;

    let cid = user_data
        .cid
        .parse::<u32>()
        .map_err(|_| ApiError::CidParseError(user_data.cid.clone()))?;
    session.cycle_id().await?;
    session::insert_user(&session, AuthUser { cid }).await?;

    Ok(Redirect::to(url.as_str()))
}

pub async fn logout(session: Session) -> Result<impl IntoResponse, ApiError> {
    session.flush().await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn me(session: Session) -> Result<impl IntoResponse, ApiError> {
    let user = session::get_user(&session).await?;
    match user {
        Some(u) => Ok((StatusCode::OK, Json(Some(u))).into_response()),
        None => Ok((StatusCode::UNAUTHORIZED, Json(None::<AuthUser>)).into_response()),
    }
}
