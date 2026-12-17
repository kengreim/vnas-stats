use oauth2::PkceCodeVerifier;
use serde::{Deserialize, Serialize};
use tower_sessions::Session;

const SESSION_USER_KEY: &str = "user";
const LOGIN_KEY: &str = "oauth_login";

#[derive(Serialize, Deserialize)]
pub struct PendingLogin {
    pub state: String,
    pub verifier: PkceCodeVerifier,
    pub return_to: Option<String>,
}

pub async fn begin_login(
    session: &Session,
    login: PendingLogin,
) -> Result<(), tower_sessions::session::Error> {
    session.insert(LOGIN_KEY, login).await
}

pub async fn take_login(
    session: &Session,
) -> Result<Option<PendingLogin>, tower_sessions::session::Error> {
    session.remove(LOGIN_KEY).await
}

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct AuthUser {
    pub cid: u32,
}

pub async fn get_user(
    session: &Session,
) -> Result<Option<AuthUser>, tower_sessions::session::Error> {
    session.get(SESSION_USER_KEY).await
}

pub async fn insert_user(
    session: &Session,
    user: AuthUser,
) -> Result<(), tower_sessions::session::Error> {
    session.insert(SESSION_USER_KEY, user).await?;
    Ok(())
}
