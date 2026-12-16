use crate::state::Db;
use crate::v1::db::unwrapped::{self, Edition};
use crate::v1::error::{ApiError, ErrorMessage};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};

pub async fn years(State(db): State<Db>) -> Result<Json<Vec<Edition>>, ApiError> {
    Ok(Json(unwrapped::years(&db.pool).await?))
}

pub async fn artccs(State(db): State<Db>, Path(year): Path<i32>) -> Result<Response, ApiError> {
    Ok(match unwrapped::artccs(&db.pool, year).await? {
        Some(directory) => Json(directory).into_response(),
        None => ErrorMessage::from((StatusCode::NOT_FOUND, "no published report for this year"))
            .into_response(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires a migrated PostgreSQL development database"]
    async fn unpublished_year_is_not_found() -> anyhow::Result<()> {
        let url = std::env::var("VNAS_STATS__POSTGRES__CONNECTION_STRING")?;
        let db = Db {
            pool: sqlx::PgPool::connect(&url).await?,
        };
        let Json(editions) = years(State(db.clone())).await?;
        assert!(editions.windows(2).all(|pair| pair[0].year > pair[1].year));
        let preview = sqlx::query_scalar::<_, i32>(
            "SELECT year FROM unwrapped.reports r
             WHERE validated_at IS NULL AND NOT EXISTS (
                SELECT 1 FROM unwrapped.publications p WHERE p.year = r.year
             ) ORDER BY year DESC LIMIT 1",
        )
        .fetch_optional(&db.pool)
        .await?
        .unwrap_or(9001);
        assert!(editions.iter().all(|e| e.year != preview));
        let response = artccs(State(db), Path(preview)).await?;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        Ok(())
    }
}
