# Production polling with an independent R2 backup

## Implementation plan and invariants

1. Run the existing fetcher image in two optional roles. Production still polls vNAS directly. A single backup instance on agents independently polls vNAS and uploads compressed polls to a private R2 prefix. Keep the older one-minute Cloudflare Worker separate. It doesn't provide the cadence or ordering guarantee used here.
2. Persist each successful poll on a local volume before delivery. Use the UTC capture time for gap detection and a stable UUID for retries. Preserve repeated versions for poll history. Each role has its own volume and retries in capture order, including after restart. Losing a volume or an HTTP request can still lose a poll.
3. Let the processor migrate first. Block queue consumption before the first batch and between batches until the primary owns a dedicated PostgreSQL session and has completed reconciliation. Serialize processors and primary transitions on a singleton row. A second primary must never publish. Disconnects release the primary lock. A stale readiness flag alone cannot authorize processing.
4. Initialize the checkpoint from both pending and archived polls. Detect gaps between that checkpoint and local polls, including after PostgreSQL downtime without a process restart. Read R2 only for a gap. Require evidence the serial uploader advanced past the right boundary, validate the contents and spacing, and take only polls strictly inside the gap. Keep fetching while recovering.
5. Load recovered and live polls into a private temporary table. Atomically enqueue the complete set, advance the checkpoint, enable consumption and notify the processor. Delete acknowledged spool files only after commit. A failed attempt leaves the checkpoint untouched. A retry after a lost commit response skips acknowledged files.
6. Process versions by feed timestamp with deterministic ties. Refuse a previously unseen version older than processed history. Commit session state, activity, the payload, message history and dequeue together. Test with synthetic data, a disposable PostgreSQL database and an isolated object store before rollout.

## Deployment

The normal path is production vNAS → primary disk → PostgreSQL → processor. The independent path is vNAS → agents disk → R2. The backup has no database connection. The primary does no bucket reads while local polling is continuous. The processor never needs bucket credentials.

### Cloudflare and storage

