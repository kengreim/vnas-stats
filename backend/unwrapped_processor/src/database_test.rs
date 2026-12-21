//! Both tests use temporary source tables. Only the disposable browser
//! database keeps a published report after the transaction finishes.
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
        ALTER TABLE callsign_sessions ADD start_time timestamptz DEFAULT '2025-12-31 23:30Z',
                                      ADD end_time timestamptz;
        INSERT INTO callsign_sessions VALUES
            (4, 'AAA', 'APP', '2026-01-01 00:20Z', '2026-01-01 00:50Z'),
            (5, 'BBB', 'DEP', '2026-01-01 00:30Z', '2026-01-01 02:00Z'),
            (6, 'CCC', 'APP', '2026-01-01 00:40Z', NULL),
            (7, 'DDD', 'GND', '2026-01-31 23:30Z', '2026-02-01 00:20Z'),
            (8, 'EEE', 'GND', '2026-01-01 00:00Z', '2026-01-01 00:40Z'),
            (9, 'FFF', 'APP', '2026-01-01 00:50Z', '2026-01-01 00:59Z'),
            (10,'GGG', 'GND', '2026-01-01 00:05Z', '2026-01-01 00:25Z');
        CREATE TEMP TABLE controller_sessions AS
        SELECT cid AS id, cid, 'sector' AS primary_position_id, callsign_session_id,
               connected_callsign, is_observer, start_time, end_time, 'student1'::user_rating AS user_rating,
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
            publish: false,
        },
        cutoff,
        cutoff,
    )?;
    let rows = db::load(&mut tx, &window).await?;
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0].user_rating, "student1");
    let boundary = "2027-01-01T00:00:00Z".parse()?;
    let full = Window::new(
        Options {
            year: 2026,
            cutoff: None,
            publish: false,
        },
        boundary,
        boundary,
    )?;
    let final_recap = serde_json::to_value(edition::iron_mic::load(&mut tx, &full, &rows).await?)?;
    assert_eq!(final_recap["completedMonths"], 12);
    assert_eq!(final_recap["months"].as_array().unwrap().len(), 12);
    let february = "2026-02-01T00:20:00Z".parse()?;
    let later = Window::new(
        Options {
            year: 2026,
            cutoff: None,
            publish: false,
        },
        february,
        february,
    )?;
    let recap = serde_json::to_value(edition::iron_mic::load(&mut tx, &later, &rows).await?)?;
    assert_eq!(recap["completedMonths"], 1);
    let ground = |v: &Value| {
        v.as_array()
            .unwrap()
            .iter()
            .find(|w| w["category"] == "GND")
            .unwrap()
            .clone()
    };
    assert_eq!(ground(&recap["months"][0])["callsign"], "EEE_GND");
    assert_eq!(ground(&recap["months"][1])["seconds"], 1200);
    assert_eq!(ground(&recap["annual"])["callsign"], "DDD_GND");
    assert_eq!(ground(&recap["annual"])["seconds"], 3000);
    let report = db::build(&mut tx, &window, rows).await?;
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
    let mic = &network["ironMic"];
    assert_eq!(mic["completedMonths"], 0);
    assert_eq!(mic["months"][0], mic["annual"]);
    let tracon: Vec<_> = mic["annual"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|w| w["category"] == "TRACON")
        .map(|w| w["callsign"].as_str().unwrap())
        .collect();
    assert_eq!(tracon, ["AAA_APP", "BBB_DEP"]);
    let runners = mic["runnersUp"].as_array().unwrap();
    assert_eq!(runners.len(), 2);
    assert!(
        runners
            .iter()
            .any(|r| r["callsign"] == "CCC_APP" && r["rank"] == 3)
    );
    assert!(
        runners
            .iter()
            .any(|r| r["callsign"] == "GGG_GND" && r["rank"] == 2)
    );
    assert!(area["ironMic"].get("runnersUp").is_none());
    assert_eq!(
        network["peakBreakdown"]["byPosition"],
        serde_json::json!({"CTR":1,"TRACON":1})
    );
    assert_eq!(network["peakBreakdown"]["byRating"]["student1"], 2);
    let local_mic = area["ironMic"]["annual"].as_array().unwrap();
    assert_eq!(local_mic.len(), 1);
    assert_eq!(local_mic[0]["callsign"], "SJU_CTR");
    assert_eq!(local_mic[0]["seconds"], 3600);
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
    // An unvalidated report must still be ineligible for publication.
    let err = sqlx::query(
        "INSERT INTO unwrapped.publications VALUES (2026,$1,now())
         ON CONFLICT (year) DO UPDATE SET report_id=EXCLUDED.report_id, validated_at=EXCLUDED.validated_at",
    ).bind(id).execute(&mut *tx).await.unwrap_err();
    assert_eq!(
        err.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("23503")
    );
    tx.rollback().await?;
    Ok(())
}

