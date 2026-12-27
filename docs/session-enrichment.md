# Controller session enrichment

The [migration](../backend/shared/migrations/20261227000000_session_enrichment.sql) and [processor](../backend/datafeed_processor/src/enrichment/mod.rs) use the controller feed alone. Historical ARTCC configurations are optional for later interpretation. No changes to either fetcher, the ARTCC updater, the API, the frontend or the Unwrapped generator are required for this rollout.

## What changes

* `controller_sessions` stores the opening `artcc_id`, `primary_facility_id`, `role`, `facility_type` and `primary_frequency`. An observed transition sets `close_reason` to `missing_from_datafeed`, `deactivated_position`, `reconnected` or `changed_primary_position`. A new login takes precedence if the primary position changes at the same time. A missing feed entry cannot tell us why a controller disconnected.
* `controller_position_assignments` records each reported position, including secondary and inactive assignments. A state or metadata change ends its interval and starts another. `end_time IS NULL` means the assignment is still reported. Use `is_position_active` for the activity flag supplied by vNAS. A missing short name remains null.
* `controller_tcp_assignments` records each assumed STARS TCP under its position assignment. Reordering a list leaves the intervals intact. Removing a TCP ends that interval alone. Closing the parent closes all remaining children. `tcp_data_available` on the parent distinguishes an absent list from a known empty list. Interpret the TCP within its facility and position.
* All intervals use the upstream update time and exclude the end instant. Assignment time can overlap. Continue using the original session tables for controller hours, primary staffing and Iron Mic. A reported assignment alone does not establish operational airspace coverage.

## Deploy in Coolify

1. Confirm a recent PostgreSQL backup and available room for tables, indexes and write-ahead logs. Use the existing processor database connection. The migration adds nullable columns and builds a small index on pending sessions. It briefly takes a table lock.
2. Redeploy the **datafeed processor** using `Processor.Dockerfile`. Keep the fetcher running. The processor applies migrations on startup. Use the normal entrypoint for the service. Confirm that only the new processor is consuming the queue before starting historical replay.
3. Check readiness and history coverage.

```sql
SELECT enabled, ready, now() - last_poll AS poll_age,
       (SELECT count(*) FROM datafeed_queue) AS pending
FROM datafeed_ingestion;

SELECT count(*) FILTER (WHERE artcc_id IS NULL AND end_time IS NOT NULL) AS to_replay,
       count(*) FILTER (WHERE artcc_id IS NULL AND end_time IS NULL) AS carry_ins,
       count(*) FILTER (WHERE artcc_id IS NOT NULL) AS enriched
FROM controller_sessions;
```

4. In the running processor container terminal, run the following command. It uses the existing database settings and runs independently of the queue consumer and health server.

```sh
/usr/local/bin/datafeed_processor backfill-sessions
```

The command processes **all available closed sessions**, including those before January 2026. It reads Zstandard-compressed versions from `datafeed_payloads` in timestamp order and matches the original CID, login time, primary position and session boundaries. Every batch of up to 500 sessions commits its metadata and assignments together. A populated `artcc_id` marks a completed session. Interrupting the command leaves earlier batches committed. Rerun the same command to resume. Run one copy at a time.

5. Sessions already open during deployment retain their original tracking until they close. Once the carry-in count reaches zero, rerun the command to include them. New sessions are enriched immediately. No recurring backfill schedule is needed.
6. Verify both pending counts above reach zero. The following checks should both return zero.

```sql
SELECT count(*) AS invalid_positions
FROM controller_position_assignments p
JOIN controller_sessions s ON s.id = p.controller_session_id
WHERE NOT (s.active_span @> p.active_span)
   OR (s.end_time IS NOT NULL AND p.end_time IS NULL);

SELECT count(*) AS invalid_tcps
FROM controller_tcp_assignments t
JOIN controller_position_assignments p ON p.id = t.position_assignment_id
WHERE NOT (p.active_span @> t.active_span);
```

## Troubleshooting

The replay stops on an incompatible archive, missing session boundary or unexplained mismatch. Inspect the reported session and timestamp before retrying. Never clear the completion marker on its own because the associated intervals may already exist.

A stale empty version inside a recorded session can produce an artificial interruption. The replay logs and skips it only if a newer version was captured earlier and no session in the current batch starts or ends there. The development archive contains such a version stamped 2026-04-29 03:37:47 UTC and captured at 12:31:57 UTC. This exception is confined to historical replay.

If the command causes resource pressure, interrupt the backfill and leave the live processor running. Retain the migration. An older processor binary may reject the new migration version on startup. Use a compatible build for any rollback.