- Create a dedicated private R2 bucket. Use two [bucket-scoped S3 credentials](https://developers.cloudflare.com/r2/api/tokens/). Choose **Object Read & Write** for agents and **Object Read only** for production. Configure a [lifecycle rule](https://developers.cloudflare.com/r2/buckets/object-lifecycles/) for `vnas-polls/v1/`. Seven days is a starting point. Retention must exceed the longest outage plus catch-up time.
- Use the bucket's [S3 endpoint](https://developers.cloudflare.com/r2/api/s3/api/) without the bucket name or a trailing slash. The client signs for region `auto`. Keep the bucket, volumes and credentials private. The payloads include controller names and CIDs.
- Use synchronized UTC clocks and one persistent writable volume per collector. Never share volumes across roles or run parallel backup uploaders. The proof of completion relies on a single ordered uploader and [consistent R2 listings](https://developers.cloudflare.com/r2/reference/consistency/). Restrict access to the spool, monitor free space and preserve it across redeployments. Pending data accumulates during failures. Exhausting disk space can lose coverage.
- The key format is `vnas-polls/v1/YYYY/MM/DD/HH/<UTC microseconds>-<UUID>.json.zst`. Each object contains `id`, `captured` and `payload`. The backup retries the same key after an uncertain PUT. There is no delete-on-read. Lifecycle expiration handles cleanup.

### 1. Bring up agents first

On agents, create a mode 0600 file outside the checkout, for example `~/.config/vnas/r2-backup.env`. Use the write credential here.

```dotenv
VNAS_R2_ENDPOINT=https://ACCOUNT_ID.r2.cloudflarestorage.com
VNAS_R2_BUCKET=YOUR_PRIVATE_BUCKET
VNAS_R2_ACCESS_KEY_ID=BACKUP_ACCESS_KEY
VNAS_R2_SECRET_ACCESS_KEY=BACKUP_SECRET
```

From `backend/`, use the [backup Compose file](../backend/compose.backup.yaml). It builds the existing fetcher Dockerfile, selects the backup role, mounts a persistent volume and publishes no ports.

```bash
backup_compose() {
  docker compose --env-file "$HOME/.config/vnas/r2-backup.env" -f compose.backup.yaml "$@"
}
backup_compose up -d --build --wait
backup_compose exec -T backup wget -qO- http://127.0.0.1:3000/health
backup_compose logs --tail=20 backup
```

Check increasing timestamps and at least three consecutive objects in the R2 console before switching production. Leave agents running. During a normal deployment its coverage should start before the final old production poll. The stock Compose file uses 15-second polling and a local telemetry endpoint. Override telemetry settings to use your collector if desired.

### 2. Stage the two Coolify updates

Use the `backend` build context and the existing Dockerfiles. Keep each resource's database connection, logging and OpenTelemetry variables. Use direct PostgreSQL connections or session pooling for the primary. Transaction pooling breaks the [session-level lock](https://www.postgresql.org/docs/current/explicit-locking.html#ADVISORY-LOCKS) and temporary staging. The processor remains the sole SQLx migrator.

| Resource | Additional runtime settings |
| --- | --- |
| Processor.Dockerfile | `VNAS_R2_ROLE=primary`. No R2 secret or spool. |
| Fetcher.Dockerfile | `VNAS_R2_ROLE=primary`, the same four R2 variable names as agents with the **read-only** credential, `VNAS_R2_SPOOL=/var/lib/vnas`, and a persistent volume mounted at `/var/lib/vnas`. |
| Both fetchers | Optional `VNAS_STATS__FETCHER__INTERVAL_SECONDS` (15). Health checks flag stale capture or delivery after five polling intervals. |
| Primary fetcher | Optional `VNAS_R2_GAP_SECONDS` (65) and `VNAS_R2_CRITICAL_GAP_SECONDS` (360). Set the trigger above the poll interval and the critical limit at least as high as the trigger. Both are capped at 3600 seconds. If a custom trigger exceeds 360, the default critical limit follows it. |

1. Verify a database backup, check agents and pause automatic deployments. Stop the old production fetcher, let the old queue drain, then stop the old processor. Do not let a pre-upgrade binary consume or write during the cutover. Use stop-before-start deployments for the collectors.
2. Deploy the new processor with the role set. It applies [the migration](../backend/shared/migrations/20261219000000_datafeed_recovery.sql) and enables the gate before its first batch. Its health response should say it is waiting. If roles are separate, grant the primary role access to select and update `datafeed_ingestion`, read `datafeed_messages` and `datafeed_payloads`, read and insert `datafeed_queue` and create temporary tables.
3. Deploy the new primary. It reconciles before allowing the first batch. Use `/live` for automatic restarts and `/health` for alerts. All health endpoints listen on `127.0.0.1:3000` **inside** the container. During a long recovery the fetcher's readiness may return 503 while local polling continues. Do not restart it repeatedly.
4. Confirm advancing production polls and stable queue depth. Restore deployment settings. Subsequent restarts can occur in either order. No API, frontend or report generator changes are required.

An unconfigured **fresh** database starts with recovery disabled so the existing two services can run without R2 after migration. Once armed, the database remembers this across restarts. Omitting the primary setting cannot reopen consumption. A fresh database without history starts at its first local poll and does not import arbitrary bucket history.

## During an outage

The processor container is allowed to start, migrate and listen. Before every batch it locks the coordination row and checks the readiness flag and live primary lock. The primary acquires that row before claiming ownership. Losing the connection invalidates permission to consume even if the flag still says ready. An existing batch may finish before reconciliation starts. No batch can see private staging.

The primary compares consecutive successful capture times when the next poll arrives. With 15-second polls, three missed polls usually put the next success about 60 seconds after the previous one. Four missed polls usually put it about 75 seconds later. The 65-second trigger allows some variation from request time.

| Default condition | Action |
| --- | --- |
| Production interval ≤ 65 seconds | Continue normally without an R2 lookup. |
| Production interval > 65 seconds | Close the gate and check R2. |
| Largest remaining interval ≤ 65 seconds | Publish the recovered and live polls together. |
| Largest remaining interval > 65 and ≤ 360 seconds | Log a warning and publish all available polls. |
| Largest remaining interval > 360 seconds | Keep the gate closed. Retain new polls on disk and retry. |

Recovery first requires an upload at or after the first resumed poll in that UTC hour or the next. This lets outstanding PUTs finish. An unavailable bucket or missing confirmation keeps the gate closed regardless of the size of the gap. The primary lists each intervening hour and checks the largest spacing between the two live polls, including both boundaries and all available backup polls. A long outage with continuous backup coverage can therefore recover automatically.

While blocked, the primary keeps capturing into its persistent volume and agents keeps uploading independently. The processor waits and the database checkpoint stays put. Monitor disk space and use `/health` for alerts and `/live` for restart decisions so a readiness failure does not interrupt collection. Once coverage is restored, the next successful retry publishes the backlog before reopening the gate.

The primary uses the original poll time as `created_at`, independent of `updatedAt`. The processor keeps every poll and applies each distinct feed version once. A poll arriving after the last staging scan goes into the next batch. A failed publish retries from the last committed point. The processor also checks the queue every five seconds if a notification is missed.

Check state from the vNAS database. Use the processor's health response and the fetcher logs alongside the saved status, since `ready` alone cannot establish connection ownership.

```sql
SELECT enabled, ready, last_poll, now() - last_poll AS poll_age, accept_gap_until
FROM datafeed_ingestion;
SELECT count(*) AS pending, min(created_at) AS oldest, max(created_at) AS newest
FROM datafeed_queue;
SELECT enqueued_at, processed_at FROM datafeed_messages
ORDER BY processed_at DESC LIMIT 5;
```

- If agents or R2 fails while production polls normally, production continues. Fix backup delivery before doing maintenance. Alert on failed health checks and on growing disk usage on either host.
- If production PostgreSQL goes offline, primary polls accumulate on its volume. The primary retries connection and checks for missing coverage between saved polls. If Docker stops on production, agents covers that interval.
- If recovery encounters a missing listed object, a gap above the critical limit, a malformed payload or a database error, delivery retries after ten seconds. Processing stays gated. Keep the spool intact, check the warning and repair credentials, storage, clocks or missing objects. The SQL transaction protects against half a release.
- If a genuinely unavailable interval cannot be recovered, decide explicitly whether to accept losing **all backup polls in that gap**. The primary logs the UTC `lo` and `hi` boundaries before each recovery attempt. Only after reviewing them, set `accept_gap_until` to that exact `hi` timestamp, including microseconds. This authorizes skipping gaps ending at or before that point, including any earlier gaps in the same pending batch. Successful publication through that point clears it. Never set it to a future date. This does not bypass payload validation or ordering checks.

```sql
-- psql, only for an explicitly accepted loss
\prompt 'Approved hi timestamp with UTC offset: ' approved_hi
UPDATE datafeed_ingestion SET accept_gap_until = :'approved_hi'::timestamptz
WHERE enabled AND NOT ready AND :'approved_hi'::timestamptz <= now();
```

A stale unseen feed version causes a hard stop. Investigate on a database copy before attempting repair. Feeding historical versions to an already advanced controller session can corrupt the session history. Collection cannot reconstruct changes unseen by both hosts.

## Returning to direct-only operation

First reconcile, drain and verify the queue. Confirm there are no unacknowledged primary files. Stop the primary and processor. Keep the migrated schema and binaries. Clear the gate and checkpoint with the following command only after accepting responsibility for any interruption during the switch. Unset `VNAS_R2_ROLE` on both, restart the processor and then the fetcher, and check fresh messages. Keep agents data until verified.

```sql
UPDATE datafeed_ingestion
SET enabled=false, ready=false, last_poll=NULL, accept_gap_until=NULL;
```

## Rehearsal

Run `./backend/test-datafeed-ha.sh` from the repository root with Docker, Rust, OpenSSL and the normal backend build dependencies installed. It runs the fetcher and processor test suites using disposable PostgreSQL 18 databases, a local S3 HTTP fixture and an in-memory archive. The tests cover a delayed download across midnight UTC, a poll during recovery, a lost acknowledgment, corrupt and missing objects, duplicate timestamps, ownership loss, concurrent ownership attempts, a failed publish, processor rollback and stale versions. No production database, Cloudflare credentials or live vNAS requests are used. Before relying on the system, repeat a short stop/start on staging with a dedicated test bucket and verify the earliest and latest recovered polls.
