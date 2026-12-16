pub mod artcc;
pub mod controller;
pub mod network;
pub mod sharing;
pub mod years;

use super::{
    db::reports,
    models::{Edition, Source},
};
use crate::state::Db;
use crate::v1::error::{ApiError, ErrorMessage};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};

pub enum Error {
    Request(ErrorMessage),
    Query(crate::v1::db::queries::QueryError),
}

impl From<crate::v1::db::queries::QueryError> for Error {
    fn from(error: crate::v1::db::queries::QueryError) -> Self {
        Self::Query(error)
    }
}

impl IntoResponse for Error {
    fn into_response(self) -> Response {
        match self {
            Self::Request(message) => message.into_response(),
            Self::Query(error) => ApiError::from(error).into_response(),
        }
    }
}

fn missing(message: &'static str) -> Error {
    Error::Request((StatusCode::NOT_FOUND, message).into())
}

async fn selected(db: &Db, year: i32, source: Source) -> Result<Edition, Error> {
    reports::edition(&db.pool, year, source)
        .await?
        .ok_or_else(|| missing("no published report for this year"))
}

// Only the two aggregate tables feed public recaps. Avoid exposing the
// activity calendar and staffing timeline of a lone contributor.
fn aggregate(stats: Value) -> Value {
    if stats["controllerCount"].as_u64().unwrap_or(0) < 2 {
        return json!({"controllerCount":stats["controllerCount"], "suppressed":true});
    }
    stats
}

#[test]
fn suppress_single_controller_details() {
    let stats = json!({"controllerCount":1,"activity":{"dailySeconds":{"2026-01-01":6400}}});
    assert_eq!(
        aggregate(stats),
        json!({"controllerCount":1,"suppressed":true})
    );
}
