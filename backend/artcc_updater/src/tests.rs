use super::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

fn fixture(id: &str) -> Value {
    json!({
        "id": id, "lastUpdatedAt": "2026-12-26T01:00:00Z",
        "facility": {
            "id": id, "type": "Artcc", "name": id, "childFacilities": [],
            "positions": [{
                "id": format!("{id}-1"), "name": "Center", "starred": false,
                "callsign": "TEST_CTR", "radioName": "Center", "frequency": 123450000,
                "shortName": null, "transceiverIds": ["R1", "R2"]
            }],
            "eramConfiguration": {"sectors": [{"sectorId": 10}]}
        },
        "airspaceConfigurations": [{"isPublished": false}],
        "futureField": {"point": [37.62131234567891, -122.379], "label": "Δ"}
    })
}

fn parse(roots: &[Value]) -> Vec<archive::Configuration> {
    archive::parse(&serde_json::to_vec(roots).unwrap()).unwrap()
}

#[test]
fn reject_invalid_batches() {
    for invalid in [
        json!([]),
        json!([fixture("ZOA"), fixture("ZOA")]),
        json!([fixture("ZOA"), {}]),
        json!([fixture("")]),
    ] {
        assert!(archive::parse(&serde_json::to_vec(&invalid).unwrap()).is_err());
    }
}

#[sqlx::test(migrations = "../shared/migrations")]
#[ignore = "requires disposable PostgreSQL 18"]
async fn baseline_changes_and_reversions(pool: sqlx::PgPool) -> Result<(), AppError> {
    // Simulate an upgrade with an existing directory already at the source timestamp.
    sqlx::query(
        "INSERT INTO facilities(id,facility_type,root_artcc_id,name,last_updated_at)
                 VALUES ('ZOA','Artcc','ZOA','Existing','2026-12-26T01:00:00Z')",
    )
    .execute(&pool)
    .await?;
    let roots = [fixture("ZOA"), fixture("ZLA")];
    let initial = parse(&roots);
    let (first, second) = tokio::join!(
        process_artccs(&pool, &initial),
        process_artccs(&pool, &initial)
    );
    assert_eq!(first? + second?, 2);
    let name: String = sqlx::query_scalar("SELECT name FROM facilities WHERE id='ZOA'")
        .fetch_one(&pool)
        .await?;
    assert_eq!(name, "Existing");
    let (payload, size, digest): (Vec<u8>, i32, Vec<u8>) = sqlx::query_as(
        "SELECT payload_compressed, original_size_bytes, content_hash FROM artcc_configuration_snapshots
         WHERE artcc_id='ZOA' AND compression_algo='zstd' AND source_updated_at='2026-12-26T01:00:00Z'")
        .fetch_one(&pool).await?;
    let decoded = zstd::decode_all(payload.as_slice())?;
    assert_eq!(decoded.len(), size as usize);
    assert_eq!(Sha256::digest(&decoded).to_vec(), digest);
    assert_eq!(serde_json::from_slice::<Value>(&decoded)?, roots[0]);

    // Whitespace, reordered keys and a reversed list of ARTCCs must not add snapshots.
    let reordered = format!(
        r#"[ {}, {{"lastUpdatedAt":"2026-12-26T01:00:00Z","id":"ZOA",
                    "futureField":{}, "facility":{}, "airspaceConfigurations":{}}} ]"#,
        roots[1], roots[0]["futureField"], roots[0]["facility"], roots[0]["airspaceConfigurations"]
    );
    assert_eq!(
        process_artccs(&pool, &archive::parse(reordered.as_bytes())?).await?,
        0
    );

    let mut changed = roots.clone();
    changed[0]["airspaceConfigurations"][0]["isPublished"] = json!(true);
    assert_eq!(process_artccs(&pool, &parse(&changed)).await?, 1);
    assert_eq!(process_artccs(&pool, &initial).await?, 1);
    changed[1]["lastUpdatedAt"] = json!("2026-12-27T00:00:00Z");
    changed[1]["facility"]["name"] = json!("Los Angeles");
    assert_eq!(process_artccs(&pool, &parse(&changed[1..])).await?, 1);
    let name: String = sqlx::query_scalar("SELECT name FROM facilities WHERE id='ZLA'")
        .fetch_one(&pool)
        .await?;
    assert_eq!(name, "Los Angeles");
    let counts: Vec<i64> = sqlx::query_scalar(
        "SELECT count(*) FROM artcc_configuration_snapshots GROUP BY artcc_id ORDER BY artcc_id",
    )
    .fetch_all(&pool)
    .await?;
    assert_eq!(counts, [2, 3]);
    Ok(())
}

#[sqlx::test(migrations = "../shared/migrations")]
#[ignore = "requires disposable PostgreSQL 18"]
async fn failed_directory_write_rolls_back_archive(pool: sqlx::PgPool) -> Result<(), AppError> {
    let initial = parse(&[fixture("ZOA")]);
    sqlx::query("ALTER TABLE facility_positions ADD CONSTRAINT fail_test CHECK(false)")
        .execute(&pool)
        .await?;
    assert!(matches!(
        process_artccs(&pool, &initial).await,
        Err(AppError::Db(_))
    ));
    let counts: (i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM artcc_configuration_snapshots),
                                        (SELECT count(*) FROM facilities)",
    )
    .fetch_one(&pool)
    .await?;
    assert_eq!(counts, (0, 0));
    sqlx::query("ALTER TABLE facility_positions DROP CONSTRAINT fail_test")
        .execute(&pool)
        .await?;
    assert_eq!(process_artccs(&pool, &initial).await?, 1);
    Ok(())
}
