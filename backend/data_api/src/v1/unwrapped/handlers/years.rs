use super::super::{db::reports, models::Edition};
use crate::state::Db;
use crate::v1::error::ApiError;
use axum::{Json, extract::State};

pub async fn years(State(db): State<Db>) -> Result<Json<Vec<Edition>>, ApiError> {
    Ok(Json(reports::years(&db.pool).await?))
}
