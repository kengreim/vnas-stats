mod daily;
#[warn(clippy::pedantic)]
mod database;
mod enrichment;
mod error;
mod helpers;
mod logging;
mod metrics;
mod schema;

use crate::database::queries::{
    complete_controller_sessions, delete_queued_datafeed, fetch_datafeed_batch,
    insert_controller_session, insert_datafeed_message, insert_session_activity_stats,
    record_older_poll, update_active_controller_session, update_callsign_session_last_seen,
    update_position_session_last_seen, upsert_datafeed_payload,
};
use crate::error::{BacklogProcessingError, PayloadProcessingError, ProcessorMainError};
use crate::helpers::ControllerCloseReason;
use crate::helpers::{
    ActiveState, ControllerAction, ParsedController, ensure_callsign_session,
    ensure_position_session, finalize_callsign_sessions, finalize_position_sessions,
    load_active_state, login_times_match, parse_controller_parts,
};
use crate::logging::debug_log_sessions_changes;
use crate::metrics::Metrics;
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::get;
use chrono::{DateTime, Utc};
use opentelemetry::KeyValue;
use parking_lot::RwLock;
use shared::error::InitializationError;
use shared::vnas::datafeed::DatafeedRoot;
use shared::{init_tracing_and_oltp, initialize_db, load_config, shutdown_listener};
use sqlx::postgres::PgListener;
use sqlx::{Pool, Postgres};
use std::collections::HashSet;
use std::sync::Arc;
use tokio::net::TcpListener;
use tokio::time::{Duration, sleep};
use tokio_util::sync::CancellationToken;
use tracing::{Level, debug, event_enabled, info, instrument, trace, warn};
use uuid::Uuid;

#[tokio::main]
async fn main() -> Result<(), ProcessorMainError> {
    if let Some(command) = std::env::args().nth(1) {
        if command != "backfill-sessions" || std::env::args().len() != 2 {
            return Err(
                std::io::Error::other("usage: datafeed_processor [backfill-sessions]").into(),
            );
        }
        let config = load_config().map_err(InitializationError::from)?;
        let pool = initialize_db(&config.postgres).await?;
        return enrichment::backfill::run(&pool)
            .await
            .map_err(ProcessorMainError::Backfill);
    }
    let (tracer_provider, meter_provider) = init_tracing_and_oltp("datafeed_processor")?;

    // Set up config
    let config = load_config().map_err(InitializationError::from)?;

    // Only this service owns the shared schema. Migrate before starting any tasks.
    let db_pool = initialize_db(&config.postgres).await?;
    sqlx::migrate!("../shared/migrations").run(&db_pool).await?;

    // Arm before the very first backlog check, even if the fetcher has
    // never connected. Once enabled, the fence survives service restarts.
    if std::env::var("VNAS_R2_ROLE").as_deref() == Ok("primary") {
        sqlx::query("UPDATE datafeed_ingestion SET enabled=true WHERE NOT enabled")
            .execute(&db_pool)
            .await
            .map_err(BacklogProcessingError::from)?;
    }

    // Arc for state for health check endpoint
    let status = Arc::new(RwLock::new(ProcessorStatus::default()));

    // Cancellation token shared across tasks; listener cancels on SIGINT/SIGTERM.
    let shutdown_token = CancellationToken::new();

    // Spawn listener, axum (health check endpoint) and datafeed processor tasks
    let mut signal_handle = tokio::spawn(shutdown_listener(Some(shutdown_token.clone())));
    let mut axum_handle = tokio::spawn(run_health_server(
        Arc::clone(&status),
        shutdown_token.clone(),
    ));
    let daily_handle = tokio::spawn(daily::run(db_pool.clone()));
    let mut processor_handle = tokio::spawn(run_datafeed_processing_loop(
        db_pool,
        Arc::clone(&status),
        shutdown_token.clone(),
    ));

    let mut first_err: Option<ProcessorMainError> = None;
    let mut axum_done = false;
    let mut processor_done = false;

    tokio::select! {
        res = &mut axum_handle => {
            info!(name: "axum.completed", "axum task completed first, propagating cancellation token to other tasks");
            axum_done = true;
            shutdown_token.cancel();
            match res {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                     warn!(name: "axum.completed", error = ?e, "axum task completed due to error");
                    first_err.get_or_insert(e.into());
                }
                Err(join) => {
                     warn!(name: "axum.completed", error = ?join, "axum task completed due to error");
                    first_err.get_or_insert(join.into());
                }
            }
        }
        res = &mut processor_handle => {
            info!(name: "processor.completed", "processor task completed first, propagating cancellation token to other tasks");
            processor_done = true;
            shutdown_token.cancel();
            match res {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    warn!(name: "processor.completed", error = ?e, "processor task completed due to error");
                    first_err.get_or_insert(e);
                }
                Err(join) => {
                    warn!(name: "processor.completed", error = ?join, "processor task completed due to error");
                    first_err.get_or_insert(join.into());
                }
            }
        }
        res = &mut signal_handle => {
            info!(name: "listener.completed", "SIGINT/SIGTERM listener task completed first, propagating cancellation token to other tasks");
            shutdown_token.cancel();
            if let Err(join) = res {
                warn!(name: "listener.completed", error = ?join, "error with SIGINT/SIGTERM listener task");
                first_err.get_or_insert(join.into());
            }
        }
    }

    daily_handle.abort();
    if let Err(error) = daily_handle.await
        && !error.is_cancelled()
    {
        warn!(?error, "daily statistics task stopped unexpectedly");
    }

    if !axum_done {
        info!(name:"axum.completion.awaiting", "awaiting completion of axum task");
        match axum_handle.await {
            Ok(Ok(())) => {
                info!(name: "axum.completed", "axum task completed successfully");
            }
            Ok(Err(e)) => {
                info!(name: "axum.completed", error = ?e, "axum task completed with error");
                first_err.get_or_insert(e.into());
            }
            Err(join) => {
                info!(name: "axum.completed", error = ?join, "axum task completed with error");
                first_err.get_or_insert(join.into());
            }
        }
    }
    if !processor_done {
        info!(name: "processor.completion.awaiting", "awaiting completion of processor task");
        match processor_handle.await {
            Ok(Ok(())) => {
                info!(name: "processor.completed", "processor task completed successfully");
            }
            Ok(Err(e)) => {
                info!(name: "processor.completed", error = ?e, "processor task completed with error");
                first_err.get_or_insert(e);
            }
            Err(join) => {
                info!(name: "processor.completed", error = ?join, "processor task completed with error");
                first_err.get_or_insert(join.into());
            }
        }
    }

    if let Err(e) = tracer_provider.shutdown() {
        eprintln!("failed to shut down tracer provider: {e:?}");
    }

    if let Err(e) = meter_provider.shutdown() {
        eprintln!("failed to shut down tracer provider: {e:?}");
    }

    if let Some(err) = first_err {
        Err(err)
    } else {
        Ok(())
    }
}

