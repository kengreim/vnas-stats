//! Deliver critical recoveries from the committed audit table. Never let an
//! unavailable webhook hold the queue lock, or log a secret webhook URL.
use anyhow::{Result, ensure};
use chrono::{DateTime, Utc};
use reqwest::{Client, Url};
use sqlx::{PgPool, postgres::PgPoolOptions};
use std::{env, time::Duration};
use tokio::time::sleep;
use tracing::{error, warn};
use uuid::Uuid;

#[derive(sqlx::FromRow)]
struct Alert {
    id: Uuid,
    gap_start: DateTime<Utc>,
    gap_end: DateTime<Utc>,
    largest_gap_us: i64,
    recovered_count: i32,
}

pub(super) async fn send_next(pool: &PgPool, client: &Client, url: &Url) -> Result<()> {
    // Claim before sending. Recover a claim after a minute if the process dies.
    let alert: Option<Alert> = sqlx::query_as(
        "UPDATE datafeed_recoveries SET webhook_attempt_at=clock_timestamp()
         WHERE id=(SELECT id FROM datafeed_recoveries
           WHERE severity='critical' AND webhook_sent_at IS NULL
             AND (webhook_attempt_at IS NULL OR webhook_attempt_at < now()-interval '1 minute')
           ORDER BY published_at FOR UPDATE SKIP LOCKED LIMIT 1)
         RETURNING id, gap_start, gap_end, largest_gap_us, recovered_count",
    )
    .fetch_optional(pool)
    .await?;
    let Some(alert) = alert else {
        return Ok(());
    };
    let content = format!(
        "Critical vNAS datafeed gap from {} to {}. Recovered {} polls. Largest remaining interval {} ms. Processing resumed. Recovery ID {}",
        alert.gap_start,
        alert.gap_end,
        alert.recovered_count,
        alert.largest_gap_us / 1000,
        alert.id
    );
    let response = client
        .post(url.clone())
        .json(&serde_json::json!({"content": content}))
        .send()
        .await
        .map_err(reqwest::Error::without_url)?;
    ensure!(
        response.status().is_success(),
        "alert rejected with HTTP {}",
        response.status()
    );
    sqlx::query("UPDATE datafeed_recoveries SET webhook_sent_at=clock_timestamp() WHERE id=$1")
        .bind(alert.id)
        .execute(pool)
        .await?;
    Ok(())
}

pub(super) async fn run(database: Option<&str>) {
    let (Some(database), Ok(endpoint)) = (database, env::var("VNAS_R2_ALERT_WEBHOOK_URL")) else {
        return;
    };
    let Ok(url) = Url::parse(&endpoint) else {
        error!("invalid recovery alert webhook URL");
        return;
    };
    if url.scheme() != "https" {
        error!("recovery alert webhook requires HTTPS");
        return;
    }
    let Ok(client) = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(10))
        .build()
    else {
        error!("failed to initialize recovery alert client");
        return;
    };
    let Ok(pool) = PgPoolOptions::new()
        .max_connections(1)
        .connect_lazy(database)
    else {
        error!("failed to initialize recovery alert database connection");
        return;
    };
    loop {
        if let Err(err) = send_next(&pool, &client, &url).await {
            warn!(%err, "critical recovery notification pending, will retry");
        }
        sleep(Duration::from_secs(15)).await;
    }
}
