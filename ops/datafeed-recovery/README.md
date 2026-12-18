# Docker and Coolify maintenance with continuous vNAS collection

Use two SSH sessions. **agents** polls vNAS into an isolated PostgreSQL volume while **production** can lose its entire Docker daemon, including PostgreSQL. The public site and stats processing may be unavailable or stale during maintenance. Only production processes the feeds.

**Keep the production processor stopped until `apply` succeeds.** Starting it early can advance controller sessions past the outage. Replaying older versions afterwards can corrupt session history.

This procedure assumes one standalone Dockerfile fetcher, one processor and a PostgreSQL container on the same production Docker host. It uses the existing container IDs, database and binaries. No app deployment, new migrations, inbound database ports or production credentials on agents are needed. The scripts never restart Docker or update Coolify themselves.

## 1. Prepare both machines

- Verify a recent restorable vNAS database backup, the [Coolify instance backup and separate APP_KEY](https://coolify.io/docs/core/instance-management/update), and SSH access independent of the Coolify proxy. Keep an SSH session open during the restart.
- Pause [automatic deployments](https://coolify.io/docs/applications/deployments/automatic-deployments), deploy webhooks, CI, auto-healing and any automation that could start or replace either worker. Check for queued jobs or replicas. Record the settings to restore. Do not use this procedure with Swarm or another reconciler.
- On both hosts, check `docker context show`, `docker info`, `date -u` and `timedatectl show -p NTPSynchronized`. Use local daemons and synchronized clocks. Check free space on Docker storage and `$HOME`. Production needs space for the compressed file, an uncompressed temporary file, staging tables, queue and WAL. Use the same Docker-capable login throughout each session. If using sudo, use a consistent home and explicitly preserve `RUN`.
- Use a fresh lowercase run name on both hosts. The examples assume an SSH alias called `vnas-prod`. Replace it and the example run name as needed. Keep each command's output visible and stop on any error.

### On agents

Run from this checkout with Bash, OpenSSL, flock, gzip, Docker and Compose v2. `prepare` builds the existing fetcher and initializes an empty PostgreSQL 18 database. The first build may take several minutes. It makes no vNAS requests.

```bash
cd ~/repos/vnas-stats/ops/datafeed-recovery
export RUN=maintenance-01
export PROD=vnas-prod
./capture.sh prepare
ssh "$PROD" "umask 077 && mkdir -p ~/vnas-recovery-$RUN"
scp production.py checkpoint.sql replay.sql "$PROD:vnas-recovery-$RUN/"
```

If only your workstation can SSH to both hosts, create the destination directory from there and use `scp -3` from the workstation for both transfers. For example, after setting the same `RUN` and `PROD` variables locally, use the following in place of the first transfer. Replace `agents` with its SSH alias.

```bash
ssh "$PROD" "umask 077 && mkdir -p ~/vnas-recovery-$RUN"
for file in production.py checkpoint.sql replay.sql; do
  scp -3 "agents:repos/vnas-stats/ops/datafeed-recovery/$file" "$PROD:vnas-recovery-$RUN/"
done
```

### On production

Use Python 3.9+ and the existing PostgreSQL container's `psql`. Look up the **vNAS** PostgreSQL container, database and database role in Coolify. The Coolify control plane has a separate database. Use the database owner or a role with temporary table, table lock, select and insert permissions. Local socket authentication or the container's existing `PGPASSWORD` / `POSTGRES_PASSWORD` must work.

```bash
export RUN=maintenance-01
cd ~/vnas-recovery-"$RUN"
docker ps --format 'table {{.ID}}\t{{.Names}}\t{{.Image}}\t{{.Command}}'
docker version --format '{{.Server.Version}}'
docker network inspect coolify --format '{{range .IPAM.Config}}{{.Gateway}} {{end}}'
```

Fill these in. The first three can be container names or IDs. `init` reads health and queue history and saves original restart policies and full container IDs before making changes.

```bash
FETCHER='replace-with-fetcher'
PROCESSOR='replace-with-processor'
DB='replace-with-vnas-postgres'
DB_USER='replace-with-database-role'
DB_NAME='replace-with-database-name'
python3 production.py init --fetcher "$FETCHER" --processor "$PROCESSOR" \
  --db "$DB" --user "$DB_USER" --database "$DB_NAME"
python3 production.py status
```

Check the names, policies, recent `last_poll` and advancing history against the production site. Ensure the queue is draining. State lives in `~/.local/state/vnas-recovery/$RUN/production.json`. Keep this file through verification. Do not reinitialize the run after a disconnect.

## 2. Begin the overlap

### On agents

```bash
./capture.sh start
sleep 90
./capture.sh status
```

The normal interval is 15 seconds plus request time. Confirm the count increases on a second status check, the latest enqueue is fresh, and the retry queue is empty. Leave the backup running throughout the update. Check its status periodically. If anything looks wrong, leave production running.

### On production

```bash
python3 production.py hold
python3 production.py check
python3 production.py status
```

`hold` sets [both Docker restart policies](https://docs.docker.com/reference/cli/docker/container/update/) to `no`, stops the fetcher, waits for an empty queue, stops the processor and records the last processed enqueue and feed version. Each stop allows 60 seconds for graceful exit. [Docker restart policies](https://docs.docker.com/engine/containers/start-containers-automatically/) govern daemon restarts. A person or deployment system can still explicitly start a container.

**Proceed only if `check OK` appears**, both workers show `exited no`, the queue is empty, and the backup's first enqueue predates `last_poll`. Check that agents has also captured polls after `last_poll`.

## 3. Perform maintenance on production

For the [Coolify gateway parsing error](https://github.com/coollabsio/coolify/blob/main/scripts/upgrade.sh), the problem is a gateway with a prefix such as `fd00::1/64`. A plain IPv6 address is fine. On a systemd host, try one daemon restart if that is the only issue.

```bash
sudo systemctl restart docker
sudo systemctl is-active docker
docker version --format '{{.Server.Version}}'
docker network inspect coolify --format '{{range .IPAM.Config}}{{.Gateway}} {{end}}'
docker ps -a --format 'table {{.Names}}\t{{.Status}}'
```

If the prefix persists or a Docker upgrade is planned, use the upgrade procedure for the installed distribution and package source, then repeat the inspection. Avoid deleting the network or changing Docker storage. Wait for PostgreSQL to become healthy. If it remained stopped, start the **same database container** with `docker start "$DB"`. Check the worker IDs and policies again.

```bash
python3 production.py check
```

Once the gateway is valid, use the [Coolify dashboard update](https://coolify.io/docs/core/instance-management/update). Wait for it to finish. Check PostgreSQL and the dashboard, and run `python3 production.py check` again. Leave the app resources untouched. If the update is blocked, you can defer it and complete the handoff now.

## 4. Resume production polling

### On production

```bash
python3 production.py resume-fetcher
python3 production.py status
```

This starts only the original fetcher. Wait for `resume-fetcher OK`. The script records the first new enqueue after at least two polls. Confirm `overlap`, a growing queue and a stopped processor. Both policies remain `no`.

### On agents

Allow at least another minute of overlap. Check that `last` is later than production's `first` and check the maximum poll gap.

```bash
sleep 60
./capture.sh status
./capture.sh export
scp "$HOME/.local/state/vnas-recovery/$RUN/queue.copy.gz" "$PROD:vnas-recovery-$RUN/"
```

For the workstation transfer option, replace the last command with the following on your workstation.

```bash
scp -3 "agents:.local/state/vnas-recovery/$RUN/queue.copy.gz" "$PROD:vnas-recovery-$RUN/"
```

`export` checks health, stops the backup fetcher and writes a gzip-compressed PostgreSQL COPY file. It prints the SHA-256 digest. Keep the original file and volume. The archive contains controller data. Transfer it only over a trusted connection and keep it outside Git.

## 5. Review, apply and restart on production

Use the digest printed on agents. `review` runs the merge in a transaction and rolls it back. It checks the archive hash, overlap, timestamps, queue IDs, processed history and largest gap including the two handoffs.

```bash
DIGEST='paste-the-64-hex-characters-from-agents'
python3 production.py review queue.copy.gz --sha256 "$DIGEST"
```

Read the output before proceeding.

- `selected` should be roughly the outage duration divided by the poll interval. `versions` may be much lower. Unchanged polls are valid.
- The import keeps all polls strictly between the last drained production enqueue and the first resumed enqueue. `overlap_versions` counts extra polls that preserve a newer version seen only by agents outside that interval. Production keeps its own overlap polls.
- `max_gap_seconds` measures time between enqueues across the interruption. The default ceiling is 45 seconds. A successful check cannot prove that vNAS returned every intermediate state.
- `new_rows` is the planned insert count. The script preserves UUIDs, payloads, feed timestamps and enqueue times. It writes only to `public.datafeed_queue`. A short exclusive queue lock during the merge can delay a production enqueue.

When satisfied, run each command separately. Require `apply OK` before starting the processor.

```bash
python3 production.py apply queue.copy.gz
python3 production.py start-processor
python3 production.py status
python3 production.py verify
```

The processor reads the backlog on startup in feed timestamp order. Check status and repeat `verify` while it catches up. Verification matches every imported UUID and both timestamps to archived messages, checks fresh production activity and restores each original restart policy, including any retry count. Require `verify OK`. Confirm the public stats and normal polling have resumed, then restore deployment and monitoring settings.

## Recovery and cleanup

- After a disconnect, return to the same directory with the same login and `export RUN=maintenance-01`. Use `python3 production.py status`. During a daemon outage, inspect the saved JSON locally. Keep capture running until production polling is confirmed.
- To cancel before `hold`, stop the backup with `./capture.sh down`. After `hold`, skip the update and complete steps 4 and 5 so any interrupted polls are still imported. If `holding` or `collecting` was interrupted, investigate the failure and retry `hold` or `resume-fetcher` respectively.
- If a worker was replaced, the processor unexpectedly started, history changed or PostgreSQL rolled back, **stop the replay**. Keep both copies. Investigate the processed range and any session changes on a database copy before attempting recovery. Do not reset the checkpoint, manually insert old payloads or force a redeploy.
- If the digest fails, transfer the same file again. If overlap is missing, check host clocks and capture times. For a genuine capture gap, the missing polls cannot be recreated. After inspecting and accepting the loss, an explicit `--gap N` on `review` can raise the ceiling to N seconds. It cannot bypass overlap or history checks.
- If the selection changes before the commit, review again. If the commit response was lost, retry `apply` with the same archive while the processor is still stopped. Committed UUIDs are skipped. In phase `starting` retry `start-processor`. In `draining` check processor logs and rerun `verify`. Never repeat the import after processing starts.
- `./capture.sh down` on agents removes just this project's containers and network. It retains the database volume. Once verification and a fresh production backup are complete, remove the run's private archives, password and temporary volume according to your retention policy. The volume name is `vnas-recovery-$RUN` followed by `_data`. Do not run a global Docker prune.

## Optional local rehearsal

On agents, build `datafeed_processor` in release mode from `backend` if needed, then run `./rehearse.sh` here. It uses temporary containers, the real processor, a mock fetcher and synthetic feeds. It restarts the disposable production database and checks the dry run, replay retries, a controller session, repeated versions, overlap, gap rejection, premature starts and restored policies. It never restarts the host daemon or contacts live vNAS.