#[derive(Default)]
struct ProcessorStatus {
    waiting: bool,
    last_processed: Option<DateTime<Utc>>,
}

type Status = Arc<RwLock<ProcessorStatus>>;

async fn run_health_server(
    status: Status,
    shutdown: CancellationToken,
) -> Result<(), std::io::Error> {
    info!(name: "axum.initialized", "starting axum health server");
    let app = Router::new()
        .route("/health", get(health_check))
        .with_state(status);
    let listener = TcpListener::bind("127.0.0.1:3000").await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown.cancelled_owned())
        .await?;

    Ok(())
}

async fn health_check(State(state): State<Status>) -> impl IntoResponse {
    let status = state.read();
    let msg = if status.waiting {
        "Waiting for primary fetcher reconciliation".into()
    } else if let Some(timestamp) = status.last_processed {
        format!("Last processed datafeed updated_at: {timestamp}")
    } else {
        "No datafeeds processed yet".into()
    };

    (StatusCode::OK, msg)
}

async fn run_datafeed_processing_loop(
    db_pool: Pool<Postgres>,
    status: Status,
    shutdown: CancellationToken,
) -> Result<(), ProcessorMainError> {
    // Initialize metrics
    let metrics = Metrics::default();

    // Listen for new datafeeds
    let mut listener = PgListener::connect_with(&db_pool)
        .await
        .map_err(InitializationError::from)?;
    listener
        .listen("datafeed_queue")
        .await
        .map_err(InitializationError::from)?;
    info!(name:"datafeed_loop.listener.started", "listening for new datafeeds via Postgres NOTIFY");

    // Subscribe before draining. A timer also covers lost notifications
    // across reconnects and changes to the recovery fence.
    loop {
        process_pending_datafeeds(&db_pool, &status, 10, &metrics).await?;
        tokio::select! {
            _ = shutdown.cancelled() => break,
            () = sleep(Duration::from_secs(5)) => {},
            recv = listener.recv() => {
                if let Err(e) = recv {
                    warn!(error = ?e, "error receiving Postgres notification");
                    sleep(Duration::from_secs(1)).await;
                }
            }
        }
    }

    Ok(())
}

