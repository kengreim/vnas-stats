# Production environment variables by application

Use this checklist to prepare the first R2 rollout. Follow the [Coolify maintenance playbook](datafeed-coolify.md) for the stop commands, Docker upgrade and recovery checks. The [Unwrapped launch guide](unwrapped-production.md) covers the separate report and sharing rollout.

## What to change before maintenance

| Application | Action for the first R2 rollout |
| --- | --- |
| Backup fetcher on a separate VM | Configure four R2 values, start it and verify uploads before stopping production collection. |
| Production fetcher in Coolify | Stage the primary role, read-only R2 credentials, spool path and persistent volume. Optionally configure Discord. |
| Datafeed processor in Coolify | Add `VNAS_R2_ROLE=primary`. Keep the existing database connection with migration privileges. |
| ARTCC updater in Coolify | Check `RUST_LOG=warn`. Replace the legacy build if it still runs migrations. |
| PostgreSQL, API, Unwrapped generator and Cloudflare Pages | Leave unchanged for R2 recovery. |

1. Pause automatic deployments and any automation that could replace the workers. Prepare the values below. Replace placeholders with the existing service credentials or newly issued R2 keys. Keep secrets out of Git and Docker builds. Use runtime variables for the backend.
2. Verify the backup has been uploading for at least a minute. Stage Coolify changes that can be saved without restarting or replacing a container. Defer any change that triggers deployment until that service's turn.
3. Follow [the legacy worker shutdown sequence](datafeed-coolify.md#4-stop-legacy-collection-once). Prevent both old workers from restarting, stop the fetcher, wait for the queue to drain, then stop the processor.
4. Ensure the connect-only ARTCC updater is in place before the new processor migrates. Deploy the processor first, verify it is waiting, then deploy the primary fetcher. If Coolify cannot deploy until Docker is upgraded, keep the old workers stopped through the upgrade.

Use the same Git revision for both fetchers and the processor. Coolify backend applications use base directory `/backend`. Keep existing network and database settings. Each database URI below points to the same production database using the appropriate application's role.

## Backup fetcher on the separate VM

For Compose, create `~/.config/vnas/r2-backup.env` outside the repository with permissions `0600`. For the [standalone LXC service](datafeed-lxc.md), use `/etc/vnas/backup.env` instead. Use an **Object Read & Write** key scoped to the private backup bucket. Use the account or jurisdiction S3 endpoint without a bucket path. Both fetchers must use the same endpoint and bucket.

```dotenv
VNAS_R2_ENDPOINT=https://ACCOUNT_ID.r2.cloudflarestorage.com
VNAS_R2_BUCKET=vnas-datafeed-backup
VNAS_R2_ACCESS_KEY_ID=BACKUP_ACCESS_KEY
VNAS_R2_SECRET_ACCESS_KEY=BACKUP_SECRET
```

[Backup Compose](../backend/compose.backup.yaml) supplies `VNAS_R2_ROLE=backup`, a named volume and `VNAS_R2_SPOOL=/var/lib/vnas`, 15-second polling and logging settings. The backup logs locally when `OTEL_EXPORTER_OTLP_ENDPOINT` is absent. Keep production database credentials off this VM. Run one uploader. A seven-day expiration rule on `vnas-polls/v1/` is a starting point. Retain objects longer than the longest expected outage plus recovery time.

## Production fetcher in Coolify

Use `Fetcher.Dockerfile` and a separate **Object Read Only** key scoped to the same bucket.

```dotenv
VNAS_STATS__POSTGRES__CONNECTION_STRING=postgres://USER:PASSWORD@HOST:5432/DATABASE
VNAS_R2_ROLE=primary
VNAS_R2_ENDPOINT=https://ACCOUNT_ID.r2.cloudflarestorage.com
VNAS_R2_BUCKET=vnas-datafeed-backup
VNAS_R2_ACCESS_KEY_ID=PRIMARY_READ_ONLY_ACCESS_KEY
VNAS_R2_SECRET_ACCESS_KEY=PRIMARY_READ_ONLY_SECRET
VNAS_R2_SPOOL=/var/lib/vnas
RUST_LOG=warn,datafeed_fetcher=info
```

**Mount a persistent volume at `/var/lib/vnas` before starting the primary.** Reuse it on future deployments so buffered polls survive container replacement. Use a direct or session-pooled PostgreSQL connection. Transaction pooling breaks the session lock and temporary tables.

These optional settings show the defaults in seconds.

```dotenv
VNAS_STATS__FETCHER__INTERVAL_SECONDS=15
VNAS_R2_GAP_SECONDS=65
VNAS_R2_CRITICAL_GAP_SECONDS=360
```

For [critical gap alerts](datafeed-r2.md#critical-alerts), optionally set this secret on the production fetcher only. Omit the variable entirely if unused.

```dotenv
VNAS_R2_ALERT_WEBHOOK_URL=https://discord.com/api/webhooks/ID/TOKEN?wait=true
```

With these defaults, recovery starts when consecutive production polls are more than 65 seconds apart. Discord alerts are sent after recovery commits if the largest remaining interval exceeds 360 seconds. The database audit and critical logs work without a webhook.

## Datafeed processor in Coolify

Use `Processor.Dockerfile`. The processor applies all pending shared migrations, including Unwrapped. The primary role makes it wait for the fetcher to complete reconciliation before processing queued polls. This setting persists in the database once enabled. Use the [rollback procedure](datafeed-r2.md#returning-to-direct-only-operation) to disable recovery.

```dotenv
VNAS_STATS__POSTGRES__CONNECTION_STRING=postgres://USER:PASSWORD@HOST:5432/DATABASE
VNAS_R2_ROLE=primary
RUST_LOG=warn,datafeed_processor=info
```

Only the fetchers need R2 credentials. The processor needs no additional volume.

## ARTCC updater in Coolify

Use `ArtccUpdater.Dockerfile`. Keep the log level at `warn` because this service logs its configuration, including its database URI, at INFO.

```dotenv
VNAS_STATS__POSTGRES__CONNECTION_STRING=postgres://USER:PASSWORD@HOST:5432/DATABASE
RUST_LOG=warn
```

## Data API in Coolify

Use `Api.Dockerfile`. Keep the VATSIM Connect credentials on the API only. Use the registered callback URL and the numeric live client ID.

About the data needs [read access to ingestion, recovery, session and daily statistics data](launch-2026.md#2-deploy-the-existing-api-application-in-coolify). It requires no additional environment variables.

```dotenv
VNAS_STATS__POSTGRES__CONNECTION_STRING=postgres://USER:PASSWORD@HOST:5432/DATABASE
VNAS_STATS__OAUTH__CLIENT_ID=YOUR_NUMERIC_CLIENT_ID
VNAS_STATS__OAUTH__CLIENT_SECRET=YOUR_CLIENT_SECRET
VNAS_STATS__OAUTH__ENVIRONMENT=Live
VNAS_STATS__OAUTH__REDIRECT_URL=https://api.vnas-stats.com/v1/auth/callback
VNAS_STATS__OAUTH__FRONTEND_LOGIN_SUCCESS_URL=https://vnas-stats.com/
RUST_LOG=warn
```

Keep `VNAS_UNWRAPPED_PREVIEW_REPORT_ID` unset in production. Omit `VNAS_UNWRAPPED_SHARE_ORIGIN` entirely until public sharing is ready. An empty value can prevent startup. When enabling sharing, set it to the exact frontend origin and redeploy the API.

```dotenv
VNAS_UNWRAPPED_SHARE_ORIGIN=https://vnas-stats.com
```

## OpenTelemetry in Coolify

Preserve the existing values for each production fetcher, processor, ARTCC updater and API deployment. Keep service names distinct and treat any authentication headers as secrets.

```dotenv
OTEL_SERVICE_NAME=EXISTING_SERVICE_NAME
OTEL_EXPORTER_OTLP_ENDPOINT=EXISTING_COLLECTOR_ENDPOINT
OTEL_EXPORTER_OTLP_HEADERS=EXISTING_COLLECTOR_HEADERS
```

## Unwrapped report generator in Coolify

Use `Unwrapped.Dockerfile` with a dedicated [report publishing role](unwrapped-production.md#configure-the-standalone-generator). The generator only needs its database URI.

```dotenv
VNAS_STATS__POSTGRES__CONNECTION_STRING=postgres://REPORT_USER:PASSWORD@HOST:5432/DATABASE
```

The scheduled command supplies the year and publication option. Resume publication after verifying feed recovery.

```bash
/usr/local/bin/unwrapped_processor --year 2026 --publish
```

## Frontend on Cloudflare Pages

Set the public API origin at build time.

```dotenv
VITE_API_BASE_URL=https://api.vnas-stats.com
```

Leave `VITE_PUBLIC_ONLY` and `VITE_UNWRAPPED_PREVIEW_YEAR` unset in production. Keep secrets out of all `VITE_*` variables.

## PostgreSQL in Coolify

Keep the existing environment variables, database, networking and storage. The processor applies the schema changes at startup.
