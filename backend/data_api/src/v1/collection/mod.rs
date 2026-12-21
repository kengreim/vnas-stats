//! Public snapshots. Keep the inexpensive live checks independent of the history scan.
use crate::state::Db;
use crate::v1::error::ApiError;
use axum::{
    Extension, Json, Router, extract::State, http::header, response::IntoResponse, routing::get,
};
use serde_json::Value;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;
use tracing::warn;

// Match the default recovery trigger. Use a consistent definition even for
// history recorded before the recovery audit existed.
const GAP_SECONDS: i32 = 65;

#[derive(Clone)]
struct Snapshot {
    sql: &'static str,
    ttl: Duration,
    cached: Arc<Mutex<Option<Entry>>>,
}

struct Entry {
    expires: Instant,
    value: Option<Value>,
}

impl Snapshot {
    fn new(sql: &'static str, seconds: u64) -> Self {
        Self {
            sql,
            ttl: Duration::from_secs(seconds),
            cached: Default::default(),
        }
    }

    async fn read(&self, db: &Db) -> Result<Value, ApiError> {
        // One refresh per route per instance, even if many visitors arrive at once.
        let mut cached = self.cached.lock().await;
        let unavailable =
            || ApiError::ServiceUnavailable("collection statistics unavailable".into());
        if let Some(entry) = cached
            .as_ref()
            .filter(|entry| Instant::now() < entry.expires)
        {
            return entry.value.clone().ok_or_else(unavailable);
        }
        let value = sqlx::query_scalar::<_, Value>(self.sql)
            .bind(GAP_SECONDS)
            .fetch_one(&db.pool)
            .await
            .map_err(|error| warn!(?error, "collection query failed"))
            .ok();
        // Back off on failures without presenting an old snapshot as live.
        let ttl = if value.is_some() {
            self.ttl
        } else {
            Duration::from_secs(10)
        };
        *cached = Some(Entry {
            expires: Instant::now() + ttl,
            value: value.clone(),
        });
        value.ok_or_else(unavailable)
    }
}

async fn serve(
    State(db): State<Db>,
    Extension(snapshot): Extension<Snapshot>,
) -> Result<impl IntoResponse, ApiError> {
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(snapshot.read(&db).await?),
    ))
}

pub fn router() -> Router<Db> {
    Router::new()
        .route(
            "/status",
            get(serve).layer(Extension(Snapshot::new(include_str!("status.sql"), 5))),
        )
        .route(
            "/history",
            get(serve).layer(Extension(Snapshot::new(include_str!("history.sql"), 600))),
        )
}
