use super::handlers::{artcc, years};
use crate::state::Db;
use axum::{Router, routing::get};

pub fn router() -> Router<Db> {
    Router::new()
        .route("/years", get(years::years))
        .route("/{year}/artccs", get(artcc::artccs))
}
