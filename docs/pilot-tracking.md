# Pilot tracking for vNAS Stats

**Design and implementation plan · December 2026 · Proposed**

Track the flights that depart, arrive in or cross vNAS airspace, and estimate when pilots were tuned to staffed positions. Preserve enough detail to draw a historical track, recalculate statistics with better definitions and eventually produce a pilot's year in review.

**Recommendation.** Collect worldwide VATSIM observations at 15-second resolution, subject to permission. Classify flights after capture. Keep searchable flight records and computed statistics in PostgreSQL. Archive the detailed observations in private Cloudflare R2 as daily Parquet files. Start with full-resolution route lookup and measure it before adding a second copy of the route.

This is a proposal for a separate pipeline. It makes no changes to controller collection, Iron Mic, Unwrapped or production infrastructure.

- [What counts as a vNAS flight](#what-counts-as-a-vnas-flight)
- [Inputs and permissions](#inputs-and-permissions)
- [Collection and recovery](#collection-and-recovery)
- [Reconstructing flights](#reconstructing-flights)
- [Storage and publication](#storage-and-publication)
- [Finding a single historical flight](#finding-a-single-historical-flight)
- [Capacity estimate](#capacity-estimate)
- [Statistics and presentation](#statistics-and-presentation)
- [Implementation and rollout](#implementation-and-rollout)

## What counts as a vNAS flight

A pilot can connect in Europe, cross several US ARTCCs and disconnect in Mexico. A filter based on the filed departure and destination would miss the overflight. It could also lose the start of a diversion, a flight with no plan or the earlier part of a reconnect. Capture all pilots, including VFR and unfiled traffic. Decide which flights qualify once the observations are available.

Keep four independent results per flight and, where applicable, per ARTCC. Each result needs evidence, a time window, a confidence level and a calculation version. Allow **unknown** when the evidence is insufficient.

| Result | Proposed evidence | Interpretation |
| --- | --- | --- |
| `departed_vnas` | Observed transition from an airport to flight, matched to the airport's ARTCC | Departure in the covered region |
| `arrived_vnas` | Observed approach and landing at a mapped airport | Arrival in the covered region |
| `entered_vnas_airspace` | Valid track samples within a mapped boundary | Geographic presence, including overflights |
| `matched_vnas_frequency` | Pilot radio and active vNAS position on the same frequency with compatible time and geography | Possible tuning to a staffed position |

Start with the union of the first three for geographic statistics. Count each logical flight once network-wide and once per ARTCC visited. An ARTCC may have multiple visits from the same flight. Report frequency matches separately. Keep filed endpoints and inferred actual endpoints in different fields. A filed airport alone is a candidate, and a radio match alone cannot establish a flight's route.

### Airspace and frequency matching

1. Pin an airport and FIR boundary release from the [VATSpy data project](https://github.com/vatsimnetwork/vatspy-data-project) (`VATSpy.dat` and `Boundaries.geojson`). Record its license, attribution, effective dates and mapping to vNAS ARTCCs. Report unmapped airports, overlaps and boundary ambiguity. An FIR polygon is an approximation of geographic coverage. It cannot identify a controlling sector. Evaluate [vNAS airspace configurations](https://docs.virtualnas.net/data-admin/airspace-configurations/) for later refinements.
2. Infer airport events from consecutive samples, proximity to the field, airport elevation, altitude trend and groundspeed. Validate thresholds on known tracks. Mark joins in progress, uncertain landings, border crossings during gaps and abrupt position jumps explicitly. Keep holding patterns, diversions and touch-and-goes available for review.
3. Derive controller frequency intervals offline from the existing [vNAS controller feed](https://docs.virtualnas.net/data-admin/controller-feed/) history. Use the [Rust feed model](../backend/shared/src/vnas/datafeed.rs) and archived payloads to recover primary and combined active positions. Exclude observers, inactive positions, invalid frequencies and ATIS. The primary position in a controller session alone cannot describe all frequencies worked.
4. Align pilot transceivers to the nearest valid network sample by normalized callsign and time. Start with a maximum skew of one poll interval, measure it and reject ambiguous matches. Normalize to integer Hz. Compare both radios with time-overlapping, geographically plausible controller intervals. Retain candidate IDs and reasons when frequency reuse or combined positions prevent unique attribution.
5. Count the union of matched intervals so two radios or several combined positions cannot double-count time. Missing audio data means unknown. A tuning match provides no proof of a transmission, handoff or ATC service. Text-only pilots may have no radio match.

## Inputs and permissions

| Source | Capture | Time and identity |
| --- | --- | --- |
| [VATSIM network data](https://vatsim.dev/api/data-api/get-network-data/) · [JSON](https://data.vatsim.net/v3/vatsim-data.json) | The worldwide `pilots` array, selected plan fields and feed metadata | `general.update_timestamp` identifies a feed version. Preserve each pilot's `logon_time` and `last_updated`. |
| [VATSIM audio clients](https://vatsim.dev/api/data-api/list-audio-clients/) · [JSON](https://data.vatsim.net/v3/transceivers-data.json) | Callsign, transceiver ID, frequency in Hz and relevant position or height fields | Record capture time independently. The sampled response had no global version timestamp. |
| Existing vNAS history | Controller position, facility, ARTCC, activity and frequency changes | Use feed change time and check collection coverage independently. Reuse existing capture. |

Both VATSIM feeds regenerate every 15 seconds. Poll them independently at that cadence, with timeouts, bounded retries and backoff for throttling. Keep UTC request and receipt times, upstream version time, pilot observation time and processing time distinct. Poll spacing measures collection health. Stale source timestamps measure feed freshness. A repeat snapshot contributes a check without creating another set of track points.

**Before continuous collection**, confirm the permitted software access, retention, processing and redistribution with VATSIM. Review the [current User Agreement](https://vatsim.net/docs/policy/user-agreement/), including [sections 4.1.2 and 4.4.2 of v1.5](https://cdn.vatsim.net/policy-documents/User%20Agreement%20v1.5.pdf), and obtain applicable approvals. Include the audio feed and any second collector in that review. Decide separately what can be shown publicly.

Use an explicit field allowlist before spooling or uploading. Retain CID for private identity matching, callsign, connection time, aircraft, position, altitude, groundspeed, heading, transponder where needed, observation times and relevant plan details. Omit names and free-text remarks by default. Avoid bodies, CIDs and credentials in logs. Restrict database roles and bucket credentials by purpose. Document retention, deletion, backup expiry and access controls before accepting real data.

## Collection and recovery

Add two Rust binaries to the [backend workspace](../backend/Cargo.toml) with their own Dockerfiles and Coolify applications. Keep controller ingestion independent of pilot load, outages and schema changes.

```text
VATSIM network + audio
        |
   pilot_fetcher  --> persistent local spool --> private R2 replay objects
        |                                                |
        +---- PostgreSQL poll ledger and work queue -----+
                               |
                        pilot_processor
                          |          |
          connections, plans,        +--> compact staging --> daily R2 Parquet
          latest state, checkpoints                            |
                          |                                    |
                          +---- flight reconstruction <--------+
                                     |
vNAS controller history + boundaries + observations
                                     |
                         versioned statistics --> PostgreSQL --> data_api
```

- **Fetcher.** Assign a stable poll ID per attempt and record success, HTTP status, timing, source and errors. Save successful allowlisted snapshots durably before acknowledging them. Retry with the same ID and object key. Use compressed objects or batches with a manifest so PostgreSQL queues small references. Record failed attempts separately from successful snapshots. Continue polling during database or R2 downtime while spool capacity permits.
- **Processor.** Maintain independent network and radio checkpoints, locks, queues and health. Consume network versions in source order with deterministic ties. Preserve repeated polls in the ledger. Quarantine conflicting contents for one source timestamp and isolate late unseen versions for ordered replay. For radio data retain every successful sample time even when the body repeats. Represent stable tuning as intervals and split them at missing coverage. A radio outage must allow track processing to continue.
- **Durability.** Verify an uploaded object before committing its queue reference. In one PostgreSQL transaction record the processed version, state changes, durable staging references, checkpoint and dequeue. Enforce unique IDs and fail safely after a lost commit response. Reconcile orphan objects separately. Keep unprocessed data recoverable beyond the normal replay window. Alert on spool growth and stop acknowledging writes if capacity runs out.
- **Isolation.** Use a dedicated `pilots` schema, bounded connection pools and a pilot-only SQLx migration history. Run pilot migrations from `pilot_processor` with a dedicated search path and schema owner. Verify that the existing [controller migrator](../backend/datafeed_processor/src/main.rs) still sees only its own history. Use read-only access to controller data for offline joins. No shared ingestion gates or controller queue writes.

### Optional second collector

Start with one durable collector. If coverage warrants it and access permits, use the same pilot fetcher binary in backup mode on an independent VM or LXC. Apply the [controller R2 recovery design](datafeed-r2.md) with separate prefixes, spools, credentials, coordination rows and audit records for each pilot source. Keep temporary recovery objects separate from the long-term archive.

Use 65 seconds as an initial recovery trigger and 360 seconds as the critical threshold for remaining gaps. Tune independently after measuring each feed. When a gap triggers, prevent consumption for that source, continue spooling live polls and wait for the ordered backup uploader to cross the first resumed poll. Validate observations strictly inside the gap, merge buffered live data in order and publish the batch and checkpoint atomically. Deduplicate overlapping network versions. Preserve capture provenance for audio samples.

Record recovered IDs, attempts, maximum spacing and unresolved intervals. Release confirmed incomplete coverage with a warning or critical audit record. Block on unverified data, conflicting versions or unavailable backup confirmation and alert the operator. Verify each recovered ID reached history exactly once before declaring catch-up complete.

## Reconstructing flights

A **connection** is one observed VATSIM login. A **flight** is a reconstructed leg. A reconnect can put several connections in one flight. A pilot who lands, turns around and departs again can fly two legs on one connection.

Assign a compact internal connection ID for each observed login, using CID, normalized callsign and `logon_time` as source identity. Preserve the original values and flag collisions. Keep source observations immutable. Link time slices of connections to flights in a versioned mapping so new rules can split or join flights without rewriting the position archive.

1. Track first and last sightings. One missing sample is provisional. Require repeated absence in valid, fresh network versions to close a connection. A collector outage or stale snapshot cannot establish a mass disconnect. When the same login reappears, keep the connection and mark any unobserved interval.
2. A new login always creates a separate connection. Search recent legs for the same CID. Consider callsign, aircraft, plan revisions, location, heading, altitude, groundspeed, elapsed time and flight phase. Require plausible movement, allowing a paused simulator or a stationary aircraft. Reject conflicting identities, implausible jumps and clear turnarounds.
3. Record the chosen match, alternatives, reasons, confidence and rule version. Leave ambiguous cases separate and provisional. Revisit them after more observations arrive. A route amendment or a missing plan alone should never force a new leg.
4. Split a continuous login into legs when landing, a sustained ground stop and a subsequent departure support a turnaround. Distinguish touch-and-goes from a new trip. Treat incomplete starts and ends as partial flights.

### Initial reconnect rules to validate

| Gap since last sighting | Default for a new login with the same CID |
| --- | --- |
| Up to 2 minutes | Join a plausible continuation with the same callsign and no contradictory evidence. |
| Over 2 through 10 minutes | Require additional support from aircraft, plan or trajectory continuity. |
| Over 10 through 30 minutes | Require strong agreement across multiple signals, including position and flight phase. |
| Over 30 minutes | Begin a separate provisional flight. Review documented collector outages separately. |

**Example.** UAL426 disappears at 18:05Z and reconnects at 18:09Z with the same CID, callsign, aircraft and route, 30 NM farther along a plausible cruise track. Keep two connections, one flight and a four-minute gap. If the pilot instead appears at a distant gate preparing another departure, start a separate flight.

Use half-open UTC intervals throughout. Store elapsed time, observed time and unknown time separately. Sum the union of supported sample intervals, with a versioned maximum spacing and explicit breaks at reconnects and collection gaps. Never award missing minutes to a controller or invent track points. A map can show a dashed connector across missing time with an explicit gap label.

## Storage and publication

### PostgreSQL

Proposed relations in `pilots` follow the data lifecycle. Keep stable source identifiers separate from versioned interpretations.

| Relations | Keys and purpose |
| --- | --- |
| `polls`, `snapshots`, `queue` | Poll ID, source, capture time, outcome, version, checksum and replay reference. Many polls may reference one network version. |
| `ingestion`, `recoveries` | Per-source readiness, checkpoints, ownership and recovery audit. |
| `pilot_connections`, `latest_positions` | Internal connection ID, private CID, callsign, login, sighting bounds and latest valid state. |
| `flight_plan_revisions` | Connection, effective time, upstream revision ID, normalized fields and content hash. Store changes only, including aircraft, rules, endpoints, alternate, route, planned altitude and speed. |
| `flights`, `flight_connection_segments` | Stable flight ID, reconstruction version, segment bounds, connection ID, inferred endpoints, time totals and match evidence. Disallow overlapping leg assignments for the same observation within a version. |
| `flight_artcc_visits`, `frequency_matches` | Time ranges, ARTCC or facility, position candidates, confidence, evidence and classifier version. |
| `archive_manifests` | Dataset, UTC date, generation, exact R2 keys, schema, source bounds, counts, checksums and active publication. |
| `stat_runs`, `daily_stats` | Cutoff, coverage, source generations, mapping and rule versions, dimensions and computed results. |

Index flight search by CID and start time, callsign and start time, and airport and date. Index both sides of the segment mapping. Use flight ID for direct lookup and authorization. Keep only the latest position per active connection by default. Evaluate a 24–72 hour rolling position table only if recent replay needs it. At 1,500 average pilots, even one day adds 8.64 million rows before indexes.

### R2 and local disk

| Layer | Proposed retention and format |
| --- | --- |
| Persistent local volume | Undelivered polls and in-progress writes. Remove only after durable acknowledgement. |
| Private replay objects | Allowlisted source snapshots compressed with Zstandard. Target seven rolling days after processing, with extra protection for pending work. |
| Compact staging | Immutable short batches of positions and radio observations, retained through verified daily publication and a repair window. |
| Historical archive | Daily Parquet with Zstandard compression, partitioned by UTC observation date and dataset. Keep worldwide history initially if permitted. |
| Optional backup prefix | Independent short-lived compressed recovery polls with enough retention for the longest planned outage and reconciliation. |

The position and radio objects for one UTC day share a date and have independent generations.

```text
pilots/v1/positions/2026/03/15/g0001.parquet
pilots/v1/radios/2026/03/15/g0001.parquet
```

Sort positions by `connection_id, observed_at`. Use the network version time for `observed_at` so the sample describes what was visible in that snapshot. Preserve the offset to the pilot's `last_updated` and flag stale coordinates. Include a snapshot reference, position, altitude, groundspeed, heading, transponder and quality flags. Document coordinate scales and units. Sort radio intervals by client and time. Preserve unmatched callsigns and source coverage so future matching can improve. Avoid one object per pilot or flight.

**Daily publication.** Close a day after its input checkpoints pass midnight and an allowance for late data. Build from durable staging. Validate schema, counts, unique observation keys, timestamps, checksum and sample reads. Write an immutable generation, then atomically switch the active manifest in PostgreSQL. Retry safely after failures between upload and publication. Keep the prior generation through the rollback window. Readers pin one generation per day and use staging for unpublished observations.

A late correction rebuilds affected days and dependent flights, including adjacent days when a leg or radio interval crosses midnight. Recalculate affected aggregates against an explicit manifest and rule version. Retain provenance for previously published results. Test restore of PostgreSQL and R2 together because the connection IDs are needed to interpret historical tracks.

**Optional pruning.** Reassess after 90 days of measurements, subject to the approved retention period. Estimate the savings from removing confidently unrelated worldwide traffic. Preserve complete qualifying legs, reconnect segments, unknown cases and needed context. Use a dry run, partition rewrites, validation and delayed expiry of superseded objects. Once observations expire, new rules cannot recover excluded flights. Keep deletion and retention rules consistent across archives, staging, indexes, caches and backups.

## Finding a single historical flight

For a request such as “show UAL426 from KSFO to KDEN on March 15,” search indexed PostgreSQL metadata first. Let the user select the specific leg if the callsign was reused. The filed route is already in PostgreSQL. The flown track needs the observation archive.

1. Authorize the flight and resolve its connection IDs and time slices. Look up exact object keys for just the intersecting UTC days. A flight crossing midnight usually needs two daily files.
2. Query those files using a bounded [DuckDB reader for R2](https://duckdb.org/docs/2.0/guides/network_cloud_storage/cloudflare_r2_import.html). Apply simple connection and time predicates for each segment. Read only time, latitude, longitude, altitude and optional display fields. Keep bucket credentials server-side.
3. Merge any unpublished tail, deduplicate by source observation key, sort by time and return separate track segments with explicit gaps. Cache by flight, reconstruction version and archive generations, respecting authorization.

[DuckDB can read selected ranges of a remote Parquet file](https://duckdb.org/docs/2.0/core_extensions/httpfs/https.html). Sorting by connection clusters a flight's samples in a small number of row groups. With the manifest, a year-old lookup can read the same number of files as yesterday's lookup. Avoid scanning or listing a year's partitions on a web request.

### Synthetic lookup benchmark

DuckDB 1.4.4, three threads, one synthetic day with 1,500 concurrent pilots, 8.64 million samples, Zstandard and a requested row group size of 100,000. Each selected connection returned 720 time, latitude, longitude and altitude samples for a three-hour track. The test added a fixed delay to each request on a local HTTP server with byte-range support.

| Layout | Delay per request | Lookups | Median query time | Median bytes read over HTTP |
| --- | ---: | ---: | ---: | ---: |
| Local, connection then time | — | 20 | 3.1 ms | — |
| Local, time then connection | — | 20 | 7.6 ms | — |
| HTTP, connection then time | 50 ms | 20 | 488 ms | 887 KB |
| HTTP, connection then time | 100 ms | 10 | 889 ms | 889 KB |
| HTTP, time then connection | 50 ms | 3 | 2,130 ms | 9.60 MB |

The connection-sorted file was 77.5 MB and the 50 ms case used a median of eight HTTP requests. These measurements exclude live R2, real network bandwidth and TLS, PostgreSQL, API serialization, browser rendering and concurrent users. The synthetic tracks have simpler movement and fewer fields than production. Treat the figures as a layout comparison. Measure cold and warm p50 and p95 against private R2 before setting a latency target.

If the map feels slow, first cache authorized results. A later option is a simplified polyline in PostgreSQL for immediate display, preserving turns, terminal maneuvers and gap boundaries. Load the full track on demand for replay.

## Capacity estimate

Use decimal GB and a 365-day year. At 15 seconds per feed there are 5,760 scheduled checks per day and 2,102,400 per year per source. The main driver is **average simultaneous pilots worldwide**. A single snapshot cannot establish that average.

| Average pilots | Annual position samples | Packed positions at 32 bytes each |
| ---: | ---: | ---: |
| 500 | 1.05 billion | 33.6 GB |
| 1,000 | 2.10 billion | 67.3 GB |
| 1,500 | 3.15 billion | 100.9 GB |
| 2,000 | 4.20 billion | 134.6 GB |
| 3,000 | 6.31 billion | 201.8 GB |

The model assumes one observation per pilot per scheduled network check. The illustrative 32 bytes cover an 8-byte connection key, 4-byte snapshot key, two 4-byte coordinates, 4-byte altitude and four 2-byte fields for speed, heading, transponder and flags. Timestamp offsets, additional columns, file metadata, repeated versions and compression will change actual usage. This models packed observations before compression and does not estimate PostgreSQL row size.

### Planning case at 1,500 pilots

| Location | Component | Approximate annual growth |
| --- | --- | ---: |
| R2 | Position archive using the packed estimate | 101 GB |
| R2 | Radio observations stored as intervals | 5–15 GB |
| PostgreSQL | Connections | 1–2 GB |
| PostgreSQL | Reconstructed flights and segments | 1–3 GB |
| PostgreSQL | Plans and revisions | 3–8 GB |
| PostgreSQL | Poll history, metadata and computed results | 2–5 GB |
| **R2** | **Historical data** | **106–116 GB** |
| **PostgreSQL** | **Logical data before indexes and overhead** | **7–18 GB** |

Budget **150–200 GB of R2 space for the first year** as an initial estimate including some working space. Verify headroom for audio replay, backup polls, temporary files and retained generations. Measure database indexes, row overhead, WAL, backups and peak compaction space separately. If PostgreSQL growth is too high, consider moving old plan details to R2 while keeping flight search keys online.

Two spot checks on December 22, 2026 give context for the estimates.

- At 15:36Z the network feed contained 1,023 pilots, including 990 with plans. The body was 1,278,113 bytes. Compact pilot JSON alone was 993,288 bytes or 360,366 bytes with level-3 DEFLATE. Repeating that compressed size every 15 seconds would use about 758 GB/year. Scaling linearly to 1,500 pilots gives about 21 GB for seven rolling days of pilot snapshots alone. Actual allowlisted Zstandard objects need measurement.
- At 15:37Z, of 1,039 pilot callsigns, 593 matched one frequency, 400 matched two and 46 had no match. All 16 observed vNAS controller callsigns matched audio clients. This illustrates the need for multiple radios and missing data handling. It does not establish annual match rates.

Measure at least 24–72 hours and preferably a full week including a busy event. Record actual bytes per observation, plan and tuning changes, object counts and operations, transfer volume, spool growth per outage hour, database sizes including indexes and daily job peak memory. Project using observed daily totals and revise the retention budget before scaling up.

## Statistics and presentation

Run expensive scans as scheduled jobs, initially on the agents VM if it has sufficient resources. Read explicit R2 manifests and a consistent snapshot of PostgreSQL metadata. Store results in PostgreSQL for the Rust API. Keep offline work bounded so the 4 GB production host can continue collecting controllers. Limit concurrent track reads, memory, output sizes and timeouts. Isolate the reader in a separate service if needed.

| Audience | First useful outputs |
| --- | --- |
| Network | Distinct qualifying flights and pilots, observed aircraft-hours, peak simultaneous aircraft, busiest airport pairs and time with a plausible frequency match |
| ARTCC | Arrivals, departures, overflights, unique flights, peak traffic, traffic by hour and overlap with observed staffing |
| Controller or facility | Estimated simultaneous tuned aircraft, matched minutes and unique flights with attribution confidence shown |
| Pilot | Flight history, actual track and altitude profile, reconnects, observed distance, ARTCC visits and a possible Pilot Unwrapped |
| About the data | Per-source checks, unique versions, freshness, gaps, recoveries, processing lag, archive coverage and unmatched observations |

Clip time to the requested UTC window and compute distance only across supported track intervals. Define an overflight as a visit without a departure or arrival in that ARTCC, excluding uncertain endpoints from definitive counts. Deduplicate flights across days when rolling up unique totals. Publish coverage and denominator definitions alongside rates. Keep geographic presence, available staffing and inferred tuning as separate measures.

Proposed routes under [the existing v1 API](../backend/data_api/src/v1) include `GET /v1/pilots/me/flights`, `GET /v1/pilots/flights/{id}/track` and `GET /v1/pilots/stats`. Start with private staff validation, then authorize personal history through VATSIM Connect and check ownership on every track request. Keep private responses out of shared caches. Expose only approved aggregates publicly. A public track, arbitrary CID lookup or share link needs a separate publication decision.

For annual reviews follow the [Unwrapped report model](2026-unwrapped.md). Record the year, actual coverage start, exclusive cutoff, input generations, metric definitions and calculation version. Allow year-to-date updates, final publication and corrections without silently changing past editions. Never present a partial collection year as a full year.

## Implementation and rollout

Each phase should be independently testable. All names, thresholds and retention windows above are proposed starting points.

| Phase | Work | Exit check |
| --- | --- | --- |
| 0 · Scope and fixtures | Confirm source permissions and publication boundaries. Build synthetic network, radio and controller fixtures. Define acceptable retention and resource limits. | Tests run offline with no credentials. Document which fields, audiences and collection modes are approved. |
| 1 · Durable capture | Add binaries, separate migrations, poll ledger, persistent spool, private replay objects and observability. Deploy the pilot processor first, then one fetcher with no public API. | Retry duplicates, stale versions, malformed responses, rate limits, database and R2 outages, restarts and lost acknowledgements. Every accepted poll is accounted for. Controller ingestion stays healthy. |
| 2 · Archive and sizing | Normalize observations and plan changes, write daily files, publish manifests and run the measurement period. | Compare counts and sampled tracks with replay input. Test UTC rollover, a failed upload, a crash before manifest publication, a late correction and restoration from backups. Approve measured capacity. |
| 3 · Flight reconstruction | Implement connection tracking, segment mapping, confidence and gap accounting. Review representative tracks. | Test same-login blips, changed login, CID conflict, paused flights, diversions, implausible jumps, multi-leg logins, touch-and-goes, oceanic crossings and a feed-wide outage. Replaying identical inputs gives identical assignments and totals. |
| 4 · vNAS classification | Add versioned airport and boundary data, controller frequency intervals and time-aligned radio matching. | Verify overflights, unfiled VFR, missing radios, dual tuning, shared frequencies, combined positions, stale feeds and ambiguous borders. Review false positives and unknown rates. |
| 5 · Recovery and operations | If approved, deploy a second collector and rehearse a production outage using isolated storage. Add alerts and a recovery runbook. | Prove ordered recovery through midnight with buffered live polls, uploader delay, corrupt objects and partial coverage. Confirm no lost or duplicate processed observations. |
| 6 · Queries and UI | Add an authorized track reader, aggregate jobs, API routes, a SolidJS map and collection quality indicators. | Benchmark random real R2 lookups, including multi-day and reconnected flights. Test access control, cache isolation, visible gaps, API timeouts and concurrent load. |
| 7 · Publication | Validate aggregate definitions, privacy, data coverage and annual report cutoffs. Reassess optional pruning and route simplification. | Reconcile daily and yearly counts, reproduce a previous edition and roll back a publication before enabling approved views. |

### Operations and rollback

- Give each service a separate Coolify deployment, persistent volume where needed, health checks and scoped secrets. Keep local development and production storage separate. Use disposable PostgreSQL and S3-compatible fixtures for failure tests.
- In SigNoz monitor last successful poll and source freshness separately for each feed, queue depth and age, spool bytes and oldest item, checkpoint lag, recovery severity, failed archive validation and last published day. Include controller poll age, database latency and free disk space during rollout.
- To pause publication, disable pilot routes and scheduled reports or restore the last verified manifest and statistics run. Keep collection running if safe and permitted. For resource pressure, stop analytics first, then pilot capture if needed. Preserve pending data within the approved retention policy. Resume from the last durable checkpoint and audit coverage. Controller services should require no changes.
- Before enabling cleanup, rehearse deletion across retained copies and verify that pending recovery data cannot expire silently.

**First deliverable.** Build the isolated capture and archive path through phase 2. Use the resulting measurements to decide retention, whether the backup VM has sufficient capacity and whether the production API can handle on-demand track reads.
