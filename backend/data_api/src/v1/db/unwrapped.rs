//! Public discovery always starts from the selected publication. Each request
//! reads the edition and its data in one statement, even during a rollback.
use super::queries::QueryError;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::PgExecutor;
use uuid::Uuid;

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Edition {
    pub year: i32,
    pub report_id: Uuid,
    pub cutoff: DateTime<Utc>,
    pub calculation_version: String,
    pub schema_version: i32,
}

#[derive(Serialize, Deserialize)]
pub struct Artcc {
    pub id: String,
    pub name: String,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct Directory {
    #[sqlx(flatten)]
    pub report: Edition,
    #[sqlx(json)]
    pub artccs: Vec<Artcc>,
}

pub async fn years(db: impl PgExecutor<'_>) -> Result<Vec<Edition>, QueryError> {
    Ok(sqlx::query_as(
        "SELECT year, report_id, cutoff, calculation_version, schema_version
         FROM unwrapped.publications
         JOIN unwrapped.reports USING (year, report_id, validated_at)
         ORDER BY year DESC",
    )
    .fetch_all(db)
    .await?)
}

pub async fn artccs(db: impl PgExecutor<'_>, year: i32) -> Result<Option<Directory>, QueryError> {
    Ok(sqlx::query_as(
        "SELECT year, report_id, cutoff, calculation_version, schema_version,
                COALESCE((
                    SELECT jsonb_agg(jsonb_build_object('id', a.artcc_id, 'name', a.name)
                                     ORDER BY a.artcc_id)
                    FROM unwrapped.artcc_stats a WHERE a.report_id = p.report_id
                ), '[]'::jsonb) AS artccs
         FROM unwrapped.publications p
         JOIN unwrapped.reports USING (year, report_id, validated_at)
         WHERE year = $1",
    )
    .bind(year)
    .fetch_optional(db)
    .await?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::{Connection, PgConnection};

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
        assert!(years(&mut *tx).await?.iter().all(|r| r.year != 9001));
        assert!(artccs(&mut *tx, 9001).await?.is_none());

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
            let list = artccs(&mut *tx, 9001).await?.unwrap();
            assert_eq!(list.report.report_id, ids[i]);
            let expected = if i == 0 {
                vec!["ZLA", "ZOA"]
            } else {
                vec!["ZSU"]
            };
            assert_eq!(
                list.artccs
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
