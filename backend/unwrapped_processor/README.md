# Unwrapped report generator

For production, follow the [deployment and publication runbook](../../docs/unwrapped-production.md).

Run the batch from `backend/` against a migrated database. By default it saves a **new, unpublished** report in PostgreSQL. Add `--publish` to validate and advance the live edition, including before year-end. Only the datafeed processor applies shared SQLx migrations on startup. No feed worker needs to be running during report generation. Keep development snapshots isolated from live workers.

## Standalone Coolify application

Use `/backend` as the build context with [Unwrapped.Dockerfile](../Unwrapped.Dockerfile). Supply `VNAS_STATS__POSTGRES__CONNECTION_STRING` at runtime. The container stays idle between jobs. Run this command in the application's terminal or scheduled task after the processor has migrated the database.

```sh
/usr/local/bin/unwrapped_processor --year 2026 --publish
```

See the [Coolify setup](../../docs/unwrapped-production.md#configure-the-standalone-generator) and [scheduling instructions](../../docs/unwrapped-production.md#run-or-schedule-generation). Omit `--publish` for a private rehearsal.

## Run against the development snapshot

The [development Compose file](../compose.dev.yaml) uses a private file containing `VNAS_DEV_PASSWORD`. Use the same password used when the volume was initialized. The commands below assume the existing development database and a generated hexadecimal password. Keep credentials, backups and query output containing personal data out of Git.

```bash
sudo docker compose --env-file "$HOME/.local/share/vnas-stats/postgres.env" \
    -f compose.dev.yaml up -d --wait

. "$HOME/.local/share/vnas-stats/postgres.env"
export VNAS_STATS__POSTGRES__CONNECTION_STRING="postgresql://vnas_dev:${VNAS_DEV_PASSWORD:?}@127.0.0.1:5433/vnas_stats_dev"

cargo run --locked --release -p unwrapped_processor -- --year 2026
```

The binary uses the backend's shared configuration. Check the selected database before running. A fresh Docker volume contains no data. Restore a snapshot with the [development tables](../../docs/2026-unwrapped.md#development-data), the Unwrapped schema and matching SQLx migration history first. For an older development snapshot, apply pending migrations with the SQLx CLI using `sqlx migrate run --source shared/migrations` from `backend/` with `DATABASE_URL` set to the isolated development database.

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

Inspect the quality counts before review. A missing mapping retains time in personal and network totals. Overlaps on the same assignment count once. Conflicting simultaneous assignments abort the batch. The report stores the position mapping used for this run. The generator currently uses calculation version 1.6 and payload schema version 3. Version these independently when rules or payloads change.

Generation reads a repeatable snapshot and commits all results together. A private run creates a separate candidate. With `--publish`, the generator locks publication writes, skips cutoffs at or before the live cutoff, and checks the stored row counts before validating and switching the publication in the same transaction. Readers keep access to the previous version throughout. A failed run leaves the current version intact.

Keep the same scheduled command through January 1. Once both the database clock and feed pass the UTC boundary, the next run publishes the complete year. Later scheduled runs cannot replace it. Existing links follow the selected report. Use the [operator procedure](../../docs/unwrapped-production.md#7-correct-or-roll-back) for same-cutoff corrections or intentional rollbacks.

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

- Calculation 1.3 adds the optional `controllerTimePercentiles` object to schema 3. Each entry in `overall` and `byRating` has a `groupSize` and four thresholds in seconds, `p25`, `p50`, `p75` and `p90`. The batch interpolates sorted controller totals at index `(n - 1) × p` for each fraction, matching PostgreSQL `percentile_cont`. Each group needs at least 20 distinct controllers with one or more hours in that group. Smaller groups are omitted.
- The overall group combines each controller's time across ratings. Rating groups use the stored `controller_sessions.user_rating` on each normalized session. Each CID contributes once per qualifying rating. A promotion can put someone in two groups, so group sizes do not add up to the overall count. The feed processor can update the rating on an open session. A change within one session cannot be timed more precisely from these rows.
- `coverage` and `centerCoverage` contain complete UTC days staffed and the longest continuous interval with unique contributor counts. No Center staffing yields null Center records. Ties favor the earliest start within a group.
- `records` includes the longest uninterrupted callsign group overall and for Center. `mostStaffed` ranks airports by the union of DEL, GND, TWR and RMP at the primary facility, TRACONs by APP and DEP at that facility, and Centers by CTR in the root ARTCC. Simultaneous positions count once. Group ties favor alphabetical ID.
- `mostControllersInDay` uses distinct CIDs. `busiestDayControllerCount` is the headcount on the highest controller-hours day, which can be different.
- `hourlyProfile` divides each UTC hour's controller-seconds by elapsed seconds for that hour, including quiet intervals and partial hours. An hour outside the window has a null average. `peakTimeline` shows aggregate staffing up to 30 minutes either side of the peak. Each point stays in effect until the next point or the exclusive chart end.
- The vNAS row has `network.staffing` and `network.centerStaffing`. Each records the first maximum of distinct staffed ARTCCs, their IDs, and seconds for exactly or at least each count. Arrays use the count as index from zero through the observed maximum. Higher counts have zero seconds.
- ARTCC rows have `exclusive.onlyArtccSeconds` and `exclusive.onlyCenterArtccSeconds`. An unmapped session prevents exclusive credit for the corresponding measure. Non-Center staffing elsewhere does not affect exclusive Center time. Comparisons include Center staffed seconds.

### Records in calculation 1.4

The batch computes all leaderboards and personal records. Schema 3 readers can skip these additive fields. Older reports omit the Records chapter. Time zones affect presentation only.

- Public `highlights.leaders` lists the ten highest hour totals in a scope with at least ten qualifying controllers. One qualifying hour is required. Each row contains rank, seconds, active UTC days and favorite callsign group. `topTenPercent` uses all eligible hours in the scope as its denominator. Rank ties use the unrounded duration. A stable order fills exactly ten slots.
- Public `highlights.sessions` contains up to five recorded sessions per DEL, GND, TWR, TRACON (APP/DEP) and CTR group with at least five distinct controllers. A controller can appear multiple times. Show callsign group, duration and rank without identifying the person or giving session dates. `peakPositions` counts distinct simultaneous primary positions. `mostContributors` chooses the earliest uninterrupted staffing interval with the most unique controllers.
- Private `leaderIndex` matches the owner to a public table row within the same report and scope. Private network `personalRecords.sessions` includes the owner's ten longest sessions and their vNAS and local ranks among sessions of the same type. Rank all positive recorded sessions after normalization by their clipped source length, keeping reconnects separate. Equal durations share ranks. The percentile is the share of other sessions strictly shorter and requires ten sessions and a nonconstant group. `topFiveCount` includes network ranks up to five in nonconstant groups of five or more sessions, including ties outside the personal top ten.
- The busiest seven consecutive UTC dates and most primary positions in a UTC day favor the earliest tie. Distinct facilities use the primary position mapping. Airports are facilities worked on DEL, GND, TWR or RMP. Frequent collaborators count other CIDs with positive overlap in the same ARTCC on at least ten different UTC dates. Only the count is saved.

### Iron Mic in calculation 1.5

The optional `ironMic` field on network and ARTCC payloads contains `months` (arrays of winners starting in January), `completedMonths` and `annual`. Only the first `completedMonths` entries count toward win totals. An additional month contains provisional leaders. The annual competition uses the full report window and becomes final at 12 completed months. The viewer tallies each winning callsign once per category and month, including ties.

The generator and live tracker share [one scoring query](../shared/src/iron_mic.rs). Clip callsign sessions to each half-open UTC period, sum by prefix and suffix, then round to whole seconds. The batch reads all standings without the live display limit. The highest positive time wins each of Ground, Tower, APP/DEP and Center. APP and DEP compete as separate callsigns in one category. The contest excludes SJU_APP while all other Unwrapped statistics retain it.

Credit a winner to the unique mapped root ARTCC of its controlling positions during the contest. If there are no mapped roots or several different roots, keep the result in the network calendar with no ARTCC credit. ARTCC rows keep only that area's winning callsigns and preserve the month indexes.

### Peak staffing and annual standings in calculation 1.6

Network and ARTCC payloads add `peakBreakdown.byPosition` and `peakBreakdown.byRating`. Each distribution counts the active controllers at that scope’s first staffing maximum, after all arrivals and departures at that instant. Use the position and rating on the active session. APP and DEP share one TRACON category. Each distribution sums to `peak.count`.

Only the vNAS row adds `ironMic.runnersUp`. These are the second- and third-place annual callsigns per category, including the rank and the same contest data as the first-place rows in `annual`. Equal whole-second totals share their rank and skip subsequent ranks. Monthly and ARTCC results remain first-place only. The share image counts distinct callsigns that won at least one completed monthly contest.

## Test

```bash
cargo test --locked -p unwrapped_processor
# Include the PostgreSQL test after setting the development connection above.
cargo test --locked -p unwrapped_processor -- --include-ignored
```

The database test uses temporary input tables and rolls back its writes. It expects the shared migrations to have been applied.
