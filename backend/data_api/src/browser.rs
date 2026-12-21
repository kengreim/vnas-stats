use axum::{
    Extension,
    extract::Request,
    http::{HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::Response,
};
use reqwest::Url;
use tower_http::cors::{AllowCredentials, AllowOrigin, CorsLayer};

pub fn browser_url(value: &str) -> anyhow::Result<Url> {
    let url = Url::parse(value)?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    anyhow::ensure!(
        (url.scheme() == "https" || local && url.scheme() == "http")
            && url.username().is_empty()
            && url.password().is_none(),
        "OAuth URLs require HTTPS (except localhost) and must omit credentials"
    );
    Ok(url)
}

#[derive(Clone)]
pub struct Origin(pub String);

impl Origin {
    pub fn parse(value: &str) -> Option<Self> {
        let origin = browser_url(value).ok()?.origin().ascii_serialization();
        (value.trim_end_matches('/') == origin).then_some(Self(origin))
    }
}

pub fn cors(frontend: &Url) -> CorsLayer {
    let trusted = frontend.origin().ascii_serialization();
    let credentials = trusted.clone();
    CorsLayer::new()
        .allow_credentials(AllowCredentials::predicate(move |origin, _| {
            origin == credentials.as_str()
        }))
        .allow_origin(AllowOrigin::predicate(move |origin, parts| {
            if origin == trusted.as_str() {
                return true;
            }
            // Public statistics remain usable from other sites without cookies.
            if !matches!(parts.method, Method::GET | Method::HEAD | Method::OPTIONS) {
                return false;
            }
            let path = parts.uri.path();
            if matches!(
                path,
                "/health"
                    | "/v1/callsigns/top"
                    | "/v1/callsigns/months"
                    | "/v1/collection/status"
                    | "/v1/collection/history"
                    | "/v1/unwrapped/years"
            ) {
                return true;
            }
            let Some((year, resource)) = path
                .strip_prefix("/v1/unwrapped/")
                .and_then(|s| s.split_once('/'))
            else {
                return false;
            };
            year.parse::<u16>().is_ok()
                && (matches!(resource, "vnas" | "artccs")
                    || resource
                        .strip_prefix("artccs/")
                        .is_some_and(|id| !id.contains('/')))
        }))
        .allow_methods([
            Method::GET,
            Method::HEAD,
            Method::POST,
            Method::PATCH,
            Method::DELETE,
        ])
        .allow_headers([header::CONTENT_TYPE, header::ACCEPT])
}

pub async fn private(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response.headers_mut().insert(
        "x-robots-tag",
        HeaderValue::from_static("noindex, nofollow"),
    );
    response
}

// CORS controls response visibility. Also reject foreign writes before handlers run.
pub async fn check_origin(
    Extension(origin): Extension<Origin>,
    request: Request,
    next: Next,
) -> Result<Response, StatusCode> {
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        let mut origins = request.headers().get_all(header::ORIGIN).iter();
        if origins.next().and_then(|v| v.to_str().ok()) != Some(origin.0.as_str())
            || origins.next().is_some()
        {
            return Err(StatusCode::FORBIDDEN);
        }
    }
    Ok(next.run(request).await)
}
