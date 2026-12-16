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

Inspect the quality counts before review. A missing mapping retains time in personal and network totals. Overlaps on the same assignment count once. Conflicting simultaneous assignments abort the batch. The report stores the position mapping used for this run. The generator currently uses calculation version 1.2 and payload schema version 3. Version these independently when rules or payloads change.

Generation reads a repeatable snapshot and commits all results together. Repeating a run creates a separate candidate. Only a full year can have a validation timestamp. Publication requires a matching year, ID and validation timestamp, and is outside the generator.

## Reading schema 3

All durations use seconds, percentages use 0–100, and intervals include the start and exclude the end. Results refer to recorded sessions through the actual cutoff. A gap of any length breaks continuous staffing. The report cannot establish real-world airspace coverage or fill gaps in the source feed.

### Activity in every view

- `activity` splits controller time at UTC hour boundaries. `hourlySeconds` starts at midnight, `weekdaySeconds` starts on Monday and `monthlySeconds` starts in January. The busiest values use hour 0–23, ISO weekday 1–7 and month 1–12. `busiestWeekdayHour` measures the combined weekday and hour across the whole window. Ties favor the first bucket. `busiestMonthPercent` is that month's share of controller time.
- `longestActiveDayStreak` counts consecutive UTC dates with any activity. A session ending at midnight contributes nothing to the next date.
- `categories` contains seconds and share of controller time for each suffix worked. APP and DEP share the TRACON category. Other suffixes remain distinct, including RMP, TMU and FSS. A missing category had zero time.

### Private controller rows

- `lastCallsign` and `lastAt` use the last eligible callsign group and its clipped end. `longestSessionSeconds` uses the longest single clipped source interval. Reconnects stay separate and overlapping time counts once toward totals.
- `coworkerCount` counts distinct other controllers overlapping in the same ARTCC for positive time. Repeat encounters in different ARTCCs count once in the personal recap. Only counts are saved. `soloSeconds` counts time alone in the ARTCC worked. Each simultaneous starter gets one `artccOpenings` credit when staffing rises from zero. Carry-ins and gapless handoffs earn none.
- `artccPeaksWitnessed` counts distinct ARTCCs where the controller worked during any occurrence of the local maximum. `biggestCrew.timeline` shows local staffing around the selected moment. Its `sessionStart` and `sessionEnd` overlay is clipped to the chart and stays private.
- Local rows include `artccHoursPercent` and, when Center was worked in that ARTCC, `artccCenterHoursPercent`. Each divides the controller's time by the corresponding combined controller time. Unknown ARTCCs cannot earn local credits.
- Global and local comparisons cover time, active days, distinct primary positions, longest active-day streak and coworker count. Each scope applies its own hour minimum and group size rules.

### ARTCC and network rows

- `coverage` and `centerCoverage` contain complete UTC days staffed and the longest continuous interval with unique contributor counts. No Center staffing yields null Center records. Ties favor the earliest start within a group.
- `records` includes the longest uninterrupted callsign group overall and for Center. `mostStaffed` ranks airports by the union of DEL, GND, TWR and RMP at the primary facility, TRACONs by APP and DEP at that facility, and Centers by CTR in the root ARTCC. Simultaneous positions count once. Group ties favor alphabetical ID.
- `mostControllersInDay` uses distinct CIDs. `busiestDayControllerCount` is the headcount on the highest controller-hours day, which can be different.
- `hourlyProfile` divides each UTC hour's controller-seconds by elapsed seconds for that hour, including quiet intervals and partial hours. An hour outside the window has a null average. `peakTimeline` shows aggregate staffing up to 30 minutes either side of the peak. Each point stays in effect until the next point or the exclusive chart end.
- The vNAS row has `network.staffing` and `network.centerStaffing`. Each records the first maximum of distinct staffed ARTCCs, their IDs, and seconds for exactly or at least each count. Arrays use the count as index from zero through the observed maximum. Higher counts have zero seconds.
- ARTCC rows have `exclusive.onlyArtccSeconds` and `exclusive.onlyCenterArtccSeconds`. An unmapped session prevents exclusive credit for the corresponding measure. Non-Center staffing elsewhere does not affect exclusive Center time. Comparisons include Center staffed seconds.

## Test

```bash
cargo test --locked -p unwrapped_processor
# Include the PostgreSQL test after setting the development connection above.
cargo test --locked -p unwrapped_processor -- --include-ignored
```

The database test uses temporary input tables and rolls back its writes. It expects the shared migrations to have been applied.
