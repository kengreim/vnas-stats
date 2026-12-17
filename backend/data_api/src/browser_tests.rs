use super::*;
use axum::{
    Form, Json,
    extract::Query,
    http::{HeaderMap, header},
    response::Redirect,
    routing::post,
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use tower_sessions::MemoryStore;

const FRONTEND: &str = "http://127.0.0.1:4173";
const API: &str = "http://127.0.0.1:4174";

#[test]
fn require_https_except_on_loopback() {
    for url in [
        FRONTEND,
        "http://localhost:5173/",
        "https://stats.example.com/",
    ] {
        assert!(browser::browser_url(url).is_ok());
    }
    for url in [
        "http://stats.example.com",
        "https://a@b.test",
        "file:///tmp",
    ] {
        assert!(browser::browser_url(url).is_err());
    }
}

fn test_state() -> state::AppState {
    let client = BasicClient::new(ClientId::new("test".into()))
        .set_client_secret(ClientSecret::new("local".into()))
        .set_auth_uri(AuthUrl::new(format!("{API}/mock/authorize")).unwrap())
        .set_token_uri(TokenUrl::new(format!("{API}/mock/token")).unwrap())
        .set_redirect_uri(RedirectUrl::new(format!("{API}/v1/auth/callback")).unwrap());
    state::AppState {
        db: Db {
            pool: sqlx::PgPool::connect_lazy("postgres://127.0.0.1:1/unused").unwrap(),
        },
        oauth: Oauth {
            client: Arc::new(client),
            user_details_url: format!("{API}/mock/user"),
            frontend_login_success_url: browser::browser_url(FRONTEND).unwrap(),
        },
        http_clients: HttpClients {
            standard: reqwest::Client::new(),
            no_redirect: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .unwrap(),
        },
    }
}

#[tokio::test]
async fn https_sessions_issue_secure_host_only_cookies() {
    use axum::{body::Body, http::Request};
    use tower::ServiceExt;
    let response = application(test_state(), MemoryStore::default(), true)
        .oneshot(Request::get("/v1/auth/login").body(Body::empty()).unwrap())
        .await
        .unwrap();
    let cookie = response.headers()[header::SET_COOKIE].to_str().unwrap();
    for flag in ["Secure", "HttpOnly", "SameSite=Lax", "Path=/"] {
        assert!(cookie.split("; ").any(|part| part == flag));
    }
    assert!(!cookie.contains("Domain="));
}

// The default browser suite is offline. The optional sharing test connects only
// to the disposable local database provisioned by the integration script.
#[tokio::test]
#[ignore = "loopback server started by the frontend Playwright suite"]
async fn playwright_server() {
    if std::env::var("VNAS_PLAYWRIGHT").as_deref() != Ok("1") {
        return;
    }
    let mut state = test_state();
    if let Ok(port) = std::env::var("VNAS_PLAYWRIGHT_PG_PORT") {
        let port: u16 = port.parse().unwrap();
        let options = sqlx::postgres::PgConnectOptions::new()
            .host("127.0.0.1")
            .port(port)
            .username("postgres")
            .password(&std::env::var("VNAS_PLAYWRIGHT_PG_PASSWORD").unwrap())
            .database("vnas_playwright");
        state.db.pool = sqlx::PgPool::connect_with(options).await.unwrap();
    }
    let app = application(state, MemoryStore::default(), false)
        .route("/mock/authorize", get(authorize))
        .route("/mock/token", post(token))
        .route("/mock/user", get(user));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:4174")
        .await
        .unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn authorize(Query(params): Query<HashMap<String, String>>) -> Redirect {
    assert_eq!(params["redirect_uri"], format!("{API}/v1/auth/callback"));
    assert_eq!(params["code_challenge_method"], "S256");
    Redirect::to(&format!(
        "/v1/auth/callback?code={}&state={}",
        params["code_challenge"], params["state"]
    ))
}

async fn token(Form(params): Form<HashMap<String, String>>) -> Json<serde_json::Value> {
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(&params["code_verifier"]));
    assert_eq!(params["code"], challenge);
    Json(json!({"access_token":"mock-token","token_type":"Bearer"}))
}

async fn user(headers: HeaderMap) -> Json<serde_json::Value> {
    assert_eq!(headers[header::AUTHORIZATION], "Bearer mock-token");
    Json(json!({"data":{"cid":"1234567","oauth":{"token_valid":"true"}}}))
}
