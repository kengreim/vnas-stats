//! Resolve an immutable report once per request. Every subsequent lookup uses
//! its ID, including after a concurrent correction or rollback.
use super::super::models::{Artcc, Contribution, Edition, Local, Source};
use crate::v1::db::queries::QueryError;
use serde_json::Value;
use sqlx::PgExecutor;
use uuid::Uuid;

pub async fn years(db: impl PgExecutor<'_>) -> Result<Vec<Edition>, QueryError> {
    Ok(sqlx::query_as(
        "SELECT year, report_id, cutoff, calculation_version, schema_version, false AS preview
         FROM unwrapped.publications
         JOIN unwrapped.reports USING (year, report_id, validated_at)
         ORDER BY year DESC",
    )
    .fetch_all(db)
    .await?)
}

pub async fn edition(
    db: impl PgExecutor<'_>,
    year: i32,
    source: Source,
) -> Result<Option<Edition>, QueryError> {
    let query = match source {
        Source::Published => sqlx::query_as(
            "SELECT year, report_id, cutoff, calculation_version, schema_version, false AS preview
             FROM unwrapped.publications
             JOIN unwrapped.reports USING (year, report_id, validated_at) WHERE year=$1",
        )
        .bind(year),
        #[cfg(any(test, feature = "unwrapped-preview"))]
        Source::Preview(id) => sqlx::query_as(
            "SELECT year, report_id, cutoff, calculation_version, schema_version, true AS preview
             FROM unwrapped.reports WHERE year=$1 AND report_id=$2 AND validated_at IS NULL",
        )
        .bind(year)
        .bind(id),
    };
    Ok(query.fetch_optional(db).await?)
}

pub async fn directory(db: impl PgExecutor<'_>, id: Uuid) -> Result<Vec<Artcc>, QueryError> {
    Ok(sqlx::query_as(
        "SELECT artcc_id AS id, name FROM unwrapped.artcc_stats
         WHERE report_id=$1 ORDER BY artcc_id",
    )
    .bind(id)
    .fetch_all(db)
    .await?)
}

pub async fn area(
    db: impl PgExecutor<'_>,
    id: Uuid,
    artcc: &str,
) -> Result<Option<Local>, QueryError> {
    Ok(sqlx::query_as(
        "SELECT artcc_id AS id, name, payload AS stats FROM unwrapped.artcc_stats
         WHERE report_id=$1 AND artcc_id=$2",
    )
    .bind(id)
    .bind(artcc)
    .fetch_optional(db)
    .await?)
}

#[derive(sqlx::FromRow)]
pub struct NetworkRow {
    pub stats: Value,
    pub unattributed_seconds: f64,
    pub unattributed_at_network_peak: i32,
}

pub async fn network(db: impl PgExecutor<'_>, id: Uuid) -> Result<NetworkRow, QueryError> {
    Ok(sqlx::query_as(
        "SELECT payload AS stats,
                COALESCE((quality->>'unmappedSeconds')::float8,0) AS unattributed_seconds,
                COALESCE((quality->>'unmappedAtNetworkPeak')::int,0) AS unattributed_at_network_peak
         FROM unwrapped.network_stats JOIN unwrapped.reports USING(report_id)
         WHERE report_id=$1",
    )
    .bind(id)
    .fetch_one(db)
    .await?)
}

