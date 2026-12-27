use super::AppError;
use chrono::{DateTime, Utc};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use shared::vnas::api::minimal::ArtccRoot;
use sqlx::PgConnection;
use std::collections::{HashMap, HashSet};

pub struct Configuration {
    pub directory: ArtccRoot,
    json: Vec<u8>,
    hash: [u8; 32],
}

pub fn parse(bytes: &[u8]) -> Result<Vec<Configuration>, AppError> {
    let roots: Vec<serde_json::Value> = serde_json::from_slice(bytes)?;
    let mut ids = HashSet::new();
    if roots.is_empty() {
        return Err(AppError::InvalidRoots);
    }
    roots
        .into_iter()
        .map(|mut root| {
            // Keep every property, including future fields outside the minimal DTO.
            // Ignore object key order and whitespace, but preserve array order.
            root.sort_all_objects();
            let directory = ArtccRoot::deserialize(&root)?;
            if directory.id.is_empty() || !ids.insert(directory.id.clone()) {
                return Err(AppError::InvalidRoots);
            }
            crate::schema::check(&root, &directory.id);
            let json = serde_json::to_vec(&root)?;
            let hash = Sha256::digest(&json).into();
            Ok(Configuration {
                directory,
                json,
                hash,
            })
        })
        .collect()
}

pub async fn record(
    conn: &mut PgConnection,
    configurations: &[Configuration],
) -> Result<usize, AppError> {
    // Serialize concurrent /update requests before reading either the archive
    // or the directory. The next statement sees the previous writer's commit.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('vnas.artcc_updater', 0))")
        .execute(&mut *conn)
        .await?;
    let captured_at: DateTime<Utc> = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(&mut *conn)
        .await?;
    let latest: HashMap<String, Vec<u8>> = sqlx::query_as::<_, (String, Vec<u8>)>(
        "SELECT DISTINCT ON (artcc_id) artcc_id, content_hash
         FROM artcc_configuration_snapshots
         ORDER BY artcc_id, captured_at DESC, id DESC",
    )
    .fetch_all(&mut *conn)
    .await?
    .into_iter()
    .collect();

    let mut inserted = 0;
    for config in configurations {
        let root = &config.directory;
        if latest
            .get(&root.id)
            .is_some_and(|hash| hash == &config.hash)
        {
            continue;
        }
        let compressed = zstd::encode_all(config.json.as_slice(), 3)?;
        sqlx::query(
            "INSERT INTO artcc_configuration_snapshots
             (artcc_id, source_updated_at, captured_at, content_hash, payload_compressed, original_size_bytes)
             VALUES ($1, $2, $3, $4, $5, $6)",
        )
        .bind(&root.id)
        .bind(root.last_updated_at)
        .bind(captured_at)
        .bind(config.hash.as_slice())
        .bind(compressed)
        .bind(i32::try_from(config.json.len())?)
        .execute(&mut *conn)
        .await?;
        inserted += 1;
    }
    Ok(inserted)
}