/// Generate a complete second edition for the cross-origin browser suite.
/// Only the ephemeral Playwright database can receive this publication.
#[tokio::test]
#[ignore = "provisioned by frontend/tests/postgres.sh"]
async fn publish_browser_edition() -> Result<()> {
    let Ok(port) = std::env::var("VNAS_PLAYWRIGHT_PG_PORT") else {
        return Ok(());
    };
    let options = sqlx::postgres::PgConnectOptions::new()
        .host("127.0.0.1")
        .port(port.parse()?)
        .username("postgres")
        .password(&std::env::var("VNAS_PLAYWRIGHT_PG_PASSWORD")?)
        .database("vnas_playwright");
    let pool = PgPool::connect_with(options).await?;
    let mut tx = pool.begin().await?;
    // Five controllers per category and 25 per rating exercise the public
    // thresholds. Everyone visits all three ARTCCs once per month.
    sqlx::raw_sql(
        r#"
        SET LOCAL TIME ZONE 'UTC';
        CREATE TEMP TABLE facilities AS
            SELECT id, id AS root_artcc_id, name, prefix, offset_days
            FROM (VALUES ('ZOA','Oakland','OAK',0), ('ZLA','Los Angeles','LAX',1),
                         ('ZSE','Seattle','SEA',2)) f(id,name,prefix,offset_days);
        CREATE TEMP TABLE facility_positions AS
            SELECT id || '-' || suffix AS id, id AS facility_id, prefix, suffix, offset_days
            FROM facilities CROSS JOIN unnest(ARRAY['CTR','APP','TWR','GND','DEL']) suffix;
        CREATE TEMP TABLE shifts AS
            SELECT p.id AS primary_position_id, prefix, suffix, 1234567 + n AS cid,
                   prefix || '_' || suffix AS connected_callsign,
                   month_start + offset_days * interval '1 day' AS start_time,
                   month_start + offset_days * interval '1 day'
                     + (84 - n + 5 * offset_days) * interval '1 minute' AS end_time
            FROM facility_positions p
            CROSS JOIN generate_series('2027-01-01 00:00Z'::timestamptz,
                                       '2027-12-01 00:00Z',interval '1 month') month_start
            CROSS JOIN generate_series(0,24) n
            WHERE p.suffix=(ARRAY['CTR','APP','TWR','GND','DEL'])[1+n%5];
        CREATE TEMP TABLE callsign_sessions AS
            SELECT row_number() OVER () AS id, prefix, suffix, start_time, max(end_time) AS end_time
            FROM shifts GROUP BY prefix,suffix,start_time;
        CREATE TEMP TABLE controller_sessions AS
            SELECT row_number() OVER (ORDER BY s.start_time,cid) AS id,
                   cid, primary_position_id, c.id AS callsign_session_id,
                   connected_callsign, false AS is_observer, 'controller1' AS user_rating,
                   s.start_time, s.end_time, s.end_time AS last_seen,
                   tstzrange(s.start_time, s.end_time, '[)') AS active_span
            FROM shifts s JOIN callsign_sessions c USING (prefix,suffix,start_time);
    "#,
    )
    .execute(&mut *tx)
    .await?;
    // Run two daily releases and the final edition. Simulate the processor
    // catching up just after midnight, then retry old and duplicate cutoffs.
    let end = "2028-01-01T00:00:00Z".parse()?;
    let mut previous = None;
    for (latest, advance) in [
        ("2027-12-15T00:00:00Z", true),
        ("2027-12-16T00:00:00Z", true),
        ("2027-12-16T00:00:00Z", false),
        ("2027-12-14T00:00:00Z", false),
        ("2028-01-01T00:01:00Z", true),
        ("2028-01-02T00:00:00Z", false),
        ("2027-12-31T23:59:59Z", false),
    ] {
        let window = Window::new(
            Options {
                year: 2027,
                cutoff: None,
                publish: true,
            },
            latest.parse()?,
            end,
        )?;
        assert_eq!(db::advances(&mut tx, &window).await?, advance);
        if advance {
            let rows = db::load(&mut tx, &window).await?;
            let report = db::build(&mut tx, &window, rows).await?;
            let id = db::save(&mut tx, &window, &report).await?;
            db::publish(&mut tx, id, &report).await?;
            previous = Some((id, window.cutoff));
        }
        let live = sqlx::query_as(
            "SELECT report_id,cutoff FROM unwrapped.publications
             JOIN unwrapped.reports USING(year,report_id,validated_at) WHERE year=2027",
        )
        .fetch_optional(&mut *tx)
        .await?;
        assert_eq!(live, previous);
    }
    tx.commit().await?;
    Ok(())
}
