# Unwrapped report generator

Run the batch from `backend/`. It applies pending shared SQLx migrations and saves a **new, unpublished** report in PostgreSQL. No live fetcher, processor, web server or R2 connection is required. Keep the restored development snapshot isolated from the live workers.

## Run against the development snapshot

The [development Compose file](../compose.dev.yaml) uses a private file containing `VNAS_DEV_PASSWORD`. Use the same password used when the volume was initialized. The commands below assume the existing development database and a generated hexadecimal password. Keep credentials, backups and query output containing personal data out of Git.

```bash
sudo docker compose --env-file "$HOME/.local/share/vnas-stats/postgres.env" \
    -f compose.dev.yaml up -d --wait

. "$HOME/.local/share/vnas-stats/postgres.env"
export VNAS_STATS__POSTGRES__CONNECTION_STRING="postgresql://vnas_dev:${VNAS_DEV_PASSWORD:?}@127.0.0.1:5433/vnas_stats_dev"

cargo run --locked --release -p unwrapped_processor -- --year 2026
```

The binary uses the backend's shared configuration. Check the selected database before running. A fresh Docker volume contains no data. Restore a snapshot with the [development tables](../../docs/2026-unwrapped.md#development-data) and the matching SQLx migration history first.

For a rehearsal ending at a specific instant, include a time zone.

```bash
cargo run --locked --release -p unwrapped_processor -- \
    --year 2026 --cutoff 2026-12-01T00:00:00Z
```

The UTC interval includes January 1 and excludes the earliest of the requested cutoff, the following January 1, transaction time and the latest processed activity observation. An open session contributes at most through its last observation. An empty window or a report with no eligible time fails without creating a candidate.

## Inspect the result

Use the report ID printed at the end of a successful run. The example reads a single ARTCC from the latest development candidate, including previews. Public API queries must start from `unwrapped.publications`.

```bash
PGPASSWORD="$VNAS_DEV_PASSWORD" psql -X -h 127.0.0.1 -p 5433 -U vnas_dev -d vnas_stats_dev
```

```sql
SELECT r.report_id, r.cutoff, r.quality, a.name,
       a.payload -> 'peak' AS peak,
       a.payload -> 'controllersAtNetworkPeak' AS at_network_peak,
       a.payload -> 'comparisons' AS comparisons
FROM unwrapped.reports r
JOIN unwrapped.artcc_stats a USING (report_id)
WHERE r.year = 2026 AND a.artcc_id = 'ZOA'
ORDER BY r.generated_at DESC
LIMIT 1;
```

Each report has one network row, one row per ARTCC, one row per CID and one per CID and ARTCC worked. Controller rows are private. Each activity summary includes total controller-seconds, UTC day and month totals, distinct primary positions and the top three callsign groups. Staffed seconds count the union of controller intervals. The peak uses the earliest instant at maximum staffing. Personal highlights prefer a tied ARTCC record, then the earliest time, then ARTCC ID.

Both vNAS and ARTCC rows include two measures of time staffed. `staffingCoveragePercent` uses `staffedSeconds` for any eligible position. `centerCoveragePercent` uses `centerStaffedSeconds` for callsign groups ending in `_CTR` (case insensitive). Each percentage uses the full elapsed time from January 1 UTC to the cutoff, including quiet periods. Simultaneous positions count once, even across ARTCCs in the vNAS result. Center time is a subset of overall staffed time.

Inspect the quality counts before review. A missing mapping retains time in personal and network totals. Overlaps on the same assignment count once. Conflicting simultaneous assignments abort the batch. The report stores the position mapping used for this run. The generator currently uses calculation version 1.1 and payload schema version 2. Version these independently when rules or payloads change.

Generation reads a repeatable snapshot and commits all results together. Repeating a run creates a separate candidate. Only a full year can have a validation timestamp. Publication requires a matching year, ID and validation timestamp, and is outside the generator.

## Test

```bash
cargo test --locked -p unwrapped_processor
# Include the PostgreSQL test after setting the development connection above.
cargo test --locked -p unwrapped_processor -- --include-ignored
```

The database test uses temporary input tables and rolls back its writes. It expects the shared migrations to have been applied.
