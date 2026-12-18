use super::super::models::{CreateLink, Fields, Link};
use crate::v1::db::queries::QueryError;
use chrono::{DateTime, Utc};
use serde_json::Value;
use sqlx::{PgExecutor, types::Json};
use uuid::Uuid;

pub async fn list(db: impl PgExecutor<'_>, year: i32, cid: i32) -> Result<Vec<Link>, QueryError> {
    Ok(sqlx::query_as(
        "SELECT id, visibility_settings AS fields, created_at, updated_at, expires_at, revoked_at,
                revoked_at IS NULL AND (expires_at IS NULL OR expires_at > now()) AS active
         FROM unwrapped.share_links WHERE year=$1 AND cid=$2 ORDER BY created_at DESC, id DESC",
    )
    .bind(year)
    .bind(cid)
    .fetch_all(db)
    .await?)
}

// One statement retires the previous link and issues its replacement. The
// partial unique index also arbitrates simultaneous first-time requests.
pub async fn create(
    db: impl PgExecutor<'_>,
    year: i32,
    cid: i32,
    hash: &[u8],
    options: &CreateLink,
) -> Result<Option<Link>, QueryError> {
    Ok(sqlx::query_as(
        "WITH eligible AS (
             SELECT 1 FROM unwrapped.publications p JOIN unwrapped.controller_stats c USING(report_id)
             WHERE p.year=$1 AND c.cid=$2 AND ($6::timestamptz IS NULL OR $6 > now())
         ), retired AS (
             UPDATE unwrapped.share_links SET revoked_at=now(), updated_at=now()
             WHERE year=$1 AND cid=$2 AND revoked_at IS NULL AND EXISTS (SELECT FROM eligible)
               AND (($5::uuid IS NULL AND expires_at <= now())
                 OR (id=$5 AND (expires_at IS NULL OR expires_at > now())))
             RETURNING id
         )
         INSERT INTO unwrapped.share_links(year,cid,token_hash,visibility_settings,expires_at)
         SELECT $1,$2,$3,$4,$6 FROM eligible CROSS JOIN (SELECT count(*) AS n FROM retired) r
         WHERE $5 IS NULL OR r.n=1
         ON CONFLICT (cid, year) WHERE revoked_at IS NULL DO NOTHING
         RETURNING id, visibility_settings AS fields, created_at, updated_at, expires_at, revoked_at, true AS active"
    )
    .bind(year)
    .bind(cid)
    .bind(hash)
    .bind(Json(&options.fields))
    .bind(options.replace_id)
    .bind(options.expires_at)
    .fetch_optional(db)
    .await?)
}

pub async fn edit(
    db: impl PgExecutor<'_>,
    year: i32,
    cid: i32,
    id: Uuid,
    fields: &Fields,
) -> Result<Option<Link>, QueryError> {
    Ok(sqlx::query_as(
        "UPDATE unwrapped.share_links SET visibility_settings=$4, updated_at=now()
         WHERE year=$1 AND cid=$2 AND id=$3 AND revoked_at IS NULL
           AND (expires_at IS NULL OR expires_at > now())
         RETURNING id, visibility_settings AS fields, created_at, updated_at, expires_at, revoked_at, true AS active"
    )
    .bind(year)
    .bind(cid)
    .bind(id)
    .bind(Json(fields))
    .fetch_optional(db)
    .await?)
}

pub async fn revoke(
    db: impl PgExecutor<'_>,
    year: i32,
    cid: i32,
    id: Uuid,
) -> Result<bool, QueryError> {
    Ok(sqlx::query(
        "UPDATE unwrapped.share_links SET revoked_at=now(), updated_at=now()
         WHERE year=$1 AND cid=$2 AND id=$3 AND revoked_at IS NULL",
    )
    .bind(year)
    .bind(cid)
    .bind(id)
    .execute(db)
    .await?
    .rows_affected()
        == 1)
}

pub async fn resolve(
    db: impl PgExecutor<'_>,
    year: i32,
    hash: &[u8],
) -> Result<Option<(Json<Fields>, Value, DateTime<Utc>)>, QueryError> {
    Ok(sqlx::query_as(
        "SELECT l.visibility_settings, c.payload, r.cutoff FROM unwrapped.share_links l
         JOIN unwrapped.publications p ON p.year=l.year
         JOIN unwrapped.reports r ON r.report_id=p.report_id
         JOIN unwrapped.controller_stats c ON c.report_id=p.report_id AND c.cid=l.cid
         WHERE l.year=$1 AND l.token_hash=$2 AND l.revoked_at IS NULL
           AND (l.expires_at IS NULL OR l.expires_at > now())",
    )
    .bind(year)
    .bind(hash)
    .fetch_optional(db)
    .await?)
}
