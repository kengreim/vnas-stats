# Production polling with an independent R2 backup

## Implementation plan and invariants

1. Run the existing fetcher image in two optional roles. Production still polls vNAS directly. A single backup instance on agents independently polls vNAS and uploads compressed polls to a private R2 prefix. Keep the older one-minute Cloudflare Worker separate. It doesn't provide the cadence or ordering guarantee used here.
2. Persist each successful poll on a local volume before delivery. Use the UTC capture time for gap detection and a stable UUID for retries. Preserve repeated versions for poll history. Each role has its own volume and retries in capture order, including after restart. Losing a volume or an HTTP request can still lose a poll.
3. Let the processor migrate first. Block queue consumption before the first batch and between batches until the primary owns a dedicated PostgreSQL session and has completed reconciliation. Serialize processors and primary transitions on a singleton row. A second primary must never publish. Disconnects release the primary lock. A stale readiness flag alone cannot authorize processing.
4. Initialize the checkpoint from both pending and archived polls. Detect gaps between that checkpoint and local polls, including after PostgreSQL downtime without a process restart. Read R2 only for a gap. Require evidence the serial uploader advanced past the right boundary, validate the contents and spacing, and take only polls strictly inside the gap. Keep fetching while recovering.
5. Load recovered and live polls into a private temporary table. Atomically enqueue the complete set, advance the checkpoint, enable consumption and notify the processor. Delete acknowledged spool files only after commit. A failed attempt leaves the checkpoint untouched. A retry after a lost commit response skips acknowledged files.
6. Process versions by feed timestamp with deterministic ties. Apply only strictly newer versions to sessions. Record previously unseen older versions in the [stale feed archive](#stale-feed-versions). Commit payload storage, message history, any session and activity changes, and dequeue together.

## Configuration

For deployment on two VMs, the Docker upgrade, preflight checks and rollback, follow the **[Coolify deployment playbook](datafeed-coolify.md)**. The primary uses the existing Dockerfile with a read-only R2 key and persistent local volume. The backup runs the same image on another host using [Compose](../backend/compose.backup.yaml). The processor owns the [coordination](../backend/shared/migrations/20261219000000_datafeed_recovery.sql) and [recovery audit](../backend/shared/migrations/20261219010000_datafeed_recovery_audit.sql) migrations. No API, report, or frontend changes are required.

An unconfigured fresh database starts with recovery disabled. The primary and the processor with `VNAS_R2_ROLE=primary` each enable the gate. Once armed, the database remembers this across restarts. Omitting the setting cannot reopen consumption. A fresh database without history starts at its first local poll and does not import arbitrary bucket history.

The key format is `vnas-polls/v1/YYYY/MM/DD/HH/<UTC microseconds>-<UUID>.json.zst`. Each object contains `id`, `captured` and `payload`. The backup retries the same key after an uncertain PUT. Keep a single uploader and synchronized clocks. The completion check relies on strictly ordered uploads and [consistent bucket listings](https://developers.cloudflare.com/r2/reference/consistency/).

## During an outage

The processor starts, migrates and listens. Before every batch it locks the coordination row and checks readiness and live ownership. The primary locks that same row before claiming ownership. Losing the connection invalidates permission to consume even if the flag still says ready. An existing batch can finish before reconciliation starts. No batch can see private staging.

Production checks elapsed time when the next poll arrives. With 15-second polling, three missed polls usually put the next success about 60 seconds after the previous one. Four missed polls usually put it about 75 seconds later. The 65-second trigger allows for request latency.

| Default condition | Action |
| --- | --- |
| Production interval ≤ 65 seconds | Continue normally without an R2 lookup. |
| Production interval > 65 seconds | Close the gate, record detection and check R2. |
| Largest remaining interval ≤ 65 seconds | Publish the recovered and live polls with severity `ok`. |
| Largest remaining interval > 65 and ≤ 360 seconds | Record a `warning` and publish all available polls. |
| Largest remaining interval > 360 seconds | Record a `critical` alert and publish all available polls. |

`VNAS_R2_GAP_SECONDS` sets the trigger and warning threshold. `VNAS_R2_CRITICAL_GAP_SECONDS` sets critical severity. The default critical value is the greater of 360 and the configured trigger. Keep the trigger above the polling interval, the critical value at least as high as the trigger, and both at most 3600 seconds.

### Confirming the end of the recovery window

1. Find and validate a backup object captured at or after the first resumed live poll. The [R2 S3 API](https://developers.cloudflare.com/r2/api/s3/api/) supports listing after a key, so the upload can occur hours later. With one serial uploader, this establishes that earlier queued uploads have finished.
2. List all intervening UTC hours. Validate and stage every available object strictly between the production polls. Measure spacing between consecutive polls, including the two boundaries. If there are no objects inside a confirmed window, the entire interval counts as a remaining gap.
3. Stage buffered live polls and publish in one transaction. Duration alone never blocks release. A failed listing, a missing confirmation, a failed download, a corrupt object or conflicting versions in staging and the queue still block publication. A long outage with continuous backup coverage can recover with severity `ok`.

While waiting, the primary keeps saving live polls to its persistent volume and agents keeps uploading independently. Delivery retries every ten seconds. If the backup VM stays offline, processing can wait indefinitely for confirmation. Check disk space and restore the uploader. Expired objects and changes unseen by both collectors cannot be reconstructed.

The primary preserves capture time as `created_at`, independent of `updatedAt`. A poll arriving after the last staging scan goes into the next batch. The processor also checks every five seconds if a notification is missed.

## Stale feed versions

**Rollout in Coolify.** Redeploy the datafeed processor first and let it apply the [stale feed migration](../backend/shared/migrations/20261227010000_stale_datafeeds.sql). Verify that `SELECT to_regclass('public.datafeed_stale_payloads');` returns the table name. Then redeploy the primary fetcher. An older primary can still block delivery on a stale version. The backup, API and frontend need no changes. Keep the existing volumes and environment variables.

The processor compares each valid poll with the latest version already applied to sessions under the ingestion lock. This covers live polls, R2 recoveries and direct queue inserts. Capture time still determines collection gaps.

| Upstream timestamp | Result |
| --- | --- |
| First or strictly newer version | Apply the update and advance the latest version, including for an empty feed. |
| Previously applied timestamp | Record a repeat against the existing payload. |
| Older timestamp never applied | Keep the complete JSON in `datafeed_stale_payloads` and link the poll to it. Leave sessions, activity snapshots and the latest version unchanged. |

Each quarantined poll remains in `datafeed_messages` with a null `payload_id`, its `stale_updated_at` and the latest applied timestamp in `stale_high_water`. Count checks using the message table directly. The API counts these polls as checks and excludes them from updates. The regular payload archive used for historical session replay stays unchanged. No historical rows are rewritten.

The processor emits a structured `datafeed.stale_version` warning after commit for the first occurrence of each quarantined version. Repeats of that document share the same archive row. A different document at the same quarantined timestamp, malformed data or a mismatch between the queue and payload timestamps still requires investigation.

Inspect recent incidents without exposing controller data.

```sql
SELECT queue_id, enqueued_at AS captured_at, processed_at,
       stale_updated_at AS upstream_time, stale_high_water AS latest_applied,
       stale_high_water - stale_updated_at AS regression
FROM datafeed_messages
WHERE stale_updated_at IS NOT NULL
ORDER BY processed_at DESC LIMIT 20;
```

## Controller feed compatibility

The processor and both fetchers use the [same feed DTOs](../backend/shared/src/vnas/datafeed.rs). Redeploy all three to update validation, starting with the processor. The controller DTO update alone requires no new tables or configuration. Older snapshots can omit `positionShortName` and `assumedTcps`. A missing TCP list is unknown, while an empty list means the feed reported no assumed TCPs.

Additional JSON fields and new role, position type and facility type strings are accepted. The original JSON remains in the backup and PostgreSQL archives. Search processor logs for `unrecognized vNAS controller feed schema` and inspect `field` and `kind`. Warnings are limited to one per field path per process lifetime, up to 128 paths. They omit field values. Datafeed session calculations still use the primary position.

Both rating fields remain constrained by PostgreSQL's `user_rating` enum. A new rating or an incompatible change to a required field can still block feed validation. Check both fetchers for validation errors before assuming a backup can fill such a gap.

## Audit trail

`datafeed_recoveries` stores one record per pair of production poll boundaries. The first attempt records detection and subsequent attempts increment the same row. While `published_at` is null, the processor has no completed release for that window. On commit, the row records the observed backup timestamp, threshold settings, imported poll IDs and count, severity, maximum interval and every remaining interval over the trigger. Each remaining interval has UTC start and end times and a duration in microseconds. The table contains no payloads. The regular polling path adds no audit rows.

Run these queries against the vNAS database after an incident. Publication means the queue is available to process. The second query checks actual message history for the latest published recovery. During catch-up, pending polls can still be in the queue. After catch-up expect `archived = distinct_archived = expected` and `queued = 0`. A recovery with zero imported polls is valid.

```sql
SET TIME ZONE 'UTC';
SELECT id, gap_start, gap_end, gap_end-gap_start AS production_interval,
       detected_at, last_attempt_at, attempts, published_at, backup_through,
       trigger_seconds, critical_seconds, severity, recovered_count,
       largest_gap_us / 1000000.0 AS largest_seconds, remaining_gaps,
       webhook_attempt_at, webhook_sent_at
FROM datafeed_recoveries ORDER BY detected_at DESC LIMIT 10;

WITH latest AS (
    SELECT id, recovered_count, recovered_poll_ids
    FROM datafeed_recoveries WHERE published_at IS NOT NULL
    ORDER BY published_at DESC, gap_end DESC LIMIT 1
)
SELECT r.id, r.recovered_count AS expected, count(m.queue_id) AS archived,
       count(DISTINCT m.queue_id) AS distinct_archived, count(q.id) AS queued
FROM latest r
LEFT JOIN LATERAL unnest(r.recovered_poll_ids) AS p(id) ON true
LEFT JOIN datafeed_messages m ON m.queue_id=p.id
LEFT JOIN datafeed_queue q ON q.id=p.id
GROUP BY r.id, r.recovered_count;
```

## Critical alerts

The primary writes a structured error log for critical gaps after commit. The same transaction sends the recovery UUID on the PostgreSQL `datafeed_recovery_critical` notification channel. Use `LISTEN datafeed_recovery_critical;` in a persistent SQL session for live notifications. The audit table remains available after a listener disconnects.

For external alerts set `VNAS_R2_ALERT_WEBHOOK_URL` on the production fetcher to a trusted HTTPS endpoint accepting `{"content":"..."}`. Messages include the incident ID, original interval, number of recovered polls and maximum remaining spacing. The URL is a runtime secret. No external messages are sent without it.

The notifier looks for unsent critical rows every 15 seconds, including older rows when first enabled. It retries unsuccessful deliveries after at least a minute. Expect at-least-once delivery and deduplicate by recovery ID where possible. The webhook runs independently of queue publication. A null `webhook_sent_at` is normal when no webhook is configured.

## Returning to direct-only operation

Finish recovery, drain and verify the queue. Confirm the primary spool is empty. Stop the primary and processor. Keep the migrated schema and binaries. Clearing this checkpoint means the next direct-only start will skip backfill for the interruption. Only after accepting that risk, clear the gate and checkpoint, remove `VNAS_R2_ROLE` from both applications, redeploy the processor and then the fetcher, and check fresh messages. Keep the backup data until verified.

```sql
UPDATE datafeed_ingestion SET enabled=false, ready=false, last_poll=NULL;
```

## Rehearsal

Run `./backend/test-datafeed-ha.sh` from the repository root with Docker, Rust, OpenSSL and the normal backend build dependencies installed. The tests use disposable PostgreSQL 18 databases, local S3 and webhook fixtures, and an in-memory archive. They cover a delayed download across midnight UTC, polls during recovery, lost acknowledgments, invalid and absent objects, ownership, rollback, warning and critical intervals, automatic resumption, retries and alert delivery. They do not use production credentials or live vNAS.
