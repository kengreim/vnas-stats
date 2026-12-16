//! The test uses temporary source tables and rolls back all report rows.
use super::*;
use serde_json::Value;

#[tokio::test]
#[ignore = "requires a migrated PostgreSQL development database"]
async fn snapshot_to_stored_preview() -> Result<()> {
    let url = std::env::var("VNAS_STATS__POSTGRES__CONNECTION_STRING")?;
    let pool = PgPool::connect(&url).await?;
    let mut tx = pool.begin().await?;
    sqlx::raw_sql(r#"
        SET LOCAL TIME ZONE 'UTC';
        CREATE TEMP TABLE facilities AS SELECT 'JSJ' AS id, 'ZSU' AS root_artcc_id, 'San Juan' AS name
            UNION ALL SELECT 'ZSU','ZSU','San Juan Center';
        CREATE TEMP TABLE facility_positions AS SELECT 'sector' AS id,'JSJ' AS facility_id, false AS is_active;
        CREATE TEMP TABLE callsign_sessions AS SELECT 1 AS id,'SJU' AS prefix,'APP' AS suffix
            UNION ALL SELECT 2, 'SJU', 'aTis'
            UNION ALL SELECT 3, 'SJU', 'CTR';
        CREATE TEMP TABLE controller_sessions AS
        SELECT cid AS id, cid, 'sector' AS primary_position_id, callsign_session_id,
               connected_callsign, is_observer, start_time, end_time,
               '2026-01-01 00:30Z'::timestamptz AS last_seen,
               tstzrange(start_time, end_time, '[)') AS active_span
        FROM (VALUES
            (1, 1, 'SJU_APP', false, '2025-12-31 23:30Z'::timestamptz, '2026-01-01 02:00Z'::timestamptz),
            (2, 3, 'SJU_E_CTR', false, '2026-01-01 00:10Z', NULL),
            (3, 2, 'SJU_APP', false, '2026-01-01 00:10Z', NULL),
            (4, 1, 'SJU_A_ATis', false, '2026-01-01 00:10Z', NULL),
            (5, 1, 'SJU_APP', true, '2026-01-01 00:10Z', NULL),
            (6, 1, 'SJU_APP', false, '2025-12-31 23:59Z', '2026-01-01 00:00Z'),
            (7, 1, 'SJU_APP', false, '2026-01-01 01:00Z', '2026-01-01 01:01Z')
        ) AS r(cid,callsign_session_id,connected_callsign,is_observer,start_time,end_time);
    "#).execute(&mut *tx).await?;
    let cutoff = "2026-01-01T01:00:00Z".parse()?;
    let window = Window::new(
        Options {
            year: 2026,
            cutoff: None,
        },
        cutoff,
        cutoff,
    )?;
    let rows = db::load(&mut tx, &window).await?;
    assert_eq!(rows.len(), 5);
    let report = edition::calculate(rows, &window)?;
    let id = db::save(&mut tx, &window, &report).await?;
    let (network, area, person, local, quality): (Value, Value, Value, Value, Value) =
        sqlx::query_as(
            "SELECT n.payload,a.payload,c.payload,l.payload,r.quality
         FROM unwrapped.reports r
         JOIN unwrapped.network_stats n USING(report_id)
         JOIN unwrapped.artcc_stats a USING(report_id)
         JOIN unwrapped.controller_stats c USING(report_id)
         JOIN unwrapped.controller_artcc_stats l USING(report_id, artcc_id, cid)
         WHERE r.report_id=$1 AND a.artcc_id='ZSU' AND c.cid=1",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    assert_eq!(network["controllerCount"], 2);
    assert_eq!(network["activity"]["totalSeconds"].as_f64(), Some(4800.));
    assert_eq!(area["staffedSeconds"].as_f64(), Some(3600.));
    assert_eq!(network["staffingCoveragePercent"].as_f64(), Some(100.));
    assert_eq!(network["centerStaffedSeconds"].as_f64(), Some(1200.));
    assert_eq!(
        area["centerCoveragePercent"],
        network["centerCoveragePercent"]
    );
    assert!((network["centerCoveragePercent"].as_f64().unwrap() - 100. / 3.).abs() < 1e-10);
    assert_eq!(person["firstCallsign"], "SJU_APP");
    assert_eq!(person["alreadyOnline"], true);
    assert_eq!(local["biggestCrew"]["count"], 2);
    assert_eq!(local["soloSeconds"].as_f64(), Some(2400.));
    assert_eq!(local["artccHoursPercent"].as_f64(), Some(75.));
    assert_eq!(local["artccCenterHoursPercent"].as_f64(), Some(0.));
    assert_eq!(person["coworkerCount"], 1);
    assert_eq!(person["artccOpenings"], 0);
    assert_eq!(person["longestSessionSeconds"].as_f64(), Some(3600.));
    assert_eq!(area["records"]["mostStaffed"]["tracon"]["id"], "JSJ");
    assert_eq!(network["network"]["centerStaffing"]["peakCount"], 1);
    assert_eq!(network["peakTimeline"]["points"][1]["count"], 2);
    assert_eq!(
        network["activity"]["categories"]["CTR"]["seconds"].as_f64(),
        Some(1200.)
    );
    assert_eq!(quality["atisRows"], 2);
    assert_eq!(quality["observerRows"], 1);
    let err = sqlx::query("UPDATE unwrapped.reports SET validated_at=now() WHERE report_id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        err.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("23514")
    );
    tx.rollback().await?;
    Ok(())
}
