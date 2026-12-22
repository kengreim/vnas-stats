# Launch Iron Mic, About the data and Unwrapped 2026

Use this checklist **after** the production R2 cutover. The December 21 recovery audit accounted for all 124 restored polls. Keep the primary, backup, ARTCC updater and database running. The feed processor owns migrations.

**Already published 2026 and scheduled the generator?** Follow the processor and API upgrade below, then continue with [the frontend](#4-deploy-the-frontend-once-on-cloudflare). Leave the existing publication and daily generator task in place. No new environment variables, scheduled jobs or generator deployment are needed for daily collection statistics.

## 1. Prepare one release

- Check Cloudflare's production branch trigger and Coolify auto-deploy before merging. Deploy the processor first, then the API, then the frontend from the merged revision on `master`. Keep unrelated Coolify apps on their current deployments.
- Verify a recent database backup, record the current API image and Cloudflare deployment ID, and save any existing publication ID below. Use the production vNAS database in the Coolify terminal.

```sql
SELECT version, success FROM _sqlx_migrations
WHERE version IN (20261216000000, 20261216010000, 20261218000000,
                  20261219000000, 20261219010000) ORDER BY version;
SELECT enabled, ready, now() - last_poll AS poll_age,
       (SELECT count(*) FROM datafeed_queue) AS pending FROM datafeed_ingestion;
SELECT year, report_id FROM unwrapped.publications;
```

Expect five successes, enabled and ready both true, a recent poll and a draining or empty queue. An empty publication list is expected on first launch. Resolve missing migrations or a stalled feed before publishing.

### Upgrade the datafeed processor first

1. In Coolify, **Deploy** the new revision of the existing `datafeed_processor` application using `/backend` and `Processor.Dockerfile`. Preserve the current primary role and database settings. Use the existing migration owner. The [daily statistics migration](../backend/shared/migrations/20261222000000_datafeed_daily_stats.sql) adds two timestamp indexes, a summary table, a date view and helper functions and triggers. Index creation can briefly block writes to the two history tables. The fetcher continues to enqueue polls. Allow startup time for the indexes and watch the queue drain.
2. The processor automatically summarizes closed UTC days in the background, one transaction per day. It checks for outstanding queue work or reconciliation before each day. Look for `summarized datafeed history` and `finished datafeed history batch` in the processor logs. It retries unfinished days every minute and resumes after a restart. No manual backfill command is needed.
3. Run the following in the vNAS database. Expect a successful migration, a recent poll, a draining queue and eventually zero missing closed days. Today's row can have a null `computed_at`. Keep the existing API online until the processor has migrated and caught up.

```sql
SELECT success FROM _sqlx_migrations WHERE version = 20261222000000;
SELECT enabled, ready, now() - last_poll AS poll_age,
       (SELECT count(*) FROM datafeed_queue) AS pending FROM datafeed_ingestion;
SELECT count(*) AS closed_days,
       count(*) FILTER (WHERE computed_at IS NULL OR gap_seconds IS DISTINCT FROM 65) AS missing,
       max(computed_at) AS last_refresh
FROM datafeed_stat_dates LEFT JOIN datafeed_daily_stats USING (day)
WHERE day < (now() AT TIME ZONE 'UTC')::date;
```

4. The processor role needs read access to both histories and read, insert and update privileges on `datafeed_daily_stats`. The migration owner has these by default. If you use a different writer for history imports, grant it the same summary table privileges before it writes. An insert invalidates that UTC day in the same transaction. For out-of-band edits or deletions to raw history, invalidate the affected days manually in the same transaction by deleting their summary rows.
5. If the optimized API has to be rolled back, keep the processor and migration in place. The previous API can still read raw history. An older processor image can fail SQLx startup after the migration.

### Verify the history results

After the backfill, you can compare the entire response with the previous calculation in one read-only PostgreSQL snapshot. This deliberately performs one full scan. From the repository root, use Bash with `psql` configured for the intended database and the API role. Check the target database first. Expect `identical` to be `t`. Investigate any difference before switching the API.

```bash
psql -X -c 'SELECT current_database(), current_user'
{
  echo 'BEGIN READ ONLY; PREPARE compare_history(integer) AS SELECT ('
  cat backend/datafeed_processor/src/daily/history_reference.sql
  echo ') = ('
  cat backend/data_api/src/v1/collection/history.sql
  echo ') AS identical; EXECUTE compare_history(65); ROLLBACK;'
} | psql -X -v ON_ERROR_STOP=1
```

## 2. Deploy the existing API application in Coolify

1. Check the [API runtime variables](production-environment.md#data-api-in-coolify), private database URI and existing telemetry. Register `https://api.vnas-stats.com/v1/auth/callback` with the live VATSIM Connect client and allow `vatsim_details`. In Coolify, set the API runtime variable `VNAS_STATS__OAUTH__FRONTEND_LOGIN_SUCCESS_URL=https://vnas-stats.com/`. Omit both `VNAS_UNWRAPPED_PREVIEW_REPORT_ID` and `VNAS_UNWRAPPED_SHARE_ORIGIN` for now.
2. Verify [session and report permissions](unwrapped-production.md#configure-the-api). If the API uses a restricted role, the following grants cover the new public statistics and Iron Mic months. Substitute the existing API role for `vnas_api`. Run as the owner only where required. No access to raw feed bodies, controller names or recovery IDs is needed for these routes.

```sql
GRANT USAGE ON SCHEMA public TO vnas_api;
GRANT SELECT (enabled, ready, last_poll, singleton) ON datafeed_ingestion TO vnas_api;
GRANT SELECT (created_at) ON datafeed_queue TO vnas_api;
GRANT SELECT (enqueued_at, processed_at) ON datafeed_messages TO vnas_api;
GRANT SELECT (created_at, updated_at) ON datafeed_payloads TO vnas_api;
GRANT SELECT (gap_start, gap_end, recovered_count, largest_gap_us, severity)
    ON datafeed_recoveries TO vnas_api;
GRANT SELECT (is_active) ON controller_sessions TO vnas_api;
GRANT SELECT (id, prefix, suffix, start_time, end_time) ON callsign_sessions TO vnas_api;
GRANT SELECT (id) ON position_sessions TO vnas_api;
GRANT SELECT ON datafeed_daily_stats, datafeed_stat_dates TO vnas_api;
GRANT EXECUTE ON FUNCTION datafeed_summarize_day(date, integer) TO vnas_api;
```

3. Use the [Dockerfile build](https://coolify.io/docs/applications/builds/dockerfile) with base directory `/backend`, Dockerfile `Api.Dockerfile`, internal port `8080` and health check `GET /health`. Preserve the HTTPS domain `api.vnas-stats.com`. Bypass edge caching for `/v1/auth/*`, `/v1/unwrapped/*` and `/v1/collection/*`. Deploy the new revision. If the API already uses a hostname-wide cache bypass, keep that rule.
4. Run these checks from a Bash shell.

```bash
API=https://api.vnas-stats.com
curl -fsS -o /dev/null -w 'health %{http_code}\n' "$API/health"
curl -fsS "$API/v1/unwrapped/years"
curl -fsS "$API/v1/callsigns/months" | jq '.[:3]'
curl -fsS "$API/v1/callsigns/top?start=2026-01-01T00:00:00Z&end=2026-02-01T00:00:00Z&byCategory=true" |
  jq '.callsigns | group_by(if .suffix == "DEP" then "APP" else .suffix end) | map(length)'
curl -fsS "$API/v1/collection/status"
curl -fsS "$API/v1/collection/history" | jq 'del(.days) | .recentGaps = .recentGaps[:2]'
for path in auth/me unwrapped/2026/me; do
  curl -sS -D - -o /dev/null -H 'Origin: https://vnas-stats.com' "$API/v1/$path" |
    grep -iE '^(HTTP/|access-control-allow-(origin|credentials):|cache-control:)'
done
```

Health and all five public reads should return 200. Years returns `[]` before publication. Both signed-out identity reads should return 401 with the exact site origin, credentials allowed and private, no-store caching. A 404 on the year list suggests an old API deployment. A 503 on a collection endpoint warrants checking table access and the API logs.

The month picker uses eligible UTC months in descending `YYYY-MM` order. The homepage requests `byCategory=true` to show up to 25 callsigns each for Ground, Tower, TRACON (APP and DEP combined) and Center. Existing clients that omit this option still get the global top 150.

### How to read About the data

- Status refreshes every 15 seconds in the browser. The API caches it for five seconds. The last poll is the latest capture delivered to PostgreSQL. An old source update alone is normal. Live status shows reconciliation, stale polling or processing, and a queue with old polls separately.
- History refreshes every ten minutes and is cached per API process. Uncached reads combine saved UTC days with indexed raw timestamps for today and any missing or invalidated days. A request during initial backfill may still be slow. The API computes gaps between days using the last poll of the previous nonempty day. Late polls appear on the next cache refresh. Polls count processed messages, including repeats. Updates count distinct versions by their first capture. The queue is separate. Counts exclude failed requests and anything still buffered outside PostgreSQL. Session counts include all stored sessions, independent of Unwrapped eligibility.
- Each UTC day shows the polls captured that day. A gap is a completed interval **over 65 seconds** between consecutive captures after backfill, assigned to the day it ended. This reporting threshold stays fixed if the fetcher configuration changes. The chart covers 30 days including today. Totals cover all history. Lists show up to ten recent gaps and ten recovery attempts grouped by outage window.
- Compare the December 21 recovery with the audit while it is among the latest ten. Expect 124 restored and about 15.43 seconds between captures at most. The 31-minute primary outage should appear as covered. Recovery counts come from the publication audit and can precede processing of the restored polls.

## 3. Deploy the standalone generator and publish

1. Create one Coolify Git application on the same private database network. Set the base directory to `/backend` and Dockerfile to `Unwrapped.Dockerfile`. Keep the image's default command. Leave domains, port mappings, HTTP health checks and volumes empty. The container stays idle between runs.
2. Set only `VNAS_STATS__POSTGRES__CONNECTION_STRING` using the [publishing role and grants](unwrapped-production.md#configure-the-standalone-generator). Deploy. In the application terminal, run the following for a private rehearsal.

```bash
/usr/local/bin/unwrapped_processor --year 2026
```

3. [Review the candidate UUID and UTC cutoff](unwrapped-production.md#review-one-report). In December expect a year-to-date report with 11 completed months. The rehearsal remains private. For an exact promotion of that UUID use [manual publication](unwrapped-production.md#manual-publication).
4. For automatic publication, add a [Coolify scheduled task](https://coolify.io/docs/applications/operations/scheduled-tasks) on the **generator**. Name it **Unwrapped 2026**. Set frequency to `15 0 * * *` for 00:15 on a UTC scheduler. Verify the timezone and adjust if needed. Use this command with no fixed cutoff.

```bash
/usr/local/bin/unwrapped_processor --year 2026 --publish
```

5. Choose **Execute now** when ready to go public. This generates and validates a fresh edition before switching the publication. Check **Recent executions**, then run the SQL below. [Verify](unwrapped-production.md#verify-the-live-report) that the public year list and the vNAS and ZOA endpoints show the published UUID. Each later advance updates the same URLs without another deploy.

```sql
SELECT p.year, p.report_id, r.cutoff, r.validated_at
FROM unwrapped.publications p JOIN unwrapped.reports r USING (report_id)
WHERE p.year = 2026;
```

## 4. Deploy the frontend once on Cloudflare

Use the existing production project for `vnas-stats.com`. If Git integration already deployed this release, verify the revision and skip a duplicate deployment. Use the build with the new Iron Mic homepage and About the data page.

- Use root `frontend`, Node 26, pnpm 12.29.0, build command `pnpm build`, and `VITE_API_BASE_URL=https://api.vnas-stats.com`. Remove `VITE_PUBLIC_ONLY` and `VITE_UNWRAPPED_PREVIEW_YEAR`.
- For [Pages](https://developers.cloudflare.com/pages/configuration/build-configuration/) publish `dist`. For a [Workers Static Assets](https://developers.cloudflare.com/workers/static-assets/routing/single-page-application/) deployment use the existing pipeline with [wrangler.toml](../frontend/wrangler.toml). The feedback ZIP is a separate frozen demo. No nginx deployment is needed.
- Open and hard reload [About the data](https://vnas-stats.com/about), [Unwrapped](https://vnas-stats.com/unwrapped/2026), and [ZOA](https://vnas-stats.com/unwrapped/2026/artccs/ZOA) signed out. Check the chart and recovery history, Iron Mic rankings, and PNG export. Sign in at [My year](https://vnas-stats.com/unwrapped/2026/me), reload, verify the personal review and sign out.
- Check that [Iron Mic](https://vnas-stats.com/) shows green rows only for staffed callsigns in the current month with healthy collection. Select a historical month, then check the link back from a monthly Unwrapped result. The old `/collection` path also opens About the data.
- The homepage banner promotes a published edition in December and the following January. Dismissal is local to that browser and resets for the final report. The Unwrapped navigation link stays available year-round.
- **Optional public controller links** require [privacy and caching checks](unwrapped-production.md#6-enable-public-links). The share page serves the common SPA shell. Check the token-bearing API response separately and exclude token URLs from logs and caching. After verification, set `VNAS_UNWRAPPED_SHARE_ORIGIN=https://vnas-stats.com` and redeploy only the API. Test a limited link signed out, then revoke it.

## 5. Finish the year or roll back

On January 1, 2027 keep the command on `--year 2026`. Confirm the cutoff is exactly `2027-01-01 00:00:00+00` and all 12 months are present, then disable the task. If the feed observation is behind, rerun after it catches up.

For a bad publication, pause the task first and [restore or withdraw the report](unwrapped-production.md#7-correct-or-roll-back). For code issues, roll back the affected frontend or API deployment to a compatible build. Preserve database migrations and keep collection running.
