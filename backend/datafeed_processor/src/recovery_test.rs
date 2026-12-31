use super::*;
use sqlx::PgPool;

#[sqlx::test(migrations = "../shared/migrations")]
#[ignore = "requires disposable PostgreSQL 18"]
async fn ha_processor(pool: PgPool) -> Result<(), sqlx::Error> {
    let latest = RwLock::new(ProcessorStatus::default());
    let metrics = Metrics::default();
    let drain = || process_pending_datafeeds(&pool, &latest, 10, &metrics);
    // The processor starts first. A stale flag without an owner cannot open it.
    sqlx::raw_sql(
        r#"
        UPDATE datafeed_ingestion SET enabled=true,ready=true;
        INSERT INTO facilities(id,facility_type,root_artcc_id,name,last_updated_at)
          VALUES ('ZOA','Artcc','ZOA','Synthetic',now());
        INSERT INTO facility_positions(id,facility_id,name,starred,last_updated_at)
          VALUES ('OAK','ZOA','Synthetic',false,now());
        INSERT INTO datafeed_queue(id,updated_at,payload,created_at)
        SELECT uuidv7(),ts,jsonb_build_object('updatedAt',ts,'controllers',
          CASE WHEN n=3 THEN '[]'::jsonb ELSE
          '[{"artccId":"ZOA","primaryFacilityId":"ZOA","primaryPositionId":"OAK",
             "role":"Controller","positions":[],"isActive":true,"isObserver":false,
             "loginTime":"2026-01-01T00:00:00Z","vatsimData":{"cid":"1234567","realName":"Fixture",
             "controllerInfo":"","userRating":"Controller1","requestedRating":"Controller1",
             "callsign":"OAK_CTR","facilityType":"Center","primaryFrequency":123450}}]'::jsonb END),
          '2026-01-01'::timestamptz + n * interval '15 seconds'
        FROM (SELECT n,'2026-01-01'::timestamptz + v * interval '15 seconds' ts
            FROM (VALUES (3,3),(2,1),(1,1)) f(n,v)) s;
    "#,
    )
    .execute(&pool)
    .await?;
    drain().await.unwrap();
    assert!(latest.read().waiting && latest.read().last_processed.is_none());
    let mut owner = pool.acquire().await?.detach();
    assert!(shared::ingestion::claim(&mut owner).await?);
    drain().await.unwrap();
    assert!(latest.read().waiting && latest.read().last_processed.is_none());
    // Force the last write to fail after session processing. The entire
    // batch, including its side effects on active sessions, must roll back.
    sqlx::raw_sql(
        "UPDATE datafeed_ingestion SET ready=true;
        ALTER TABLE datafeed_messages ADD CONSTRAINT fail_test CHECK(false);",
    )
    .execute(&pool)
    .await?;
    assert!(drain().await.is_err());
    for table in [
        "controller_sessions",
        "session_activity_stats",
        "datafeed_messages",
        "datafeed_payloads",
    ] {
        assert_eq!(
            sqlx::query_scalar::<_, i64>(&format!("SELECT count(*) FROM {table}"))
                .fetch_one(&pool)
                .await?,
            0
        );
    }
    sqlx::query("ALTER TABLE datafeed_messages DROP CONSTRAINT fail_test")
        .execute(&pool)
        .await?;
    drain().await.unwrap();
    let counts: (i64, i64, i64, i64) = sqlx::query_as(
        "SELECT
        (SELECT count(*) FROM datafeed_messages),
        (SELECT count(*) FROM session_activity_stats),
        (SELECT count(*) FROM controller_sessions WHERE NOT is_active),
        (SELECT count(*) FROM datafeed_queue)",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(counts, (3, 2, 1, 0));

    sqlx::query(
        "INSERT INTO datafeed_queue(id,updated_at,payload)
        VALUES(uuidv7(),'2025-12-31T23:00:00Z',
        '{\"updatedAt\":\"2025-12-31T23:00:00Z\",\"controllers\":[]}')",
    )
    .execute(&pool)
    .await?;
    drain().await.unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM datafeed_messages WHERE stale_updated_at IS NOT NULL"
        )
        .fetch_one(&pool)
        .await?,
        1
    );
    assert_eq!(
        latest.read().last_processed,
        Some("2026-01-01T00:00:45Z".parse().unwrap())
    );
    Ok(())
}

#[sqlx::test(migrations = "../shared/migrations")]
#[ignore = "requires disposable PostgreSQL 18"]
async fn retains_source_json_with_new_fields_and_enum_values(
    pool: PgPool,
) -> Result<(), sqlx::Error> {
    let mut payload: serde_json::Value = serde_json::from_str(include_str!(
        "../../shared/tests/fixtures/controller-feed.json"
    ))
    .unwrap();
    let controller = &mut payload["controllers"][0];
    controller["role"] = serde_json::json!("FutureRole");
    controller["positions"][0]["starsData"]["extra"] = serde_json::json!({"new": true});
    sqlx::query(
        "INSERT INTO datafeed_queue(id,updated_at,payload)
         VALUES(uuidv7(), '2026-12-26T00:00:15.123456Z', $1)",
    )
    .bind(&payload)
    .execute(&pool)
    .await?;
    process_pending_datafeeds(
        &pool,
        &RwLock::new(ProcessorStatus::default()),
        10,
        &Metrics::default(),
    )
    .await
    .unwrap();
    let (bytes, callsign, rating): (Vec<u8>, String, String) = sqlx::query_as(
        "SELECT p.payload_compressed, c.connected_callsign, c.user_rating::text
         FROM datafeed_payloads p JOIN datafeed_messages m ON m.payload_id = p.id
         JOIN controller_sessions c ON c.start_time = p.updated_at WHERE c.is_active",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(callsign, "TEST_APP");
    assert_eq!(rating, "controller1");
    let decoded = zstd::decode_all(bytes.as_slice()).unwrap();
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&decoded).unwrap(),
        payload
    );
    Ok(())
}
