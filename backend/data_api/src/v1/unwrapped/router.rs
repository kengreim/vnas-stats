use super::{
    handlers::{artcc, controller, network, sharing, years},
    models::Source,
};
use crate::state::Db;
use crate::v1::{error::ApiError, session};
use axum::http::{HeaderValue, Method, StatusCode, header};
use axum::{
    Extension, Router,
    extract::Request,
    middleware::{self, Next},
    response::Response,
    routing::{get, patch, post},
};
use tower_sessions::Session;

pub fn router() -> Router<Db> {
    let mut public = public_routes();
    if let Ok(origin) = std::env::var("VNAS_UNWRAPPED_SHARE_ORIGIN") {
        let origin = Origin::parse(&origin).expect("invalid VNAS_UNWRAPPED_SHARE_ORIGIN");
        public = public.merge(sharing_routes(origin));
    }
    #[cfg(feature = "unwrapped-preview")]
    if let Ok(id) = std::env::var("VNAS_UNWRAPPED_PREVIEW_REPORT_ID") {
        let id = id
            .parse()
            .expect("VNAS_UNWRAPPED_PREVIEW_REPORT_ID must be a UUID");
        return public.nest("/preview", preview(id));
    }
    public
}

pub(super) fn public_routes() -> Router<Db> {
    Router::new()
        .route("/years", get(years::years))
        .merge(recaps(Source::Published))
}

#[cfg(any(test, feature = "unwrapped-preview"))]
pub(super) fn preview(id: uuid::Uuid) -> Router<Db> {
    recaps(Source::Preview(id)).layer(middleware::map_response(private))
}

fn recaps(source: Source) -> Router<Db> {
    Router::new()
        .route("/{year}/artccs", get(artcc::artccs))
        .route("/{year}/artccs/{id}", get(artcc::detail))
        .route("/{year}/vnas", get(network::detail))
        .merge(owner_routes(
            Router::new().route("/{year}/me", get(controller::me)),
        ))
        .layer(Extension(source))
}

#[derive(Clone, Copy)]
pub(super) struct Owner(pub i32);

fn owner_routes(routes: Router<Db>) -> Router<Db> {
    routes
        .route_layer(middleware::from_fn(authenticate))
        .layer(middleware::map_response(private))
}

async fn authenticate(
    session: Session,
    mut request: Request,
    next: Next,
) -> Result<Response, ApiError> {
    let user = session::get_user(&session)
        .await?
        .ok_or(ApiError::AuthRequired)?;
    let cid = i32::try_from(user.cid).map_err(|_| ApiError::AuthRequired)?;
    request.extensions_mut().insert(Owner(cid));
    Ok(next.run(request).await)
}

async fn private(mut response: Response) -> Response {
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

#[derive(Clone)]
pub(super) struct Origin(pub String);

impl Origin {
    pub(super) fn parse(value: &str) -> Option<Self> {
        let url = reqwest::Url::parse(value).ok()?;
        let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
        if url.scheme() != "https" && !(local && url.scheme() == "http") {
            return None;
        }
        let origin = url.origin().ascii_serialization();
        (value.trim_end_matches('/') == origin).then_some(Self(origin))
    }
}

pub(super) fn sharing_routes(origin: Origin) -> Router<Db> {
    let manage = Router::new()
        .route(
            "/{year}/me/shares",
            get(sharing::list).post(sharing::create),
        )
        .route("/{year}/me/shares/preview", post(sharing::preview))
        .route(
            "/{year}/me/shares/{id}",
            patch(sharing::edit).delete(sharing::revoke),
        )
        .route_layer(middleware::from_fn(check_origin))
        .layer(Extension(origin));
    Router::new()
        .route("/{year}/share/{token}", get(sharing::read))
        .layer(middleware::map_response(private))
        .merge(owner_routes(manage))
}

async fn check_origin(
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