pub async fn contributions(
    db: impl PgExecutor<'_>,
    id: Uuid,
) -> Result<Vec<Contribution>, QueryError> {
    Ok(sqlx::query_as(
        "SELECT artcc_id AS id, name, total_seconds, category_seconds,
                100.0 * total_seconds / NULLIF(network_seconds,0) AS hours_percent,
                controllers_at_network_peak
         FROM (
             SELECT artcc_id, name, (n.payload#>>'{activity,totalSeconds}')::float8 AS network_seconds,
                    CASE WHEN (a.payload->>'controllerCount')::int >= 2
                         THEN (a.payload#>>'{activity,totalSeconds}')::float8 END AS total_seconds,
                    CASE WHEN (a.payload->>'controllerCount')::int >= 2
                              AND a.payload#>'{activity,categories}' IS NOT NULL
                         THEN COALESCE((
                             SELECT jsonb_object_agg(key, value->'seconds')
                             FROM jsonb_each(a.payload#>'{activity,categories}')
                             WHERE key IN ('CTR', 'TRACON', 'TWR', 'GND', 'DEL')
                         ), '{}'::jsonb) END AS category_seconds,
                    CASE WHEN (a.payload->>'controllerCount')::int >= 2
                         THEN (a.payload->>'controllersAtNetworkPeak')::int END AS controllers_at_network_peak
             FROM unwrapped.artcc_stats a JOIN unwrapped.network_stats n USING(report_id)
             WHERE report_id=$1
         ) AS contributions ORDER BY total_seconds DESC NULLS LAST, artcc_id"
    ).bind(id).fetch_all(db).await?)
}

pub async fn controller(
    db: impl PgExecutor<'_>,
    id: Uuid,
    cid: i32,
) -> Result<Option<Value>, QueryError> {
    Ok(sqlx::query_scalar(
        "SELECT payload FROM unwrapped.controller_stats WHERE report_id=$1 AND cid=$2",
    )
    .bind(id)
    .bind(cid)
    .fetch_optional(db)
    .await?)
}

pub async fn local_activity(
    db: impl PgExecutor<'_>,
    id: Uuid,
    cid: i32,
) -> Result<Vec<Local>, QueryError> {
    Ok(sqlx::query_as(
        "SELECT artcc_id AS id, a.name, c.payload AS stats
         FROM unwrapped.controller_artcc_stats c JOIN unwrapped.artcc_stats a USING(report_id,artcc_id)
         WHERE report_id=$1 AND c.cid=$2
         ORDER BY (c.payload#>>'{activity,totalSeconds}')::numeric DESC, artcc_id"
    ).bind(id).bind(cid).fetch_all(db).await?)
}
#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Connection, PgConnection};
    use uuid::Uuid;

    #[tokio::test]
    #[ignore = "requires a migrated PostgreSQL development database"]
    async fn only_the_selected_edition_is_visible() -> anyhow::Result<()> {
        let url = std::env::var("VNAS_STATS__POSTGRES__CONNECTION_STRING")?;
        let mut db = PgConnection::connect(&url).await?;
        let mut tx = db.begin().await?;
        // Synthetic editions are visible only inside this transaction.
        let ids = sqlx::query_scalar::<_, Uuid>(
            "INSERT INTO unwrapped.reports
             (year,start_time,cutoff,latest_observation,calculation_version,
              schema_version,quality,position_artcc_map,validated_at)
             SELECT 9001,'9001-01-01 00:00Z','9002-01-01 00:00Z','9002-01-01 00:00Z',
                    'test',3,'{}','{}',now() FROM generate_series(1,2)
             RETURNING report_id",
        )
        .fetch_all(&mut *tx)
        .await?;
        sqlx::query(
            "INSERT INTO unwrapped.artcc_stats(report_id,artcc_id,name,payload) VALUES
             ($1,'ZOA','Oakland','{}'),($1,'ZLA','Los Angeles','{}'),($2,'ZSU','San Juan','{}')",
        )
        .bind(ids[0])
        .bind(ids[1])
        .execute(&mut *tx)
        .await?;
        // Per-type times follow the same suppression rule as total time.
        sqlx::query(
            r#"INSERT INTO unwrapped.network_stats(report_id,payload)
               VALUES ($1,'{"activity":{"totalSeconds":120}}')"#,
        )
        .bind(ids[0])
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            r#"UPDATE unwrapped.artcc_stats
               SET payload=jsonb_build_object(
                 'controllerCount', CASE WHEN artcc_id='ZOA' THEN 2 ELSE 1 END,
                 'activity','{"totalSeconds":60,"categories":{"CTR":{"seconds":45,"percent":75},"OTHER":{"seconds":15}}}'::jsonb)
               WHERE report_id=$1"#,
        )
        .bind(ids[0])
        .execute(&mut *tx)
        .await?;
        let parts = contributions(&mut *tx, ids[0]).await?;
        assert_eq!(
            parts[0].category_seconds,
            Some(serde_json::json!({"CTR":45}))
        );
        assert_eq!(parts[1].category_seconds, None);
        assert!(years(&mut *tx).await?.iter().all(|r| r.year != 9001));
        assert!(edition(&mut *tx, 9001, Source::Published).await?.is_none());

        for i in [0, 1, 0] {
            sqlx::query(
                "INSERT INTO unwrapped.publications (year,report_id,validated_at)
                 SELECT year,report_id,validated_at FROM unwrapped.reports WHERE report_id=$1
                 ON CONFLICT (year) DO UPDATE SET report_id=excluded.report_id,
                                                   validated_at=excluded.validated_at",
            )
            .bind(ids[i])
            .execute(&mut *tx)
            .await?;
            let editions = years(&mut *tx).await?;
            assert_eq!(
                editions.iter().find(|e| e.year == 9001).unwrap().report_id,
                ids[i]
            );
            let list = edition(&mut *tx, 9001, Source::Published).await?.unwrap();
            assert_eq!(list.report_id, ids[i]);
            let expected = if i == 0 {
                vec!["ZLA", "ZOA"]
            } else {
                vec!["ZSU"]
            };
            assert_eq!(
                directory(&mut *tx, list.report_id)
                    .await?
                    .iter()
                    .map(|a| a.id.as_str())
                    .collect::<Vec<_>>(),
                expected
            );
        }
        tx.rollback().await?;
        Ok(())
    }
}
