# Pilot collection in Coolify

Deploy one `pilot_fetcher` application for private capture of the worldwide [VATSIM network feed](https://vatsim.dev/api/data-api/get-network-data/) and [transceiver feed](https://vatsim.dev/api/data-api/list-audio-clients/). It runs independently of vNAS controller collection. It needs no PostgreSQL connection, migrations, pilot processor or public domain. This is the capture stage of the [pilot tracking plan](https://github.com/kengreim/vnas-stats/blob/pilot-tracking-plan/docs/pilot-tracking.md).

## Before enabling continuous collection

Confirm that your VATSIM permissions cover both sources, the polling cadence, private storage, planned use and retention. See the [User Agreement](https://vatsim.net/docs/policy/user-agreement/). The documented 15-second regeneration time describes how often a new version is produced. It does not establish permission to poll at any particular rate. Set the period to comply with your approved access.

1. Create a separate private R2 bucket, for example `vnas-stats-pilots`. Disable public access. Scope an Object Read & Write API token to this bucket. Record the S3 endpoint, access key ID and secret access key.
2. These are the only historical copies after upload. Keep the controller backup expiration rule away from this bucket. Retain whole UTC partitions until conversion and verification within the allowed retention window. Establish a deletion policy before launch.
3. Ensure the host has persistent disk headroom. A short sample of approximately 1,500 pilots compressed to 217 KB for network and 112 KB for transceivers. At one new version of each per 15 seconds this projects to about 1.9 GB/day before operational overhead. Measure a full day including peak traffic. Reserve several days of headroom and alert on low free space. The spool grows during an R2 outage. Disk exhaustion can stop capture and affect other services on a shared host.

## Application settings

| Coolify field | Value |
| --- | --- |
| Resource | New Dockerfile application on the revision containing this collector |
| Base directory | `/backend` |
| Dockerfile location | `/PilotFetcher.Dockerfile` relative to the base directory |
| Persistent storage | One dedicated named volume mounted at `/var/lib/vnas-pilots` |
| Advanced → Container naming | Consistent name, rolling updates disabled |
| Instances | One. Leave the existing controller fetchers running. |
| Ports and domains | No external port mappings or domains. Health listens on container loopback port 3000. |
| Health | Use the Dockerfile health check. For a custom command use `wget -qO- http://127.0.0.1:3000/health || exit 1`. |
| Shutdown grace period | 30 seconds |

The image runs as UID and GID 65534. A fresh Docker named volume inherits the spool directory permissions. If using a bind mount, make its dedicated directory writable by that identity. Keep this volume across deployments. Never remove a running collector's lock file.

Set these four runtime variables. Keep credentials out of build arguments, the repo and logs.

```dotenv
PILOT_R2_ENDPOINT=https://<account-id>.r2.cloudflarestorage.com
PILOT_R2_BUCKET=vnas-stats-pilots
PILOT_R2_ACCESS_KEY_ID=<bucket-scoped-access-key-id>
PILOT_R2_SECRET_ACCESS_KEY=<bucket-scoped-secret-access-key>
```

The endpoint excludes the bucket name. These defaults need no override.

```dotenv
PILOT_POLL_SECONDS=10
PILOT_SPOOL=/var/lib/vnas-pilots
RUST_LOG=pilot_fetcher=info,shared=info
```

The polling interval accepts whole seconds from 5 to 30. For SigNoz, reuse the existing OTLP endpoint, headers and resource attributes from the primary fetcher and set `OTEL_SERVICE_NAME=pilot_fetcher`. Without `OTEL_EXPORTER_OTLP_ENDPOINT`, logs stay on stdout. Avoid HTTP trace logging.

## Prove coverage

Deploy early enough to test before the desired UTC cutoff. The collector starts immediately. From the new container terminal run the following twice about a minute apart.

```sh
date -u
wget -qO- http://127.0.0.1:3000/health
echo
df -h /var/lib/vnas-pilots
```

- Expect HTTP 200. Both sources should have advancing `last_success`, `last_complete` and `uploaded_through`, a small or empty `pending` count, `retrying=false` and increasing `snapshots`. Check that the network version advances. Counters restart with the process.
- On HTTP 503 use `wget --content-on-error -qO- http://127.0.0.1:3000/health` and inspect each source. The health check requires a complete sample and uploaded poll within 65 seconds for each feed, no active upload retry and no stale network version. The network version is stale after 90 seconds. The transceiver feed lacks a global version timestamp. Its check measures successful retrieval and upload. `/live` only reports that the process is running.
- Verify both R2 prefixes receive objects, including full snapshots. At the default period expect about six checks per minute per source. A small object may be a repeat or a failure. Check both sides of midnight and the first full snapshots under the new date. A single collector cannot replay a feed version it never observed.
- To verify a downloaded object privately, use the original filename and run the following locally with Zstandard and jq. Compare the SHA-256 with the last 64 hex characters before `.json.zst`. The command prints metadata only.

```sh
sha256sum "$file"
zstd -dc "$file" | jq '{source,started,received,status,outcome,error,metadata,snapshot_key}'
```

## Archive contract

Each completed check produces one Zstandard-compressed JSON record, including unsuccessful checks. The UTC partition comes from request start time. The timestamp in the filename is microseconds since the Unix epoch. The SHA-256 in the name covers the compressed bytes.

```text
snapshots/v1/network/YYYY/MM/DD/HH/<micros>-<uuid>-<sha256>.json.zst
snapshots/v1/transceivers/YYYY/MM/DD/HH/<micros>-<uuid>-<sha256>.json.zst
```

Every record includes schema, source, unique poll ID, request and receipt times, HTTP status when available, cache age and any Retry-After delay. The successful metadata contains the network version when available, kept and rejected row counts, Last-Modified when available, and a digest of the serialized projected data.

| Outcome | How to replay |
| --- | --- |
| `snapshot` | Read `data.general` and `data.pilots` for network, or the array in `data` for radios. |
| `repeat` | Resolve `snapshot_key` directly to a full snapshot in the same UTC day. Preserve the check's own time, especially for radio observations. |
| `failure` | Retain the error category for coverage. Never interpret a failure as an empty network or mass disconnect. |

One malformed row is omitted and counted under `metadata.rejected_rows`. Treat partial snapshots as incomplete evidence for disconnects. A malformed envelope or entirely rejected nonempty array records a failure. The [field allowlist](../backend/pilot_fetcher/src/feed.rs) excludes pilot names, flight-plan remarks, prefiles, controller lists and audio shout lines. The transceiver records contain tuning metadata, no voice recordings. Preserve unmatched clients for later time-based joins. CID and track data remain private.

Both loops measure the interval from request start. Responses can be delayed by caches, timeouts or upstream generation jitter. The collector uses conditional GET when possible and requests a full body again after 45 seconds without a new snapshot. The first successful retrieval after a restart or UTC date change writes a full snapshot. A changed body returned with the same network version, or an older version, remains available to an offline processor. Use source timestamps and digests to identify conflicts, gaps and duplicates before reconstruction.

## Incident handling

- Monitor the two sources separately for poll failures, partial snapshots, version anomalies, stale network data, upload retries, growing pending bytes and a missing process heartbeat. A version jump over 22.5 seconds warrants investigation. Polling faster cannot guarantee every upstream version.
- HTTP failures back off independently. A 429 waits at least 60 seconds. Retry-After supports seconds and HTTP dates, capped at a day. Never launch a second collector to work around throttling.
- Each feed has a dedicated subdirectory and ordered uploader. Each file is synchronized and atomically renamed before the next conditional request. Upload retries reuse the same key. The local file is removed after PUT and a matching HEAD size. An interrupted upload is retried on restart. A checksum mismatch blocks that source's delivery for investigation. Preserve pending files.
- If credentials fail, check the endpoint, bucket name, access scope and clock. Correct runtime variables and redeploy on the same volume. Restart only the pilot application. A new capture outage cannot be recovered from the controller backup.
- For a rollback, preserve the volume and use a compatible collector image. Never redirect a previous backlog into a new bucket without also preserving referenced snapshots.

## Local validation

From `backend/` run `cargo test --locked -p pilot_fetcher` for synthetic fixtures and loopback HTTP and S3 tests. The optional `cargo test --locked -p pilot_fetcher public_feed_smoke -- --ignored --nocapture` makes four requests per live source at ten-second intervals. It reports aggregates only and writes no snapshots.