#[instrument(skip(pool, status, metrics))]
async fn process_pending_datafeeds(
    pool: &Pool<Postgres>,
    status: &RwLock<ProcessorStatus>,
    limit: i64,
    metrics: &Metrics,
) -> Result<(), BacklogProcessingError> {
    loop {
        let mut tx = pool.begin().await.map_err(BacklogProcessingError::from)?;
        if !shared::ingestion::may_process(&mut tx).await? {
            tx.commit().await?;
            if !status.read().waiting {
                status.write().waiting = true;
                info!("waiting for primary fetcher reconciliation");
            }
            break;
        }
        if status.read().waiting {
            status.write().waiting = false;
            info!("primary ready, resuming queue processing");
        }
        let messages = fetch_datafeed_batch(&mut *tx, limit).await?;

        if messages.is_empty() {
            tx.commit().await?;
            break;
        }

        let mut high_water: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT max(updated_at) FROM datafeed_payloads")
                .fetch_one(&mut *tx)
                .await?;
        let mut quarantined = Vec::new();
        for message in messages {
            let parsed = schema::decode(&message.payload);
            let mut datafeed_root = match parsed {
                Ok(root) => root,
                Err(e) => {
                    tx.rollback().await?;
                    return Err(PayloadProcessingError::Deserialize(e).into());
                }
            };

            if datafeed_root.updated_at.timestamp_micros() != message.updated_at.timestamp_micros()
            {
                return Err(BacklogProcessingError::TimestampMismatch(message.id));
            }
            // PostgreSQL stores microseconds. Normalize before serializing
            // assignment timestamps as JSON to avoid rounding sub-microseconds.
            datafeed_root.updated_at = message.updated_at;
            // Upsert payload; if not inserted (already seen), skip session processing.
            // A late poll still counts as a check. Only versions already
            // applied to sessions may refer to the normal payload archive.
            if let Some(last) = high_water.filter(|last| message.updated_at < *last) {
                if record_older_poll(tx.as_mut(), &message, last).await? {
                    quarantined.push((message.id, message.created_at, message.updated_at, last));
                }
                delete_queued_datafeed(tx.as_mut(), message.id).await?;
                continue;
            }

            let (payload_id, new_payload) =
                upsert_datafeed_payload(tx.as_mut(), &message, &metrics.datafeeds).await?;

            if new_payload {
                if high_water.is_some_and(|last| message.updated_at <= last) {
                    return Err(BacklogProcessingError::OutOfOrder(message.id));
                }
                high_water = Some(message.updated_at);
                debug!(name: "datafeed.inspected.found_new", updated_at = ?datafeed_root.updated_at, "new datafeed update received");
                if let Err(e) = process_datafeed_payload(&mut tx, &datafeed_root, metrics).await {
                    tx.rollback().await?;
                    return Err(e.into());
                }
            } else {
                trace!(
                    name: "datafeed.inspected.found_duplicate",
                    updated_at = ?datafeed_root.updated_at,
                    "skipping processing; datafeed already processed"
                );
            }

            insert_datafeed_message(
                tx.as_mut(),
                message.id,
                payload_id,
                message.created_at,
                Utc::now(),
            )
            .await?;
            delete_queued_datafeed(tx.as_mut(), message.id).await?;
        }

        tx.commit().await.map_err(BacklogProcessingError::from)?;
        status.write().last_processed = high_water;
        for (queue_id, captured_at, updated_at, high_water) in quarantined {
            warn!(
                name: "datafeed.stale_version",
                %queue_id, %captured_at, %updated_at, %high_water,
                "archived stale datafeed without changing sessions"
            );
        }
    }

    Ok(())
}

