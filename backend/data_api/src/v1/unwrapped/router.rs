use super::{
    handlers::{artcc, controller, network, years},
    models::Source,
};
use crate::state::Db;
use crate::v1::{error::ApiError, session};
use axum::http::{HeaderValue, header};
use axum::{
    Extension, Router,
    extract::Request,
    middleware::{self, Next},
    response::Response,
    routing::get,
};
use tower_sessions::Session;

pub fn router() -> Router<Db> {
    let public = public_routes();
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
    response
}
