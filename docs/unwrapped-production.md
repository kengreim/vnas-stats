# Deploy vNAS Unwrapped to production

Already completed the R2 cutover? Use the [2026 launch checklist](launch-2026.md) for the API, About the data, standalone generator and Cloudflare deployment.

Use this runbook for the existing vNAS Stats installation. It assumes the main site is `https://vnas-stats.com`, Coolify serves the API at `https://api.vnas-stats.com`, and the collector already writes to PostgreSQL. Confirm those hosts against your live configuration, especially if the canonical site uses `www`. Run shell commands from the repository root in Bash unless indicated otherwise.

**Launch in December with live year-to-date reports.** Deploy the processor migration, API, frontend and standalone generator. Run `/usr/local/bin/unwrapped_processor --year 2026 --publish` in the generator application and schedule that same command daily. Each successful advance updates the public vNAS and ARTCC reviews, private controller reviews and existing share links together. No redeploy is needed for data updates.

| When | Operator action | What visitors see |
| --- | --- | --- |
| Before launch | [Prepare the release](#1-prepare-the-release) and [update the database and API](#2-update-the-database-and-api-in-coolify) | Existing rankings continue to work. The new API returns an empty year list on first install. |
| Before or at launch | [Deploy the full frontend](#3-deploy-the-full-frontend) | The navigation includes Unwrapped. Until first publication the page says the first year hasn’t been published yet. |
| Daily from launch | [Generate and review](#4-generate-and-review-the-report) | The current publication stays live until a newer report passes validation. |
| At launch | [Publish and verify](#5-publish-and-verify), then [enable sharing](#6-enable-public-links) if desired | Each YTD review shows the UTC cutoff. Reload existing pages to get the latest edition. |
| January 1, 2027 UTC | Confirm the full-year cutoff and disable the schedule | The YTD label disappears. URLs keep working. |
| If anything goes wrong | [Restore or withdraw](#7-correct-or-roll-back) | The previous report returns, or the affected year becomes unavailable. |

If you want to keep the feature out of navigation until launch, stage the frontend build and release it immediately after publication. Publication itself makes the public API data accessible.

## 1. Prepare the release

- Choose one reviewed Git revision for the API, workers, generator and frontend. Record `git rev-parse HEAD`, the previous image tags, Cloudflare deployment ID and current publication UUID. Make sure Git-based builders can fetch the revision. Local commits on `2026-unwrapped` only reach those builders after a push or merge.
- Check whether merging triggers automatic deployment. Coordinate the order below before triggering the release. Preserve the existing database, feed workers, schedules and private network. The repository’s Compose files are unnecessary for this rollout.
- Verify a recent, restorable backup and free space for additional report rows, WAL and build layers. Keep production credentials in runtime secrets. Use an existing private database connection or SSH tunnel for administration.
- Run the checks below in a clean build environment with Rust, Node 26, pnpm 12.29.0, Docker and Playwright Chromium. The browser test creates its own disposable database and simulates VATSIM Connect.

```bash
(cd backend && cargo test --release --locked -p unwrapped_processor -p data_api)
(
  cd frontend && pnpm install --frozen-lockfile &&
  pnpm typecheck &&
  VNAS_TEST_BUILD=1 pnpm test:postgres published.spec.ts story.spec.ts
)
```

### Verify the database

The examples use a local libpq service named `vnas-prod` and a protected password file. Substitute your own configured service or use your existing `PGHOST`, `PGPORT`, `PGUSER` and `PGDATABASE`. The generator has a separate connection setting. Verify both point at the intended writable production database. Keep passwords out of shell history and command arguments.

```bash
export PGSERVICE=vnas-prod
psql -X -v ON_ERROR_STOP=1 <<'SQL'
SELECT current_database(), current_user, inet_server_addr(), inet_server_port(),
       current_setting('server_version'), pg_is_in_recovery(), to_regprocedure('uuidv7()');
SELECT version, description, success FROM _sqlx_migrations ORDER BY version DESC LIMIT 8;
SELECT to_regclass('data_api.sessions'), to_regclass('controller_sessions'),
       to_regclass('session_activity_stats'), to_regclass('datafeed_messages');
SQL
```

Expect the primary, successful migration history, source and session tables, and a resolvable [`uuidv7()` function](https://www.postgresql.org/docs/18/functions-uuid.html). PostgreSQL 18 is the tested target. Resolve any unexpected database, missing prerequisites, failed migration or checksum conflict before proceeding.

## 2. Update the database and API in Coolify

See the [production environment checklist](production-environment.md) for copyable settings by application.

If this deployment includes R2 recovery, use the [two-VM maintenance guide](datafeed-coolify.md) for the feed workers and the ARTCC updater first. Its coordinated cutover replaces steps 1 and 2 below. Confirm recovery before publishing a report.

Use the existing services and [Dockerfile build settings](https://coolify.io/docs/applications/builds/dockerfile). Set the Git base directory to `/backend`. Each Dockerfile below is relative to that directory. Keep the existing worker environment and network settings.

| Service | Dockerfile | Startup behavior |
| --- | --- | --- |
| Feed processor | `Processor.Dockerfile` | Sole owner of the shared SQLx migrations. Applies them before processing queued feeds. |
| Feed fetcher | `Fetcher.Dockerfile` | Connects and collects feeds |
| ARTCC updater, if deployed | `ArtccUpdater.Dockerfile` | Connects and serves directory updates |
| Rust API | `Api.Dockerfile` | Connects without migrating. Exposes HTTP on container port 8080 |
| Unwrapped generator | [`Unwrapped.Dockerfile`](../backend/Unwrapped.Dockerfile) | Stays idle. Each command generates a private candidate or publishes with `--publish`. |

**Before restarting services**, check log handling. Older builds of the ARTCC updater and feed workers log their loaded configuration at INFO. Use `RUST_LOG=warn` as a conservative launch setting on these services and the API until sensitive fields are redacted. Confirm the effective filter and check your log and telemetry sinks. Keep OAuth credentials on the API only. If prior logs contain credentials, restrict access and rotate the affected secrets.

1. **One-time transition without R2** — Deploy the connect-only ARTCC updater first if installed. Leave the existing fetcher running until the new processor applies the migrations. The new fetcher requires the ingestion table even in direct-only mode. The legacy fetcher and updater check embedded migration lists at startup and can fail on restart after the database advances. For a fresh installation, start with the processor to create the schema.
2. Redeploy the [datafeed processor](../backend/datafeed_processor/src/main.rs) with migration privileges. Keep the fetcher running during this restart. Confirm the processor starts and drains the queue. If migration fails, resolve the error before starting dependent services. After migration, replace the old fetcher with the new one, leaving `VNAS_R2_ROLE` unset for direct-only collection. Run only one fetcher and verify new enqueues.
3. Check the [report](../backend/shared/migrations/20261216000000_create_unwrapped.sql), [share-link](../backend/shared/migrations/20261216010000_create_unwrapped_share_links.sql) and [year-to-date](../backend/shared/migrations/20261218000000_publish_unwrapped_ytd.sql) migrations. All three versions must return `success = t`. Use the embedded migrator to keep SQLx history consistent.

```bash
psql -X -v ON_ERROR_STOP=1 <<'SQL'
SELECT version, success FROM _sqlx_migrations
WHERE version IN (20261216000000, 20261216010000, 20261218000000) ORDER BY version;
SELECT year, report_id, validated_at FROM unwrapped.publications ORDER BY year DESC;
SELECT count(*) AS queued, min(created_at) AS oldest_queued FROM datafeed_queue;
SQL
```

For later schema changes, rebuild the processor with the updated `backend/shared/migrations/` directory and deploy it before services that require the new schema. Include this directory in the processor's build triggers. A calculation-only change needs just the generator redeployed.

### Configure the standalone generator

Create a separate Dockerfile application in Coolify using the same Git revision and private database network. Use base directory `/backend` and Dockerfile location `Unwrapped.Dockerfile`. Keep the default start command and a single running instance. There is no public domain, port mapping, HTTP health check or persistent volume. The image runs `sleep infinity` as an unprivileged user under Tini. Starting the container makes no database connection.

Set the runtime secret `VNAS_STATS__POSTGRES__CONNECTION_STRING` to the private database URI reachable from this container. Give the publishing job its own database role. For example, run the following as the table owner, replacing `unwrapped_job` with the existing role name. The first group allows private generation. The second enables the checks and atomic publication for `--publish`. Do not grant the publication writes to the API.

```sql
GRANT USAGE ON SCHEMA public, unwrapped TO unwrapped_job;
GRANT SELECT ON session_activity_stats, controller_sessions, callsign_sessions,
    facilities, facility_positions TO unwrapped_job;
GRANT INSERT ON unwrapped.reports, unwrapped.network_stats, unwrapped.artcc_stats,
    unwrapped.controller_stats, unwrapped.controller_artcc_stats TO unwrapped_job;
GRANT SELECT (report_id) ON unwrapped.reports TO unwrapped_job;

GRANT SELECT ON unwrapped.reports, unwrapped.network_stats, unwrapped.artcc_stats,
    unwrapped.controller_stats, unwrapped.controller_artcc_stats TO unwrapped_job;
GRANT UPDATE (validated_at) ON unwrapped.reports TO unwrapped_job;
GRANT SELECT, INSERT, UPDATE ON unwrapped.publications TO unwrapped_job;
```

Deploy and check `/usr/local/bin/unwrapped_processor --help` in the Coolify terminal. This checks the executable. [Step 4](#4-generate-and-review-the-report) verifies database access and scheduling.

### Configure the API

Keep the existing OTLP exporter configuration. Enter these values as runtime variables in Coolify. Register the exact callback on the live VATSIM Connect client and confirm it allows the `vatsim_details` scope.

| Variable | Production value |
| --- | --- |
| `VNAS_STATS__POSTGRES__CONNECTION_STRING` | Existing private PostgreSQL URI for the API |
| `VNAS_STATS__OAUTH__CLIENT_ID` | Numeric live client ID |
| `VNAS_STATS__OAUTH__CLIENT_SECRET` | Live client secret |
| `VNAS_STATS__OAUTH__ENVIRONMENT` | `Live` |
| `VNAS_STATS__OAUTH__REDIRECT_URL` | `https://api.vnas-stats.com/v1/auth/callback` |
| `VNAS_STATS__OAUTH__FRONTEND_LOGIN_SUCCESS_URL` | `https://vnas-stats.com/` |
| `RUST_LOG` | `warn` for the initial rollout |
| `VNAS_UNWRAPPED_SHARE_ORIGIN` | Leave absent until step 6. An empty variable can prevent startup. |

The API role needs schema access, reads of report and publication tables, and read/write access to `data_api.sessions`. Sharing adds reads, inserts and updates on `unwrapped.share_links`. Retain existing live statistics permissions. Keep publication rights with the operator. The standard API build omits `unwrapped-preview`. Leave `VNAS_UNWRAPPED_PREVIEW_REPORT_ID` unset.

Route the API hostname over HTTPS to port 8080. Configure `GET /health` as the health check. Preserve the browser’s `Origin`, cookies and response headers through the proxy. Bypass edge caching on `/v1/auth/*` and `/v1/unwrapped/*` for launch. Redact OAuth callback query strings, cookies, authorization headers and private response bodies from logs.

```bash
SITE=https://vnas-stats.com
API=https://api.vnas-stats.com
curl -fsS -o /dev/null -w 'health %{http_code}\n' "$API/health"
curl -fsS "$API/v1/unwrapped/years"
curl -si -H "Origin: $SITE" "$API/v1/auth/me"
curl -si -H "Origin: $SITE" "$API/v1/unwrapped/2026/me"
```

Expect 200 for health and years, with `[]` before first publication. Both anonymous identity requests should return 401, `Access-Control-Allow-Origin` matching the site, `Access-Control-Allow-Credentials: true` and `Cache-Control: private, no-store`. A healthy process alone does not establish that the schema or permissions are correct.

## 3. Deploy the full frontend

Build with the API origin set at build time. Remove `VITE_PUBLIC_ONLY` and `VITE_UNWRAPPED_PREVIEW_YEAR` from the deployment environment and any Vite environment files. Never put secrets in `VITE_*` settings.

```bash
(
  set -e
  cd frontend
  unset VITE_PUBLIC_ONLY VITE_UNWRAPPED_PREVIEW_YEAR
  pnpm install --frozen-lockfile
  VITE_API_BASE_URL=https://api.vnas-stats.com pnpm build
  test -s dist/index.html && test -s dist/_headers
)
```

Use the existing production Cloudflare project. **Deploy `frontend/dist/`.** The feedback ZIP and `frontend/preview/dist/` contain a frozen snapshot and fictional controllers.

- **Workers Static Assets** is the configuration checked into [wrangler.toml](../frontend/wrangler.toml). Run the existing deployment pipeline from `frontend/`, or use `wrangler deploy` there with an authenticated Wrangler CLI after confirming the account and Worker name `vnas-stats`. Keep the [SPA navigation fallback](https://developers.cloudflare.com/workers/static-assets/routing/single-page-application/).
- **Cloudflare Pages** can serve the same output if that is the existing production host. Use `frontend` as the root directory, `pnpm build` as the build command and `dist` as the output. Preserve [Pages SPA fallback](https://developers.cloudflare.com/pages/configuration/serving-pages/) by keeping the top-level `404.html` absent. No nginx service is needed on Cloudflare.

Open the production hostname directly and reload `/unwrapped/2026`. Check the homepage and a historical Iron Mic month. Sign in from the production domain, verify the callback returns to your original page, reload and sign out. The API trusts one frontend origin for credentialed requests. A preview hostname cannot validate this flow.

## 4. Generate and review the report

### Check feed completeness

Before launching in December, check that the queue drains, recent enqueues and processing continue, and the latest observation is plausible. The pre-year-end queue count below includes all pending messages during December. For the final run, confirm the database clock and the latest processed observation have reached `2027-01-01 00:00:00+00`. Check that older messages have drained and that the feed is healthy across midnight. An open controller session counts only through its last observation. Give active sessions time to receive a post-midnight update.

```bash
psql -X -v ON_ERROR_STOP=1 <<'SQL'
SET TIME ZONE 'UTC';
SELECT now(), max(observed_at) AS last_observation FROM session_activity_stats;
SELECT count(*) AS queued_before_year_end FROM datafeed_queue
WHERE updated_at < '2027-01-01 00:00Z';
SELECT max(enqueued_at) AS last_enqueue, max(processed_at) AS last_processed
FROM datafeed_messages;
SQL
```

For a coverage review during the year, replace the upper boundary below with the actual report cutoff to exclude future time. Run the query against the retained message history, preferably on a recent copy if the table is large. It includes the year boundaries so missing time at either end is visible. Investigate unexpected gaps with collection logs or backups. The `observed_at` values can stay unchanged for hours while collection continues. A gap between distinct observations alone is inconclusive.

```sql
WITH events(t) AS (
    SELECT '2026-01-01 00:00Z'::timestamptz
    UNION ALL SELECT enqueued_at FROM datafeed_messages
        WHERE enqueued_at >= '2026-01-01 00:00Z' AND enqueued_at < '2027-01-01 00:00Z'
    UNION ALL SELECT '2027-01-01 00:00Z'::timestamptz
), gaps AS (
    SELECT lag(t) OVER (ORDER BY t) AS previous, t FROM events
)
SELECT previous, t, t - previous AS gap FROM gaps
WHERE previous IS NOT NULL ORDER BY gap DESC LIMIT 10;
```

### Run or schedule generation

For a private rehearsal, run `/usr/local/bin/unwrapped_processor --year 2026` in the terminal and [review the candidate](#review-one-report). You can use `--cutoff 2026-12-15T00:00:00Z` for a fixed upper bound. Leave the cutoff off the scheduled task. Use the following task when you are ready to publish.

In the **Unwrapped generator** application, open [Scheduled Tasks](https://coolify.io/docs/applications/operations/scheduled-tasks) and add a task. To run only once, you can also execute the same command directly in the application's terminal.

| Setting | Value |
| --- | --- |
| Name | Unwrapped 2026 |
| Command | `/usr/local/bin/unwrapped_processor --year 2026 --publish` |
| Frequency for daily publication | `15 0 * * *` for 00:15 in the deployment server’s time zone. Confirm UTC or adjust the schedule. |
| Container | The standalone Unwrapped application |

Use **Execute now** while the container is running. Coolify executes the command inside the container, so omit `docker exec`. Inspect the exit status and output under **Recent executions**. Confirm the report UUID in the intended database. The process exits after each run while the container remains available for the next task.

A daily run prints `2026 year-to-date report <UUID> (published)`. Record its UUID and UTC cutoff. The report ends at the earliest of the next January 1 UTC, database transaction time, the latest processed observation and any explicit cutoff. The generator reconciles controller time and peak staffing, checks the stored row counts and requires mapped activity. An error rolls back all writes. Concurrent publication attempts fail fast while readers continue to use the previous report. Investigate failures or a persistently stale cutoff and retry after the issue clears.

**January 1 handoff.** Keep the same year and command. When the clock and processed feed have both reached January 1, 2027 at 00:00 UTC, the next advance prints `2026 full-year report <UUID> (published)`. Verify the cutoff, 12 completed months, and feed health across midnight. If processing lags, wait for it to catch up and use **Execute now** again. Repeated or older cutoffs print `No change` and create no duplicate report. The scheduled job cannot replace a full-year report. After verification disable the task and optionally stop the idle container.

The database retains revisions for rollback. Monitor storage. If you prefer human review of the final edition, pause automatic publishing before midnight UTC and use the private command and the manual procedure below. A correction at the same cutoff also uses that procedure.

### Review one report

```bash
YEAR=2026
read -rp 'Report UUID: ' REPORT
psql -X -v year="$YEAR" -v target="$REPORT" -f docs/ops/unwrapped-review.sql
```

The [read-only review](ops/unwrapped-review.sql) prints aggregate checks without names or CIDs. Save the current publication UUID, if any, for rollback. Investigate missing or inconsistent data. For a live issue, pause the task and use step 7.

- Verify the exact UUID, year, start, cutoff, calculation `1.6`, schema `3`, and the number of completed UTC months (11 in December, 12 for the full year). A private candidate has an empty `validated_at`. A published report has a validation timestamp and its UUID matches `current_publication`.
- Expect matching controller counts and local row counts, zero peak difference and zero time differences to rounding precision. The ARTCC reconciliation includes unmapped time. Controllers who visited multiple ARTCCs appear in multiple local counts.
- Review excluded, overlapping and unmapped rows, facility coverage, peak staffing and plausible hours against previous rehearsals. Check ZOA and several other ARTCCs against known activity. Reconcile selected monthly winners with the live Iron Mic history. The full-year calculation uses the entire UTC interval.
- Review public output with the [local preview procedure](2026-unwrapped.md#local-rehearsal) on a private copy if needed. Keep preview endpoints off production. Record the review outcome, approver, commit, target UUID and previous UUID in the release log.

## 5. Publish and verify

If the job printed `(published)`, skip to [verification](#verify-the-live-report). Use the SQL script only for a private candidate you reviewed and want to promote manually.

### Manual publication

The [publication script](ops/unwrapped-publication.sql) changes live data. Run it as the release operator from the repository root. It uses a temporary table and briefly locks publication writes. It checks the expected prior ID, year, cutoff, version and presence of all four result sets. **Running `publish` records your approval** and switches the year in one transaction. The script cannot evaluate feed quality for you.

For the **first release of this year** use `expected=none`. If the review shows a current publication, follow the correction procedure in step 7.

```bash
psql -X -v action=publish -v year="${YEAR:?}" -v expected=none \
  -v target="${REPORT:?}" -f docs/ops/unwrapped-publication.sql
```

Check that the command succeeded, printed the intended `current_report` and ended with `COMMIT`. On an error or lost connection, re-read the publication before retrying. The API resolves the publication on each new request. There is no restart or frontend rebuild for a data change.

### Verify the live report

Run the following with `curl` and `jq`. Set `REPORT` to the expected live UUID after any correction or restore.

```bash
(
  set -euo pipefail
  API=https://api.vnas-stats.com
  curl -fsS "$API/v1/unwrapped/years" |
    jq -e --arg id "$REPORT" --argjson yr "$YEAR" 'any(.[]; .year == $yr and .reportId == $id)'
  for path in vnas artccs artccs/ZOA; do
    curl -fsS "$API/v1/unwrapped/$YEAR/$path" |
      jq -e --arg id "$REPORT" '.report.reportId == $id and .report.schemaVersion == 3'
  done
  curl -sS -o /dev/null -w 'Anonymous personal report, expect 401: %{http_code}\n' \
    "$API/v1/unwrapped/$YEAR/me"
  curl -sS -o /dev/null -w 'Preview route, expect 404: %{http_code}\n' \
    "$API/v1/unwrapped/preview/$YEAR/vnas"
)
```

Verify the site in a fresh browser session before announcing it.

- Signed out, open `/unwrapped`, switch to ZOA and reload `/unwrapped/2026/artccs/ZOA` directly. Check the year, hours, calendar, peak counts, records, annual Iron Mic podium and monthly results. YTD reviews, PNGs and public links should show the same reporting cutoff. Final reports should have no YTD label. Check desktop scrolling and a narrow screen.
- Sign in at `/unwrapped/2026/me` with an eligible account. Check the return path, personal totals, comparisons and PNG download. Confirm changing the time zone leaves UTC day totals unchanged. Sign out and confirm that personal data disappears, including after refreshing another tab.
- Watch API errors, database load, feed queue age and the live rankings through launch. Keep tokens, personal reports and screenshots of private statistics out of the release log.

## 6. Enable public links

The site can launch with sharing disabled. Public vNAS and ARTCC reports and PNG exports work independently of public links.

1. Review the [privacy notice](../frontend/src/components/Privacy.tsx). Exclude `/unwrapped/{year}/share/{token}` and `/v1/unwrapped/{year}/share/{token}` from access logs, telemetry, analytics and caches. Treat complete URLs as credentials. Verify with a dummy token before issuing real links.
2. Deploy the frontend. If Cloudflare injects Web Analytics, use a [Configuration Rule](https://developers.cloudflare.com/rules/configuration-rules/settings/) with **Disable Real User Monitoring (RUM)** enabled for the share pages. Use the same match for a cache bypass rule if needed. Keep the existing API cache bypass.

   ```text
   (http.host eq "vnas-stats.com" and http.request.uri.path wildcard "/unwrapped/*/share/*")
   ```

   Confirm the deployed [frontend header rules](../frontend/public/_headers) survive [Cloudflare asset handling](https://developers.cloudflare.com/workers/static-assets/headers/) and SPA fallback. Expect `private, no-store`, `noindex, nofollow`, `no-referrer` and `script-src 'self'`. Inspect the HTML for injected analytics scripts, including `static.cloudflareinsights.com`.

   ```bash
   curl -sS -i -H 'Sec-Fetch-Mode: navigate' \
     https://vnas-stats.com/unwrapped/2026/share/header-check
   ```

3. Set `VNAS_UNWRAPPED_SHARE_ORIGIN=https://vnas-stats.com` as a runtime variable on the API and redeploy it. It must match the login success origin exactly. Check both routes signed out.

   ```bash
   for path in me/shares share/header-check; do
     curl -sS -D - -o /dev/null "https://api.vnas-stats.com/v1/unwrapped/2026/$path" |
       grep -iE '^(HTTP/|cache-control:|referrer-policy:|x-robots-tag:)'
   done
   ```

   Expect `401` for management and `404` for the dummy recipient token. Both should include the cache, referrer and robots protections. A `404` on management suggests the sharing routes are still disabled.
4. Sign in and open **My year → Share my Unwrapped** (or **Share** on mobile). Check that the PNG updates when you change fields (expand **Choose stats** on mobile). Check **Copy PNG** and **Save PNG** before selecting **Create public link**. Copy the URL before closing. Open it signed out, check the fields, edit, replace and revoke it. Verify the old URLs stop working. Only the token hash is stored. The full URL is returned once.

To disable all public links, remove the variable and redeploy the API. This also disables management routes. Stored links remain in the database and can work again when re-enabled. Revoke compromised links. Downloaded images cannot be recalled.

## 7. Correct or roll back

**Pause the scheduled task first.** Otherwise it can republish a withdrawn year or advance a restored snapshot at the next run. Before each action, read the live UUID again. Keep the same `YEAR` and use **only the command for the intended action**. Never select a report by generation time alone.

```bash
psql -X -v year="${YEAR:?}" <<'SQL'
SELECT year, report_id, validated_at FROM unwrapped.publications WHERE year = :'year';
SQL
read -rp 'Currently published UUID: ' LIVE
```

**Publish a correction.** Generate and review the new candidate first. Keep the old UUID for recovery.

```bash
psql -X -v action=publish -v year="${YEAR:?}" -v expected="${LIVE:?}" \
  -v target="${REPORT:?}" -f docs/ops/unwrapped-publication.sql
```

**Restore an approved edition.** Use the previously recorded UUID. If the year is currently withdrawn, supply `-v expected=none` instead.

```bash
read -rp 'Previously validated UUID: ' PREVIOUS
psql -X -v action=restore -v year="${YEAR:?}" -v expected="${LIVE:?}" \
  -v target="${PREVIOUS:?}" -f docs/ops/unwrapped-publication.sql
```

**Withdraw a year**, for example if the first release is wrong and there is no prior report. This removes the publication pointer and retains the reports and links.

```bash
psql -X -v action=withdraw -v year="${YEAR:?}" -v expected="${LIVE:?}" \
  -v target=none -f docs/ops/unwrapped-publication.sql
```

Repeat the API and browser checks. After withdrawal, the year should disappear from `/years`, its public recap should return 404 and linked reports should be unavailable. Corrections and restores update what existing links show, subject to the owner's original field choices. Purge any stale edge entries and reload open tabs.

For an application failure, restore the previous Cloudflare deployment and compatible API image. Keep the report tables, live session data, share records and SQLx history intact. If the processor needs to go back, use a build that still includes all applied migrations. Keep the fetcher and updater on versions that connect without migrating. Confirm the feed queue drains and Iron Mic continues updating.

For another year, update the UTC dates, review the calculation rules and confirm both the frontend and publication script support that release’s schema and calculation version. The script deliberately checks the versions used for this launch.