#[instrument(skip(tx, datafeed, metrics))]
async fn process_datafeed_payload(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    datafeed: &DatafeedRoot,
    metrics: &Metrics,
) -> Result<(), PayloadProcessingError> {
    let mut existing_state = load_active_state(tx).await?;
    let ActiveState {
        active_by_cid: existing_active_by_cid,
        active_callsign_sessions: existing_active_callsign_sessions,
        active_callsign_sessions_map: existing_active_callsign_sessions_map,
        active_position_sessions: existing_active_position_sessions,
    } = &mut existing_state;
    let mut active_controller_session_ids: HashSet<Uuid> = HashSet::new();
    let mut active_callsign_ids: HashSet<Uuid> = HashSet::new();
    let mut active_position_ids: HashSet<String> = HashSet::new();
    let mut new_callsign_session_ids: HashSet<Uuid> = HashSet::new();
    let mut new_position_session_ids: HashSet<Uuid> = HashSet::new();
    let mut controller_actions: Vec<ControllerAction> = Vec::new();

    // First pass: only handle Controller-Position Sessions (i.e., a session with the unique combination
    // of a CID, primary position ID and loging time)
    for controller in &datafeed.controllers {
        let ParsedController {
            cid,
            prefix,
            suffix,
            position_id,
        } = match parse_controller_parts(controller) {
            Ok(parts) => parts,
            Err(e) => {
                warn!(
                    name: "datafeed.processed.controller.parsed",
                    error = ?e,
                    callsign = controller.vatsim_data.callsign,
                    cid = controller.vatsim_data.cid,
                    "skipping controller with invalid identifiers"
                );
                continue;
            }
        };

        if controller.is_active {
            trace!(
                name: "datafeed.processed.controller.found_active",
                cid = cid,
                prefix = prefix,
                suffix = suffix,
                position_id = position_id,
                "controller in datafeed is active, starting processing"
            );
            if let Some(existing) = existing_active_by_cid.remove(&cid) {
                if login_times_match(&existing.login_time, &controller.login_time)
                    && existing.position_id == position_id
                {
                    trace!(
                        name: "datafeed.processed.controller.found_previously_active",
                        "controller was previously tracked and has same login time, position_id and callsign"
                    );
                    controller_actions.push(ControllerAction::UpdateExisting {
                        enriched: existing.enriched,
                        session_id: existing.controller_session_id,
                        controller: controller.clone(),
                        callsign_session_id: existing.callsign_session_id,
                        position_session_id: existing.position_session_id,
                    });
                    active_callsign_ids.insert(existing.callsign_session_id);
                    active_position_ids.insert(existing.position_id);
                } else {
                    trace!(
                        name: "datafeed.processed.controller.found_previously_active.session_or_time_mismatched",
                        current_position_id = position_id,
                        existing_position_id = existing.position_id,
                        current_login_time = ?controller.login_time,
                        existing_login_time = ?existing.login_time,
                        "one of position ID or login_time does not match existing values, closing existing controller session and starting new"
                    );
                    controller_actions.push(ControllerAction::Close {
                        session_id: existing.controller_session_id,
                        cid,
                        callsign_session_id: existing.callsign_session_id,
                        position_session_id: existing.position_session_id,
                        connected_callsign: existing.connected_callsign,
                        reason: ControllerCloseReason::changed(&existing.login_time, controller),
                    });
                    controller_actions.push(ControllerAction::CreateNew {
                        controller: controller.clone(),
                        callsign_key: (prefix.to_string(), suffix.to_string()),
                        position_id: position_id.clone(),
                        cid,
                    });
                }
            } else {
                trace!(
                    name: "datafeed.processed.controller.found_new",
                    "controller was not previously tracked, creating new session"
                );
                controller_actions.push(ControllerAction::CreateNew {
                    controller: controller.clone(),
                    callsign_key: (prefix.to_string(), suffix.to_string()),
                    position_id: position_id.clone(),
                    cid,
                });
            }
        } else if let Some(existing) = existing_active_by_cid.remove(&cid) {
            trace!(
                name: "datafeed.processed.controller.found_inactive",
                cid = cid,
                prefix = prefix,
                suffix = suffix,
                position_id = position_id,
                exisiting_controller_session_id = %existing.controller_session_id,
                "tracked controller is still in the datafeed but no longer active, closing session"
            );
            controller_actions.push(ControllerAction::Close {
                session_id: existing.controller_session_id,
                cid,
                callsign_session_id: existing.callsign_session_id,
                position_session_id: existing.position_session_id,
                connected_callsign: existing.connected_callsign,
                reason: ControllerCloseReason::DeactivatedPosition,
            });
        }
    }

    if event_enabled!(Level::TRACE) {
        let remaining_to_close = existing_active_by_cid.values().collect::<Vec<_>>();
        for missing in &remaining_to_close {
            trace!(
                name: "datafeed.processed.controller.missing_from_datafeed",
                controller = ?missing, "previously tracked controller no longer seen in datafeed");
        }
    }

    controller_actions.extend(existing_active_by_cid.iter_mut().map(|(cid, state)| {
        ControllerAction::Close {
            session_id: state.controller_session_id,
            cid: *cid,
            callsign_session_id: state.callsign_session_id,
            position_session_id: state.position_session_id,
            connected_callsign: state.connected_callsign.clone(),
            reason: ControllerCloseReason::MissingFromDatafeed,
        }
    }));

    // Second pass: Close controller sessions first to avoid unique constraint conflicts
    let mut assignments = enrichment::Timeline::load(tx.as_mut()).await?;
    let (close_controller_session_ids, reasons): (Vec<_>, Vec<_>) = controller_actions
        .iter()
        .filter_map(|action| match action {
            ControllerAction::Close {
                session_id, reason, ..
            } => {
                assignments.close(*session_id, datafeed.updated_at);
                Some((*session_id, reason.as_str()))
            }
            _ => None,
        })
        .unzip();

    if !close_controller_session_ids.is_empty() {
        let _ = complete_controller_sessions(
            &mut **tx,
            &close_controller_session_ids,
            &reasons,
            datafeed.updated_at,
        )
        .await?;
    }

    // Now, handle updates and inserts (any matches on Close do nothing)
    for action in &controller_actions {
        match action {
            ControllerAction::UpdateExisting {
                enriched,
                session_id,
                controller,
                callsign_session_id,
                position_session_id,
            } => {
                update_callsign_session_last_seen(
                    tx.as_mut(),
                    *callsign_session_id,
                    datafeed.updated_at,
                )
                .await?;
                update_position_session_last_seen(
                    tx.as_mut(),
                    *position_session_id,
                    datafeed.updated_at,
                )
                .await?;
                update_active_controller_session(
                    tx.as_mut(),
                    *session_id,
                    controller,
                    datafeed.updated_at,
                )
                .await?;
                // Carry-ins from before rollout are replayed in full once closed.
                if *enriched {
                    assignments.observe(*session_id, controller, datafeed.updated_at);
                }
                active_controller_session_ids.insert(*session_id);
                active_callsign_ids.insert(*callsign_session_id);
                active_position_ids.insert(controller.primary_position_id.clone());
            }
            ControllerAction::CreateNew {
                controller,
                callsign_key,
                position_id,
                cid,
            } => {
                let (callsign_session_id, callsign_created) = ensure_callsign_session(
                    tx,
                    existing_active_callsign_sessions_map,
                    callsign_key,
                    datafeed.updated_at,
                )
                .await?;
                if callsign_created {
                    new_callsign_session_ids.insert(callsign_session_id);
                }

                let (position_session_id, position_created) = ensure_position_session(
                    tx,
                    existing_active_position_sessions,
                    position_id,
                    datafeed.updated_at,
                )
                .await?;
                if position_created {
                    new_position_session_ids.insert(position_session_id);
                }

                let controller_session_id = insert_controller_session(
                    tx.as_mut(),
                    controller,
                    *cid,
                    datafeed.updated_at,
                    callsign_session_id,
                    position_session_id,
                )
                .await?;
                assignments.observe(controller_session_id, controller, datafeed.updated_at);
                active_controller_session_ids.insert(controller_session_id);
                active_callsign_ids.insert(callsign_session_id);
                active_position_ids.insert(position_id.to_string());
            }
            // Handled close actions before this loop
            ControllerAction::Close { .. } => {}
        }
    }
    assignments
        .save_live(tx.as_mut(), datafeed.updated_at)
        .await?;
    trace!(name: "datafeed.processed.controllers.completed", "completed processing controller sessions");

    let closed_callsign_session_ids = finalize_callsign_sessions(
        tx,
        existing_active_callsign_sessions,
        &active_callsign_ids,
        datafeed.updated_at,
    )
    .await?;
    trace!(name: "datafeed.processed.callsigns.completed", "completed processing callsign sessions");

    let closed_position_session_ids = finalize_position_sessions(
        tx,
        existing_active_position_sessions,
        &active_position_ids,
        datafeed.updated_at,
    )
    .await?;
    trace!(name: "datafeed.processed.positions.completed", "completed processing position sessions");

    insert_session_activity_stats(
        tx.as_mut(),
        datafeed.updated_at,
        active_controller_session_ids.len() as i64,
        active_callsign_ids.len() as i64,
        active_position_ids.len() as i64,
    )
    .await?;

    // Note: this function will only return if log level is DEBUG or TRACE, otherwise it returns
    // immediately
    debug_log_sessions_changes(
        tx,
        &controller_actions,
        &new_callsign_session_ids,
        &new_position_session_ids,
        &closed_callsign_session_ids,
        &closed_position_session_ids,
    )
    .await?;

    let metrics_key = [KeyValue::new("updated_at", datafeed.updated_at.to_string())];
    metrics.datafeeds.processed.add(1, &metrics_key);
    metrics
        .active
        .controllers
        .record(active_controller_session_ids.len() as u64, &metrics_key);
    metrics
        .active
        .callsigns
        .record(active_callsign_ids.len() as u64, &metrics_key);
    metrics
        .active
        .positions
        .record(active_position_ids.len() as u64, &metrics_key);

    Ok(())
}

#[cfg(test)]
mod recovery_test;

#[cfg(test)]
mod stale_test;
