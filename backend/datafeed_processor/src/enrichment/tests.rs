use super::*;
use crate::{Metrics, ProcessorStatus, process_pending_datafeeds};
use parking_lot::RwLock;
use serde_json::{Value, json};
use sqlx::PgPool;

fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../shared/tests/fixtures/controller-feed.json"
    ))
    .unwrap()
}

async fn enqueue(pool: &PgPool, payload: &Value, n: i32) -> Result<(), sqlx::Error> {
    let mut payload = payload.clone();
    payload["updatedAt"] = json!(format!("2026-12-26T00:00:{n:02}.1234567Z"));
    sqlx::query(
        "INSERT INTO datafeed_queue(id,updated_at,payload)
         VALUES (uuidv7(),'2026-12-26 00:00:00.123456Z'::timestamptz + $1::int * interval '1 second', $2)"
    ).bind(n).bind(payload).execute(pool).await?;
    Ok(())
}

async fn drain(pool: &PgPool) -> Result<(), crate::error::BacklogProcessingError> {
    process_pending_datafeeds(
        pool,
        &RwLock::new(ProcessorStatus::default()),
        10,
        &Metrics::default(),
    )
    .await
}

#[test]
fn unavailable_is_distinct_from_empty() {
    let mut payload = fixture();
    let pos = &mut payload["controllers"][0]["positions"][0];
    pos["starsData"]["assumedTcps"] = json!([]);
    let p: Position = serde_json::from_value(pos.clone()).unwrap();
    assert!(Details::from(&p).tcp_data_available);
    pos["starsData"]
        .as_object_mut()
        .unwrap()
        .remove("assumedTcps");
    let p: Position = serde_json::from_value(pos.clone()).unwrap();
    assert!(!Details::from(&p).tcp_data_available);
}

async fn snapshot(pool: &PgPool) -> Result<Value, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT jsonb_agg((to_jsonb(c) || jsonb_build_object('positions', (
           SELECT jsonb_agg((to_jsonb(p)-'id') || jsonb_build_object('tcps', (
             SELECT jsonb_agg(to_jsonb(t)-'id'-'position_assignment_id' ORDER BY tcp,t.start_time)
             FROM controller_tcp_assignments t WHERE t.position_assignment_id=p.id
           )) ORDER BY p.position_id,p.start_time)
           FROM controller_position_assignments p WHERE p.controller_session_id=c.id
        ))) ORDER BY c.start_time) FROM controller_sessions c",
    )
    .fetch_one(pool)
    .await
}

#[sqlx::test(migrations = "../shared/migrations")]
#[ignore = "requires disposable PostgreSQL 18"]
async fn live_and_replay_match(pool: PgPool) -> Result<(), sqlx::Error> {
    let mut feed = fixture();
    let mut secondary = feed["controllers"][0]["positions"][0].clone();
    secondary["positionId"] = json!("sector");
    secondary["isPrimary"] = json!(false);
    secondary["isActive"] = json!(false);
    secondary["positionType"] = json!("FutureType");
    secondary["starsData"] = Value::Null;
    secondary["eramData"] = json!({"sectorId":"01"});
    feed["controllers"][0]["positions"]
        .as_array_mut()
        .unwrap()
        .push(secondary);
    enqueue(&pool, &feed, 1).await?;
    drain(&pool).await.unwrap();
    backfill::run(&pool).await?;
    let contained: bool = sqlx::query_scalar(
        "SELECT bool_and(s.active_span @> p.active_span AND p.active_span @> t.active_span)
         FROM controller_sessions s JOIN controller_position_assignments p
         ON s.id=p.controller_session_id JOIN controller_tcp_assignments t
         ON t.position_assignment_id=p.id",
    )
    .fetch_one(&pool)
    .await?;
    assert!(contained);
    let initial = snapshot(&pool).await?;
    let session = &initial[0];
    assert_eq!(session["artcc_id"], "ZOA");
    assert_eq!(session["primary_facility_id"], "NCT");
    assert_eq!(session["role"], "Controller");
    assert_eq!(session["facility_type"], "ApproachDeparture");
    assert_eq!(session["primary_frequency"], 123450000);
    assert_eq!(session["positions"][0]["start_time"], session["start_time"]);
    assert_eq!(session["positions"][1]["position_type"], "FutureType");
    assert_eq!(session["positions"][1]["eram_sector_id"], "01");
    assert_eq!(session["positions"][1]["is_position_active"], false);
    // Reload from PostgreSQL. Neither list order nor duplicate TCPs split intervals.
    feed["controllers"][0]["positions"][0]["starsData"]["assumedTcps"] = json!(["1Z", "1T", "1Z"]);
    enqueue(&pool, &feed, 2).await?;
    enqueue(&pool, &feed, 2).await?;
    feed["controllers"][0]["positions"][0]["starsData"]["assumedTcps"] = json!(["1A", "1T"]);
    feed["controllers"][0]["positions"][1]["isActive"] = json!(true);
    enqueue(&pool, &feed, 3).await?;
    feed["controllers"][0]["positions"]
        .as_array_mut()
        .unwrap()
        .pop();
    feed["controllers"][0]["positions"][0]["frequency"] = json!(120000000);
    enqueue(&pool, &feed, 4).await?;
    feed["controllers"][0]["primaryPositionId"] = json!("new");
    feed["controllers"][0]["positions"][0]["positionId"] = json!("new");
    enqueue(&pool, &feed, 5).await?;
    feed["controllers"][0]["loginTime"] = json!("2026-12-26T00:00:06Z");
    enqueue(&pool, &feed, 6).await?;
    feed["controllers"][0]["isActive"] = json!(false);
    enqueue(&pool, &feed, 7).await?;
    feed["controllers"][0]["isActive"] = json!(true);
    enqueue(&pool, &feed, 8).await?;
    feed["controllers"] = json!([]);
    enqueue(&pool, &feed, 9).await?;

    sqlx::query(
        "ALTER TABLE controller_tcp_assignments ADD CONSTRAINT fail_write CHECK (tcp <> '1A')",
    )
    .execute(&pool)
    .await?;
    assert!(drain(&pool).await.is_err());
    assert_eq!(initial, snapshot(&pool).await?);
    sqlx::query("ALTER TABLE controller_tcp_assignments DROP CONSTRAINT fail_write")
        .execute(&pool)
        .await?;
    drain(&pool).await.unwrap();
    let live = snapshot(&pool).await?;
    for (n, reason) in [
        "changed_primary_position",
        "reconnected",
        "deactivated_position",
        "missing_from_datafeed",
    ]
    .iter()
    .enumerate()
    {
        assert_eq!(live[n]["close_reason"], *reason);
    }
    let positions = live[0]["positions"].as_array().unwrap();
    assert_eq!(positions.len(), 4);
    assert_eq!(positions[0]["tcps"].as_array().unwrap().len(), 3);
    assert_eq!(positions[0]["tcps"][1]["tcp"], "1T");
    assert_eq!(positions[0]["tcps"][1]["duration"], "00:00:03");
    assert_eq!(positions[2]["duration"], "00:00:02");
    assert_eq!(positions[3]["duration"], "00:00:01");
    assert_eq!(positions[1]["end_time"], live[0]["end_time"]);
    sqlx::raw_sql(
        "TRUNCATE controller_tcp_assignments, controller_position_assignments;
        UPDATE controller_sessions SET artcc_id=NULL,primary_facility_id=NULL,role=NULL,
            facility_type=NULL,primary_frequency=NULL,close_reason=NULL;",
    )
    .execute(&pool)
    .await?;
    backfill::run(&pool).await?;
    assert_eq!(snapshot(&pool).await?, live);
    backfill::run(&pool).await?;
    assert_eq!(snapshot(&pool).await?, live);
    Ok(())
}

