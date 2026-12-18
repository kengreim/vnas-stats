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
