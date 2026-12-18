use crate::{
    Window,
    edition::{self, Report, Session},
};
use anyhow::Result;
use chrono::Datelike;
use sqlx::{PgConnection, QueryBuilder, types::Json};
use uuid::Uuid;

pub async fn load(db: &mut PgConnection, window: &Window) -> Result<Vec<Session>> {
    // Include retired and unmapped positions, completed sessions and carry-ins.
    // Feed outages are not inferred from gaps between distinct observations.
    Ok(sqlx::query_as(
        r#"SELECT s.cid, s.user_rating::text AS user_rating, s.primary_position_id AS position,
                  c.prefix || '_' || c.suffix AS callsign,
                  root.id AS artcc, root.name AS artcc_name, f.id AS facility,
                  s.is_observer AS observer,
                  upper(c.suffix) = 'ATIS' OR upper(right(s.connected_callsign, 5)) = '_ATIS' AS atis,
                  s.start_time < $1 AS carry_in,
                  greatest(s.start_time, $1) AS start,
                  least(coalesce(s.end_time, s.last_seen), $2) AS stop
           FROM controller_sessions s
           JOIN callsign_sessions c ON c.id = s.callsign_session_id
           LEFT JOIN facility_positions p ON p.id = s.primary_position_id
           LEFT JOIN facilities f ON f.id = p.facility_id
           LEFT JOIN facilities root ON root.id = f.root_artcc_id
           WHERE s.active_span && tstzrange($1, $2, '[)')
           ORDER BY s.start_time, s.id"#,
    )
    .bind(window.start)
    .bind(window.cutoff)
    .fetch_all(db)
    .await?)
}

pub async fn build(
    db: &mut PgConnection,
    window: &Window,
    sessions: Vec<Session>,
) -> Result<Report> {
    let recap = edition::iron_mic::load(db, window, &sessions).await?;
    let mut report = edition::calculate(sessions, window)?;
    for (id, scope) in &mut report.artccs {
        scope.stats.iron_mic = Some(recap.for_artcc(id));
    }
    report.network.stats.iron_mic = Some(recap);
    Ok(report)
}

pub async fn save(db: &mut PgConnection, window: &Window, report: &Report) -> Result<Uuid> {
    let id = sqlx::query_scalar::<_, Uuid>(
        "INSERT INTO unwrapped.reports
           (year, start_time, cutoff, latest_observation, calculation_version,
            schema_version, quality, position_artcc_map)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8) RETURNING report_id",
    )
    .bind(window.start.year())
    .bind(window.start)
    .bind(window.cutoff)
    .bind(window.latest)
    .bind(edition::CALCULATION_VERSION)
    .bind(edition::SCHEMA_VERSION)
    .bind(Json(&report.quality))
    .bind(Json(&report.mapping))
    .fetch_one(&mut *db)
    .await?;

    sqlx::query("INSERT INTO unwrapped.network_stats (report_id, payload) VALUES ($1,$2)")
        .bind(id)
        .bind(Json(&report.network.stats))
        .execute(&mut *db)
        .await?;

    // Keep the bind count bounded even for much larger future editions.
    let controllers: Vec<_> = report.network.controllers.iter().collect();
    for chunk in controllers.chunks(500) {
        QueryBuilder::new("INSERT INTO unwrapped.controller_stats (report_id, cid, payload) ")
            .push_values(chunk, |mut row, (cid, stats)| {
                row.push_bind(id).push_bind(**cid).push_bind(Json(*stats));
            })
            .build()
            .execute(&mut *db)
            .await?;
    }
    for (artcc, scope) in &report.artccs {
        sqlx::query("INSERT INTO unwrapped.artcc_stats (report_id, artcc_id, name, payload) VALUES ($1,$2,$3,$4)")
            .bind(id).bind(artcc).bind(&scope.name).bind(Json(&scope.stats))
            .execute(&mut *db).await?;
        let locals: Vec<_> = scope.controllers.iter().collect();
        for chunk in locals.chunks(500) {
            QueryBuilder::new(
                "INSERT INTO unwrapped.controller_artcc_stats (report_id, cid, artcc_id, payload) ",
            )
            .push_values(chunk, |mut row, (cid, stats)| {
                row.push_bind(id)
                    .push_bind(**cid)
                    .push_bind(artcc)
                    .push_bind(Json(*stats));
            })
            .build()
            .execute(&mut *db)
            .await?;
        }
    }
    Ok(id)
}

/// Called under the publication writer lock. Manual corrections can still
/// replace a report at the same cutoff through the operator script.
pub async fn advances(db: &mut PgConnection, window: &Window) -> Result<bool> {
    let year = window.start.year();
    let current: Option<(Uuid, chrono::DateTime<chrono::Utc>)> = sqlx::query_as(
        "SELECT report_id, cutoff FROM unwrapped.publications
         JOIN unwrapped.reports USING (year, report_id, validated_at) WHERE year=$1",
    )
    .bind(year)
    .fetch_optional(db)
    .await?;
    if let Some((id, cutoff)) = current
        && cutoff >= window.cutoff
    {
        println!("{year} report {id} is already published through {cutoff}. No change.");
        return Ok(false);
    }
    Ok(true)
}

/// The calculation has reconciled durations and peak headcounts. Verify that
/// all four sets of rows were written before approving this exact snapshot.
pub async fn publish(db: &mut PgConnection, id: Uuid, report: &Report) -> Result<()> {
    let locals: usize = report
        .artccs
        .values()
        .map(|area| area.controllers.len())
        .sum();
    anyhow::ensure!(
        locals > 0,
        "Cannot publish without mapped controller activity"
    );
    let result = sqlx::query(
        "WITH approved AS (
            UPDATE unwrapped.reports SET validated_at=clock_timestamp()
            WHERE report_id=$1 AND validated_at IS NULL
              AND EXISTS (SELECT FROM unwrapped.network_stats WHERE report_id=$1)
              AND (SELECT count(*) FROM unwrapped.controller_stats WHERE report_id=$1)=$2
              AND (SELECT count(*) FROM unwrapped.artcc_stats WHERE report_id=$1)=$3
              AND (SELECT count(*) FROM unwrapped.controller_artcc_stats WHERE report_id=$1)=$4
            RETURNING year,report_id,validated_at
         )
         INSERT INTO unwrapped.publications (year,report_id,validated_at)
         SELECT year,report_id,validated_at FROM approved
         ON CONFLICT (year) DO UPDATE SET report_id=EXCLUDED.report_id,
                                           validated_at=EXCLUDED.validated_at",
    )
    .bind(id)
    .bind(i64::try_from(report.network.controllers.len())?)
    .bind(i64::try_from(report.artccs.len())?)
    .bind(i64::try_from(locals)?)
    .execute(db)
    .await?;
    anyhow::ensure!(
        result.rows_affected() == 1,
        "Report {id} failed publication checks"
    );
    Ok(())
}