#[sqlx::test(migrations = "../shared/migrations")]
#[ignore = "requires disposable PostgreSQL 18"]
async fn rollout_and_stale_empty_version(pool: PgPool) -> Result<(), sqlx::Error> {
    let mut feed = fixture();
    enqueue(&pool, &feed, 1).await?;
    drain(&pool).await.unwrap();
    // Simulate a controller already online when the migration was applied.
    sqlx::raw_sql(
        "TRUNCATE controller_tcp_assignments, controller_position_assignments;
         UPDATE controller_sessions SET artcc_id=NULL,primary_facility_id=NULL,role=NULL,
             facility_type=NULL,primary_frequency=NULL;",
    )
    .execute(&pool)
    .await?;
    enqueue(&pool, &feed, 3).await?;
    drain(&pool).await.unwrap();
    backfill::run(&pool).await?;
    let active = snapshot(&pool).await?;
    assert!(active[0]["artcc_id"].is_null() && active[0]["positions"].is_null());
    feed["controllers"] = json!([]);
    enqueue(&pool, &feed, 4).await?;
    drain(&pool).await.unwrap();
    let closed = snapshot(&pool).await?;
    assert_eq!(closed[0]["close_reason"], "missing_from_datafeed");

    // An empty feed *inside* the existing session disagrees with the stored
    // boundaries. Roll the whole batch back unless capture order proves it stale.
    feed["updatedAt"] = json!("2026-12-26T00:00:02.123456Z");
    let raw = serde_json::to_vec(&feed).unwrap();
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO datafeed_payloads
        (id,updated_at,created_at,payload_compressed,original_size_bytes)
        VALUES ($1,'2026-12-26T00:00:02.123456Z', (SELECT min(created_at) FROM datafeed_payloads),$2,$3)")
        .bind(id).bind(zstd::encode_all(&raw[..],3).unwrap()).bind(raw.len() as i32)
        .execute(&pool).await?;
    assert!(backfill::run(&pool).await.is_err());
    assert_eq!(closed, snapshot(&pool).await?);
    sqlx::query(
        "UPDATE datafeed_payloads SET created_at =
        (SELECT max(created_at) + interval '1 hour' FROM datafeed_payloads) WHERE id=$1",
    )
    .bind(id)
    .execute(&pool)
    .await?;
    backfill::run(&pool).await?;
    let enriched = snapshot(&pool).await?;
    assert_eq!(enriched[0]["artcc_id"], "ZOA");
    assert_eq!(enriched[0]["positions"][0]["duration"], "00:00:03");
    assert_eq!(
        enriched[0]["positions"][0]["tcps"][0]["duration"],
        "00:00:03"
    );
    Ok(())
}
