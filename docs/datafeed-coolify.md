# Deploy the R2 backup and upgrade Docker on the Coolify server

Use two SSH sessions. **Backup VM** means a separate guest with outbound internet access, running either Docker Compose or the [standalone LXC service](datafeed-lxc.md). **Production** means the Coolify host running the current vNAS PostgreSQL database, processor and fetcher. Keep the backup guest running throughout the work. Expect the site to be stale or unavailable during production downtime.

**First deployment** — start the backup, stop both old workers, deploy the new processor and primary, verify recovery, then upgrade Docker. If the gateway bug already prevents Coolify deployments, leave the old workers stopped and do the Docker upgrade before deploying the new workers. **Later maintenance** — once both new workers are verified, check steps 1 and 2, set the container variables and SQL helper from step 4, then run steps 6 and 7.

## 1. Prepare access, backups and release

- Keep SSH access independent of Coolify. Verify a restorable backup of the vNAS database and a separate [Coolify instance backup](https://coolify.io/docs/core/instance-management/update). Save Coolify's `APP_KEY` separately. Record the installed versions and image tags. Do not combine this with a PostgreSQL major upgrade.
- Pause automatic deployments, deploy hooks and auto-healing that could replace workers mid-cutover. Pause any scheduled Unwrapped publication during the outage. Ensure no other deployments are running.
- Make the tested Git commit available to both hosts. The branch is `datafeed-fetcher-high-availability-r2` until merged. A local commit must be pushed before Coolify can build it. Pin both applications and the backup VM to the same revision. From the checkout, record `git rev-parse HEAD`. If a local-only branch is being used, push it **after** checking deploy triggers.
- Run `date -u` and `timedatectl show -p NTPSynchronized` on both machines, or check your NTP service. Resolve skew before cutover. Check `docker context show`, `docker info` and Docker disk space on both hosts. Leave room for build layers, buffered polls, temporary PostgreSQL tables and WAL.
- Keep existing production database storage, credentials and networks. The two feed applications change. Check the ARTCC updater once if you still run the older migration-owning build. The processor applies **all** pending shared SQLx migrations, including Unwrapped if it has not shipped yet. Review [the migrations](../backend/shared/migrations) before scheduling downtime. This does not publish reports or require a frontend deployment.

## 2. Start and prove coverage on the backup VM

Use a dedicated **private** R2 bucket and two [bucket-scoped S3 keys](https://developers.cloudflare.com/r2/api/tokens/). Give the backup VM **Object Read & Write** and production **Object Read only**. Configure an [expiration rule](https://developers.cloudflare.com/r2/buckets/object-lifecycles/) for `vnas-polls/v1/`, for example seven days. Retain objects longer than the longest expected outage and recovery. They contain controller information.

For a standalone Proxmox LXC, use the [Debian 13 systemd instructions](datafeed-lxc.md) in place of the Compose commands below, then continue with step 3.

On the backup VM, use an up-to-date checkout and Docker Compose v2. Run these commands from the repository root. Create a file outside the repository with the backup key. Do not copy production Postgres credentials to this VM.

```bash
cd backend
umask 077
mkdir -p "$HOME/.config/vnas"
backup_env="$HOME/.config/vnas/r2-backup.env"
touch "$backup_env"
chmod 600 "$backup_env"
nano "$backup_env"
```

```dotenv
VNAS_R2_ENDPOINT=https://ACCOUNT_ID.r2.cloudflarestorage.com
VNAS_R2_BUCKET=YOUR_PRIVATE_BUCKET
VNAS_R2_ACCESS_KEY_ID=BACKUP_ACCESS_KEY
VNAS_R2_SECRET_ACCESS_KEY=BACKUP_SECRET
```

Use the exact account or jurisdiction endpoint from Cloudflare, without a bucket path. The [backup Compose file](../backend/compose.backup.yaml) builds `Fetcher.Dockerfile` with the backup role, a persistent volume and no published ports. Run only one uploader for this bucket prefix.

```bash
backup_compose() {
  docker compose --env-file "$HOME/.config/vnas/r2-backup.env" -f compose.backup.yaml "$@"
}
backup_compose config -q
backup_compose up -d --build --wait
backup_compose ps
backup_compose exec -T backup wget -qO- http://127.0.0.1:3000/health
backup_compose exec -T backup df -h /var/lib/vnas
```

**Go/no-go check** — wait at least a minute. Repeat the health command and confirm both timestamps advanced and `retrying=false`. In R2, confirm several new `.json.zst` objects about 15 seconds apart under `vnas-polls/v1/YYYY/MM/DD/HH/` in UTC. For later maintenance, repeat the checks against the existing backup. Leave it running. Do not run `down -v`.

## 3. Stage the production settings before downtime

Use the [per-application environment checklist](production-environment.md) to prepare the values. If saving a setting or adding a volume triggers a deployment, make that change when the service is due to deploy.

**One-time compatibility check.** The older `master` ARTCC updater calls `initialize_db(&config.postgres, true)` at startup. Its older embedded SQLx migration list can cause startup to fail after the schema advances. If that build is still deployed, update the ARTCC updater from the new revision with `/backend` and `ArtccUpdater.Dockerfile` before step 5. If deployments are blocked, do this immediately after the Docker upgrade, before the new processor starts. Keep its existing database and network settings and use `RUST_LOG=warn` because older builds log their configuration at INFO. Check connectivity and updater logs. If the new build includes [configuration archival](production-environment.md#artcc-configuration-archive-rollout), wait for the processor migration before running the updater’s scheduled task. Skip this if the updater is absent or already runs the connect-only build. The older API already connects without running migrations. No API or Cloudflare Pages rollout is required for recovery.

In Coolify, edit the two existing [Dockerfile applications](https://coolify.io/docs/applications/builds/dockerfile). Keep one instance of each. Stage the changes without starting overlapping deployments. Use the existing database URL, logging and OpenTelemetry settings. Both workers need `RUST_LOG`. Include `datafeed_fetcher=info` and `datafeed_processor=info` in their respective filters during maintenance.

| Setting | Processor | Production fetcher |
| --- | --- | --- |
| Base Directory | `/backend` | `/backend` |
| Dockerfile Location relative to base | `Processor.Dockerfile` | `Fetcher.Dockerfile` |
| `VNAS_R2_ROLE` | `primary` | `primary` |
| `VNAS_STATS__POSTGRES__CONNECTION_STRING` | Existing vNAS database | Same database, direct or session-pooled connection |
| R2 runtime settings | None | Four names from step 2 with **read-only** keys |
| Persistent storage | No new mount | Named volume at `/var/lib/vnas` |
| `VNAS_R2_SPOOL` | Unset | `/var/lib/vnas` |
| `VNAS_STATS__FETCHER__INTERVAL_SECONDS` | Unset | `15` |
| `VNAS_R2_GAP_SECONDS` | Unset | `65` |
| `VNAS_R2_CRITICAL_GAP_SECONDS` | Unset | `360` |
| `VNAS_R2_ALERT_WEBHOOK_URL` | Unset | Optional secret HTTPS endpoint accepting a JSON `content` field |

Use runtime secrets for keys and webhook URLs. With no webhook configured, critical events are still logged, persisted and sent on the PostgreSQL notification channel. See [critical alerts](datafeed-r2.md#critical-alerts) for retry behavior. Add the [persistent volume](https://coolify.io/docs/core/persistent-storage/storage-mounts/overview) **before** the first primary start. Use the same mount on future deployments. The primary needs a persistent PostgreSQL session for its lock and temporary tables. Transaction-mode pooling is incompatible.

Health endpoints bind to loopback **inside** each container. For an in-container liveness probe use `wget -qO- http://127.0.0.1:3000/live` on the primary and `wget -qO- http://127.0.0.1:3000/health` on the processor. The primary's `/health` is a readiness check that can legitimately return 503 while catching up. Do not attach automatic restarts to that check or expose the endpoints publicly.

## 4. Stop legacy collection once

On production, identify the two worker containers and the **vNAS** PostgreSQL container. Coolify's own database is separate. Run the following as a Docker-capable operator. Replace the example values with the actual names or IDs and role. Use a private database console if socket authentication differs.

```bash
docker ps --format 'table {{.ID}}\t{{.Names}}\t{{.Image}}\t{{.Command}}'
FETCHER='old-vnas-fetcher'
PROCESSOR='old-vnas-processor'
DB='vnas-postgres'
DB_USER='vnas-database-role'
DB_NAME='vnas-database-name'
vnas_sql() {
  docker exec -i "$DB" psql -X -w -v ON_ERROR_STOP=1 -U "$DB_USER" -d "$DB_NAME" "$@"
}
docker inspect -f '{{.Name}} {{.Path}} {{json .HostConfig.RestartPolicy}}' "$FETCHER" "$PROCESSOR"
docker exec "$FETCHER" wget -qO- http://127.0.0.1:3000/health
vnas_sql -c 'SELECT max(enqueued_at) AS last_poll FROM datafeed_messages'
```

Record both original restart policies. Keep this shell open for the SQL checks. For later maintenance, set the current container names and recreate the helper above, then skip the legacy stop commands. Confirm the old fetcher's retry queue is empty, the last poll is current and the backup was already uploading before it. Only for legacy containers, temporarily [prevent automatic restart](https://docs.docker.com/reference/cli/docker/container/update/) so a Docker restart cannot bring back an uncoordinated consumer.

```bash
docker update --restart=no "$PROCESSOR" "$FETCHER"
docker stop --timeout 60 "$FETCHER"
vnas_sql -c 'SELECT count(*) AS pending FROM datafeed_queue'
```

Wait until `pending` is zero. If it does not drain, inspect the old processor before proceeding. Then run the following.

```bash
docker stop --timeout 60 "$PROCESSOR"
docker inspect -f '{{.Name}} {{.State.Status}} {{.State.ExitCode}} {{.HostConfig.RestartPolicy.Name}}' "$FETCHER" "$PROCESSOR"
vnas_sql -c 'SELECT count(*) AS pending FROM datafeed_queue'
vnas_sql -c 'SELECT max(enqueued_at) AS last_poll FROM datafeed_messages'
```

Require both old workers to show `exited 0 no` and the queue to remain empty. Save the last poll time. Check that agents continues uploading. **If Coolify can deploy, continue to step 5. If the gateway error blocks deployment, do step 6 now, then return to step 5.** Leave the legacy workers stopped in either case.

## 5. Deploy the processor, then the primary

1. Check the ARTCC updater transition in step 3 is complete. **Deploy the processor** from the new Git revision. Use Deploy so Coolify builds the new image. It applies the [coordination](../backend/shared/migrations/20261219000000_datafeed_recovery.sql) and [audit](../backend/shared/migrations/20261219010000_datafeed_recovery_audit.sql) migrations and waits for the primary. Look for `waiting for primary fetcher reconciliation`.
2. Check the database. Both rows must show success, and `enabled` must be true. The processor stays running while it waits.

```bash
vnas_sql <<'SQL'
SELECT version, success FROM _sqlx_migrations
WHERE version IN (20261219000000,20261219010000);
SELECT enabled, ready, last_poll FROM datafeed_ingestion;
SQL
```

If the primary uses a separate database role, grant it `TEMPORARY` on the database, `USAGE` on the schema, `SELECT, UPDATE` on `datafeed_ingestion`, `SELECT, INSERT, UPDATE` on `datafeed_recoveries`, `SELECT, INSERT` on `datafeed_queue` and `SELECT` on `datafeed_messages` and `datafeed_payloads`. Grant only the missing privileges to that role.

3. **Deploy the primary** on the same revision. Watch for `primary claimed` and `published datafeed polls`. On an interruption longer than 65 seconds, expect an R2 recovery first. The new processor should resume automatically.
4. Refresh `FETCHER` and `PROCESSOR` using `docker ps`. Check both new containers use their intended restart policies. If needed, set the intended policy on the **new** resources. Do not restart old binaries. Complete step 7 now. If Docker still needs upgrading, proceed to step 6 once catch-up is verified.

## 6. Upgrade Docker during the maintenance window

Keep the backup VM untouched. Confirm recent uploads there once more. If the new workers are running, leave their ordinary restart policies in place. If using the legacy fallback, verify both old workers are still stopped. Record the current Docker data directory, volume mounts and package source.

```bash
cat /etc/os-release
docker version --format '{{.Server.Version}}'
docker info --format '{{.DockerRootDir}}'
docker inspect -f '{{json .Mounts}}' "$DB"
docker network inspect coolify --format '{{range .IPAM.Config}}{{.Gateway}} {{end}}'
```

The [Coolify upgrade check](https://github.com/coollabsio/coolify/blob/main/scripts/upgrade.sh) rejects gateways with a prefix such as `fd00::1/64`. Ordinary IPv6 addresses are valid. The [Docker fix](https://docs.docker.com/engine/release-notes/28/) shipped in 28.0.1. Keep the existing network, storage paths and daemon configuration.

**Ubuntu with Docker's official apt repository only** — check installed packages and candidates, then simulate the upgrade. For a different distribution or packages such as `docker.io`, follow that installation's upgrade path. Do not switch package families during the outage.

```bash
sudo apt-get update
apt-cache policy docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin
sudo apt-get -s install --only-upgrade docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin
```

Review the proposed versions, especially major changes and removals. With the expected [Docker CE package set](https://docs.docker.com/engine/install/ubuntu/), run the upgrade. It may restart Docker. If the running server version is still old or the gateway still contains a prefix, run `sudo systemctl restart docker` once.

```bash
sudo apt-get install --only-upgrade docker-ce docker-ce-cli containerd.io docker-buildx-plugin docker-compose-plugin
sudo systemctl is-active docker
docker version --format '{{.Server.Version}}'
docker compose version
docker info --format '{{.DockerRootDir}}'
docker network inspect coolify --format '{{range .IPAM.Config}}{{.Gateway}} {{end}}'
docker ps -a --format 'table {{.Names}}\t{{.Status}}'
```

Check that storage is unchanged and the gateway has no CIDR suffix. Wait for the existing vNAS database to become healthy. If stopped, start the same database container and check its mounts before reconnecting applications. If storage or history looks wrong, leave the workers stopped and investigate. Do not initialize a new production database.

If the new workers are installed, verify catch-up using step 7. If the gateway problem prevented deployment, keep the old workers stopped. Once the gateway is fixed, use the [Coolify dashboard update](https://coolify.io/docs/core/instance-management/update) and verify the dashboard, version and managed resources. Upgrade logs are under `/data/coolify/source/`. Return to step 5 if the new images are still pending. A failed Coolify update can be deferred if deployments already work.

## 7. Verify recovery before ending maintenance

Refresh the production container variables if Coolify replaced anything. Inspect the new primary's volume and the restart policies. The health checks should report fresh times once reconciliation completes.

```bash
docker inspect -f '{{json .Mounts}}' "$FETCHER"
docker inspect -f '{{.Name}} {{.State.Status}} {{.HostConfig.RestartPolicy.Name}}' "$FETCHER" "$PROCESSOR"
docker exec "$FETCHER" wget -qO- http://127.0.0.1:3000/health
docker exec "$PROCESSOR" wget -qO- http://127.0.0.1:3000/health
vnas_sql <<'SQL'
SET TIME ZONE 'UTC';
SELECT enabled, ready, last_poll, now()-last_poll AS age FROM datafeed_ingestion;
SELECT count(*) AS pending, min(created_at) AS oldest FROM datafeed_queue;
SELECT enqueued_at, processed_at FROM datafeed_messages ORDER BY processed_at DESC LIMIT 5;
SELECT id, gap_start, gap_end, attempts, published_at, severity, recovered_count,
       largest_gap_us / 1000000.0 AS largest_seconds, remaining_gaps, webhook_sent_at
FROM datafeed_recoveries ORDER BY detected_at DESC LIMIT 5;
SQL
```

Repeat after 30 seconds. Require fresh advancing enqueues, a draining queue, no unfinished recovery and normal site activity. A short restart may produce no recovery row. For a longer interruption, match the audit record to the last pre-stop poll. Verify the recorded IDs reached history with the [audit queries](datafeed-r2.md#audit-trail). A published critical interval means the system resumed with incomplete coverage. Review its timestamps and any webhook failures. Restore deployment automation and schedules only after verification. Keep the independent backup running permanently.

## Troubleshooting and rollback

- **Pending recovery** — inspect the primary's logs, available volume space and the latest R2 upload. Check the read key, endpoint, system clocks and backup health. An unavailable bucket, an uploader that has not caught up or invalid data keeps the processor waiting. Correct the fault and let the ten-second retry run. Keep both spools intact.
- **New deployment fails** — leave the backup running and fix the failing image or environment. Avoid reverting to the old pair while an outage is unprocessed. An older processor may also reject the new SQLx migration history.
- **Docker fails to start** — check `sudo journalctl -u docker -n 100 --no-pager` and the recorded data directory. Use the host backup or package rollback procedure as needed. Preserve PostgreSQL and the spool. Recheck the audit after restoring service.
- **Return to direct-only collection** — first finish recovery. Follow [the coordinated rollback](datafeed-r2.md#returning-to-direct-only-operation) using the migrated binaries. A duration-based manual override is no longer needed.
