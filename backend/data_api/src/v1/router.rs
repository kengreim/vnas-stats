use crate::browser::{Origin, check_origin, private};
use crate::state::AppState;
use crate::v1::handlers::auth::{callback, login, logout, me};
use crate::v1::handlers::stats::{
    get_activity_timeseries, get_iron_mic_months, get_iron_mic_stats,
};
use crate::v1::middleware::auth::require_auth;
use crate::v1::{collection, unwrapped};
use axum::Router;
use axum::middleware::from_fn_with_state;
use axum::routing::{get, post};
use axum::{Extension, middleware};

pub fn router(state: AppState) -> Router<AppState> {
    let frontend = Origin(
        state
            .oauth
            .frontend_login_success_url
            .origin()
            .ascii_serialization(),
    );
    Router::<AppState>::new()
        .route("/auth/logout", post(logout))
        .route_layer(middleware::from_fn(check_origin))
        .layer(Extension(frontend))
        .route("/auth/login", get(login))
        .route("/auth/callback", get(callback))
        .route("/auth/me", get(me))
        .merge(protected_routes(&state))
        .layer(middleware::map_response(private))
        .route("/callsigns/months", get(get_iron_mic_months))
        .route("/callsigns/top", get(get_iron_mic_stats))
        .nest(
            "/collection",
            collection::router().with_state(state.db.clone()),
        )
        .nest(
            "/unwrapped",
            unwrapped::router().with_state(state.db.clone()),
        )
}

pub fn protected_routes(state: &AppState) -> Router<AppState> {
    Router::<AppState>::new()
        .route("/activity/timeseries", get(get_activity_timeseries))
        .route_layer(from_fn_with_state(state.clone(), require_auth))
}
