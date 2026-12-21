# vNAS Stats · Unwrapped

Use the [production deployment guide](unwrapped-production.md) to deploy the site and API, review a year, publish it and roll back a release.

**Working title for the experience — 2026 on Frequency**

Give every controller a moment they remember, every ARTCC a story its members can tell together and everyone a way to see what the entire vNAS community achieved.

> **You were there.** On August 14 at 23:42Z, you were on OAK_TWR with 17 other controllers across ZOA. That was ZOA's peak staffing for 2026.

The controller can open ZOA's public story at that moment. A friend following the public link sees the staffing peak and can sign in to find their own moment. No participant list is needed. All numbers, dates and activity in these examples are fictional.

## An annual feature, starting in 2026

Use the **year** to identify the edition people open and a **report ID** to identify the exact batch of statistics behind it. A second run for 2026 produces a new candidate for 2026. A run for 2027 leaves the 2026 edition alone.

### Generating and publishing an edition

1. Run the [Rust report generator](../backend/unwrapped_processor/README.md) with `unwrapped_processor --year 2027`. Use the same command for December rehearsals and the final run in January 2028. Set an optional `--cutoff` for a repeatable preview. Compute the year boundaries from January 1 UTC of consecutive years, including February 29 automatically.
2. End the report at the earliest of the next year boundary, the requested cutoff, now and the latest processed feed timestamp. Reject an empty window. Store the actual cutoff. Published partial reports are year-to-date until the full UTC window is available.
3. Read the source data once per batch from a consistent snapshot. Compute all three views and their percentiles, write a new report to PostgreSQL and exit. The default run remains private. Schedule `unwrapped_processor --year 2026 --publish` for daily advances through the full year.
4. After validation, publish by switching one year's report ID in a single transaction. This promotes controller, ARTCC and network results together. Corrections follow the same process. Roll back by pointing that year at its previous approved report. Keep published revisions and retire unused previews separately.

### Database layout

Use one set of tables for every year. Keep lookup keys and report metadata in columns. Store each view's typed statistics payload in JSONB. Keep story copy, card order and visual themes in the frontend.

| Proposed table | Key | Contents |
| --- | --- | --- |
| `unwrapped.reports` | `report_id` | Year, UTC start and cutoff, generation time, completion and validation state, calculation version, payload schema version, mapping snapshot reference and coverage notes |
| `unwrapped.publications` | `year` | One selected report ID per published year. The year, report ID and validation timestamp must match a validated year-to-date or full-year report. |
| `unwrapped.controller_stats` | `report_id, cid` | Personal totals, network percentiles and shared moments |
| `unwrapped.controller_artcc_stats` | `report_id, cid, artcc_id` | Contributions and percentiles within each ARTCC worked |
| `unwrapped.artcc_stats` | `report_id, artcc_id` | ARTCC statistics, comparisons and display name for that edition |
| `unwrapped.network_stats` | `report_id` | Aggregate vNAS review |
| `unwrapped.share_links` | `id` (UUID) | API-managed sharing preferences and token hash for a controller and year. Batch runs leave this table untouched. |

### Returning to past years

At `/unwrapped`, show the latest **published** year and a year picker. Keep permanent links at `/unwrapped/{year}`, `/unwrapped/{year}/artccs/{id}` and `/unwrapped/{year}/me`. Preserve the selected view when switching years. If the ARTCC or controller has no results that year, offer that year's network recap. Full personal history always requires sign-in. A personal share link grants access only to the selected fields for one year.

Ship a default theme and shared card components that work for any year. Populate the year from the report and render optional cards only when their fields exist. A new edition can have its own theme without requiring a new page. Keep a 2026 example payload in the frontend tests so new cards and schema changes don't break the archive.

### What becomes possible in 2027

> “You controlled on 18 more days than in 2026.”
>
> “ZOA added 240 staffed hours compared with last year.”

Compare the same CID, stable ARTCC or whole network across consecutive published full years. The API can read two stored results and subtract compatible measures without querying sessions. Confirm comparable coverage, metric definitions and ARTCC boundaries first. Use percentage points for changes in coverage rates. Treat an absent prior result as unknown and skip percentage growth from a zero baseline. Keep each year's percentile tied to its original peer group.

For future accuracy, capture the feed's ARTCC and facility IDs on new controller intervals, splitting intervals when attribution changes. Keep the historical mapping fallback for older records. This allows a position to move between facilities without rewriting the prior year's story.

## Three ways into 2026

Make `/unwrapped/2026` the public **Year in vNAS**. Offer **See my year** through VATSIM Connect and **Explore an ARTCC** through a public picker searchable by ID or name from the first screen. Someone arriving from an ARTCC's Discord can go straight to that ARTCC.

### The year in vNAS

Open with coverage across the network and build toward the busiest moment of the year. Scope every claim to the live vNAS feed. Other VATSIM activity falls outside this review.

| Card | Story and visualization |
| --- | --- |
| 1 · Coverage | Reveal unique controllers, total controller-hours and distinct primary positions. Count a visitor just once across vNAS. Show how often at least one position was staffed and how often at least one Center was staffed. |
| 2 · Daily rhythm | A 24-hour UTC chart answers “When do the scopes light up?” For each hour of the clock, divide controller-seconds by observed seconds across the year. Mark the hour with the most controllers on average. |
| 3 · Calendar | Highlight the UTC day with the most controller-hours on a year calendar. Show how many distinct controllers worked that day. The day with the largest total can differ from the instant with the highest staffing. |
| 4 · ARTCCs | Show each ARTCC's share of vNAS controller-hours. Tap a row to open its story. Show unattributed time separately so the shares reconcile. |
| 5 · Peak staffing | “At 01:14Z on October 17, **186 controllers** were on position across **21 ARTCCs**.” Plot a one-hour staffing timeline and show headcounts by position type or session rating at the peak. |
| 6 · Records | Show the longest callsign run, facility records, peak positions, the ten leading controllers by hours and the longest sessions by position type. |
| 7 · Iron Mic | Show the monthly winners by category, callsign and ARTCC, the leaders by number of wins and an independent annual contest based on callsign uptime. |
| 8 · Summary | A public summary with headcount, controller-hours, peak staffing and Center coverage. Offer **Copy image** and **Save PNG**. Offer **Copy vNAS link**, **Explore an ARTCC** and **See my year**. |

Show each ARTCC's total controller time and share of the reporting period's network hours. The CTR, TRACON (APP and DEP), TWR, GND and DEL filters compare hours and two percentages. Divide an ARTCC's hours in the selected type by all vNAS hours of that type for the network share and by that ARTCC's total controller hours for its local share. Rank by hours or local share. Use horizontal bars to compare the shares. Keep the network peak on the vNAS timeline and each ARTCC's own peak on its local timeline. Controllers who were on position during the network peak can see that in their private recap.

### Controller and ARTCC stories

| Card | Controller | ARTCC |
| --- | --- | --- |
| 1 · First check-in | “Your year started on OAK_TWR on January 4.” Use the first recorded position in the year. | “214 controllers staffed ZOA this year.” Include everyone who worked a position there, including visitors. |
| 2 · Time on frequency | “You controlled for **126h 18m** across **63 days**.” Reveal the active days on a calendar. | “Together you put in **12,480 controller-hours**. Someone was on position for **4,102 hours**.” Show how simultaneous shifts overlap. |
| 3 · Familiar ground | “You spent **42 hours** on OAK_TWR.” Show the top three callsign groups by time and the number of distinct primary positions worked. | “**OAK_TWR** had **1,208 hours** of staffing.” Show the top three callsign groups by time staffed. |
| 4 · The rhythm | “August was your busiest month, with **24 hours** on frequency.” Draw twelve monthly bars. | “On August 14, ZOA logged **96 controller-hours** in one day.” Highlight the busiest day on the calendar. |
| 5 · Peak staffing | “You were there.” Highlight the viewer's interval on a short staffing timeline around their personal peak. | “**18 controllers** were on position together at **23:42Z on August 14**.” Show the timeline and position and rating breakdowns at this ARTCC’s own peak. |
| 6 · Records | Show personal sessions with local and network ranks, busiest week, position variety, frequent collaborators and contributions by ARTCC. | Show continuous runs, facility records, exclusive time, controller hours leaders and session records. |
| 7 · Sign-off | One portrait image with total time, days, top callsign group and peak staffing during a shift. Offer **Share my Unwrapped**, **Copy image**, **Save PNG**, **Replay** and **See ZOA's year**. | List this ARTCC’s monthly Iron Mic wins and any annual category leaders. One portrait image with controller count, controller-hours, staffed hours and peak staffing. Offer **Copy image**, **Save PNG**, **Copy ARTCC link** and **See my year**. |

### Iron Mic

Reuse [Iron Mic scoring](../backend/unwrapped_processor/README.md#iron-mic-in-calculation-15) in the report snapshot. Show completed UTC monthly contests separately from the provisional leaders for the open month. Calculate the annual standings directly from callsign uptime over the reporting window. Use “Year-to-date leaders” until all twelve contests are complete. Show the top three in each annual vNAS category. Keep only winners in the monthly calendar and ARTCC results. Show uptime next to each duration. Divide staffed seconds by elapsed UTC seconds from the start of the month or year through the earlier of the next boundary and the report cutoff. Show one decimal place, matching the live tracker. Headline the Iron Mic share card with the number of distinct monthly winning callsigns and include the highest annual uptime. Preserve tied callsigns and credit their mapped ARTCCs. Keep the championship calendar independent of display time zones and available in the standalone preview.

### Time zones and records

The picker defaults to UTC and remembers the display zone in the browser. Use the offset at each event for timelines and session starts. Keep the annual hour buckets in UTC. Relabel the Daily Rhythm axis in the selected zone, including both standard and daylight time when applicable. Show the local interval of the selected UTC calendar day, clipped at the report cutoff. Never move day cells, recompute streaks or change ranks, aggregates or image totals when changing zones.

“Longest sessions” opens with the five longest sessions across all eligible types. Merge the five results per type, sort by exact duration and rerank ties across types. The type filters keep their original ranks. Pair the longest continuous staffing duration with the distinct controller count from that same run. In ARTCC summaries, collapse identical Center runs and omit redundant Center facility totals. Airport coverage combines Tower, Ground, Clearance Delivery and Ramp, counting overlapping coverage once.

See the [record definitions](../backend/unwrapped_processor/README.md#records-in-calculation-14) for leaderboard fields and thresholds. Signed-in viewers opening an hours table can see their own row marked using a separate private request with the same report ID. Session images contain duration, callsign, type and rank. Keep dates and exact times off the image and leave the public link projection unchanged.

### Percentile comparisons

Put one comparison under the relevant card and offer **See all comparisons** in the summary. Let the viewer inspect the metric, comparison group, group size and tie rule. Use a strip of 100 dots for large groups and one dot per ARTCC for small groups. Keep personal comparisons off the share image unless the controller selects one.

| View | Compare against | Measures | Illustrative copy |
| --- | --- | --- | --- |
| Controller across vNAS | All distinct CIDs with at least one hour of eligible time across vNAS in 2026, including people who never open their recap | Controlling time, active UTC days, positions, longest active-day streak and distinct coworkers | “You controlled on more days than 92% of other vNAS controllers with at least an hour on position.” |
| Controller within an ARTCC | Everyone with at least one eligible hour in that ARTCC, including visitors. Default to the ARTCC where the viewer spent the most time. | The same five measures restricted to activity **in that ARTCC** | “Your 84 hours at ZOA put you in the 88th percentile for time worked there.” |
| ARTCC across vNAS | Each ARTCC with positive attributed time and reliable data for the same reporting window, weighted equally | Staffed hours, Center staffed hours, controller-hours and peak simultaneous controllers | “ZOA ranked 3rd of 21 ARTCCs for staffed hours, ahead of 90% of the others.” |

Lead the controller story with the stronger of time and active days, naming the metric. Lead the ARTCC story with staffed hours and its exact rank. Include the percentile in the detail view because a single rank can move it by several points. Describe participation and staffing only. ARTCC size, demand and position mix vary. Avoid a composite performance score.

**Calculation**

Apply the 3,600-second minimum to cumulative unrounded time per comparison group. Controllers below the threshold still get a recap and contribute to headcounts, staffing peaks and totals. For example, 40 minutes at ZOA and 30 at ZLA qualifies someone for the network comparison only. The minimum applies only to controller percentiles.

1. Build one row per subject per comparison group before ranking. Use unrounded values and the same published report version for all peers. Exclude missing measurements. A controller working at two ARTCCs has one global row and one local row in each.
2. Define the percentile as the share of **other** subjects with a strictly lower value. For group size `N` including the subject and `L` lower values, display `floor(100 × L / (N − 1))`. Compute from integer counts using ascending SQL `rank() - 1` for `L`. Equal values receive the same percentile. For the descending rank, use one plus the number of higher values and label ties.
3. For example, 18 lower values among 20 other ARTCCs gives 90%. If two ARTCCs tie for third with 17 below them, both get 85%. If everyone ties, show the shared value without a percentile. Use “highest” for a sole leader. Avoid translating a percentile directly to a “top X%” badge when a tie straddles the cutoff.
4. As a starting product choice, show controller percentiles only for groups of at least 20 people. For ARTCC groups of 2–9, show rank alone. Skip comparisons with no peers. Keep the raw achievement as the headline when neither personal metric is above the median. All eligible comparisons remain available in the details.

### Hours per controller

The vNAS and ARTCC summaries show the 25th, 50th (median), 75th and 90th percentiles of total time per controller in that scope. Each threshold is an interpolated duration. For example, a median of 40 hours means at least half the qualifying controllers logged 40 hours or less. Personal rankings still use the strictly-lower peer rule above.

The selector defaults to **All ratings**. A controller who logged 15 hours at S1 and 25 at S2 contributes 40 hours overall, 15 to the S1 distribution and 25 to S2. Use the user rating stored on the session. Apply the one-hour and 20-person minimums independently within each scope and rating. Older editions without this optional data retain their original summaries.

### Make the highlight work for everyone

- **Matched the ARTCC peak** — Use “You were there” if the viewer worked during that ARTCC's peak. Link to the matching peak, even if the public recap defaults to a different tie.
- **Worked a different shift** — “At your busiest moment, you and 11 others staffed ZOA together.” Link to the ARTCC recap without implying the viewer was present at its annual peak.
- **Only worked solo** — Celebrate their most active day or a return to a familiar position. Skip the staffing comparison.
- **Very little activity** — For one day, combine the first position, time and a thank-you into a short recap. Omit repetitive superlatives. Even a single short shift gets a card.
- **No recorded controlling time** — Explain the UTC window and observer exclusion, offer the ARTCC picker and a way to report missing data. Distinguish this from a failed request or an unpublished year.

### Presentation and sharing

On desktop, scroll through the full story. A sticky section menu tracks progress and supports direct jumps. The image preview follows the active section. Below 900 pixels, use one section at a time with visible Back and Next buttons and horizontal swipes. Keep keyboard navigation, reduced motion and the text recap available in both layouts.

The [image renderer](../frontend/src/unwrapped/poster.ts) uses original artwork inspired by the [FAA ERAM display](https://www.faa.gov/air_traffic/technology/eram) and [vNAS ERAM data blocks](https://docs.virtualnas.net/crc/eram/). Its aircraft and map are decorative. The interactive timeline uses actual staffing counts. Calendar shades group active UTC days by duration into five bands for each view. Tied days share a shade. Gray means no activity and dates beyond the report cutoff stay blank.

Each [story chapter](../frontend/src/unwrapped/stories.ts) and explicitly selected comparison has a [share card](../frontend/src/unwrapped/ShareCard.tsx). Its preview uses the same 1080 × 1350 PNG as **Copy image**, **Save PNG** and the native share sheet where supported. Paste directly into chat with Ctrl+V or Cmd+V. A download and selectable text remain available when clipboard access is blocked.

Render in the browser from the [approved summary fields](../frontend/src/unwrapped/summary.ts). Keep names, CIDs, shift times, private links and account controls out of the image and filename. Mark unpublished development editions as previews. Show the public UTC cutoff on published year-to-date images. Copying, saving or sharing a file never creates a public link. A pasted image remains a snapshot even if the report changes or the owner revokes a link.

### Personal share links

All vNAS and ARTCC reviews are public without login or membership checks. Personal reviews start private. A controller can sign in through VATSIM Connect and publish a limited view of their own recap. Anyone with the link can open or forward it without signing in. There is no public controller directory or lookup by CID.

1. **Choose and preview.** Offer total time, active days, favorite positions, percentiles and achievements. Leave name, CID and detailed activity calendar off by default. Show exactly what recipients will see before creation. Keep exact shift times, private overlays and account controls out of shared views. Saving an image alone never creates a link.
2. **Create and copy.** Issue one active link per controller per year at `/unwrapped/{year}/share/{token}`. Show the full URL once, with a copy button. Links have no default expiry. Explain that a corrected edition can change the numbers shown.
3. **Manage.** Let owners review settings, edit visible fields, replace a lost link or revoke it. Edits keep the URL. Replacement invalidates the old URL. Revocation stops subsequent requests, but copies already downloaded and third-party previews may persist.

**Storage and retrieval**

- The API stores `id`, `cid`, `year`, unique `token_hash`, `visibility_settings` (JSONB), `created_at`, `updated_at`, nullable `expires_at` and nullable `revoked_at` in PostgreSQL. Generate an opaque, cryptographically random URL-safe token and persist only its hash. Never log raw tokens or send share URLs to analytics.
- Enforce one unrevoked row per `(cid, year)` with a partial unique index. Retire expired rows before reissuing. Replace a link by revoking the prior row and creating the new one in a single transaction.
- On each read, match the token hash and year, verify the link is active, then load that CID's results from the year's current published report. A correction or rollback keeps the link valid. Unknown, wrong-year, revoked, expired and unavailable shares all return the same unavailable response.
- Build a separate shared response on the server using only the approved fields. Store explicit field selections so new statistics stay hidden until selected. Apply those rules to nested data, captions, downloads and previews. Use the same filtering for the owner's preview.
- Keep share pages out of search indexes and omit referrers. If adding Discord previews, render Open Graph metadata on the server or at the edge from the filtered response. Review the [privacy policy](../frontend/src/components/Privacy.tsx) before enabling sharing.

## What counts

Use one set of eligible intervals to calculate all three stories. Publish a short “How we counted” explanation with each recap.

| Measure | Proposed rule |
| --- | --- |
| Reporting window | Start the first edition at 2026-01-01 00:00:00Z, inclusive. Stop at the report cutoff, exclusive. Count only the portion of each session inside the window, even when it crosses a year boundary. |
| Eligible controllers | Include active students, instructors and visiting controllers regardless of rating or home ARTCC. Exclude rows marked `is_observer` and any ATIS connections. Any positive eligible time earns a review. |
| ATIS | The schema has no dedicated ATIS flag. Check for a case-insensitive `ATIS` suffix in `callsign_sessions.suffix` or a final `_ATIS` segment in `controller_sessions.connected_callsign`. Count matches in the audit and exclude them from all views. |
| Session boundaries | Use the intervals from the [existing processor](../backend/datafeed_processor/src/main.rs). A change in login time or primary position starts a new session. Inactivity or disappearance closes the previous session. Preserve short reconnects as separate sessions. Never fill gaps between them. |
| Eligible time | Select overlapping `controller_sessions.active_span` rows, including completed sessions. Clip using `start_time` and `end_time`, capping open rows at the last confirmed observation (`last_seen`) and the report cutoff. Drop zero or negative spans. Preserve the processor's handling of short feed interruptions. Investigate longer gaps before adjusting totals. |
| Personal totals | Merge overlaps per CID. Split at UTC midnight to count distinct active dates and assign actual time to each day and month. Rank on unrounded durations. Display positive durations below a minute as “<1m”. |
| ARTCC attribution | Include every ARTCC and facility, including retired positions and `SJU_APP`. Attribute time to the primary position worked, regardless of roster changes. Match `controller_sessions.primary_position_id` to `facility_positions.id`, then `facility_positions.facility_id` to `facilities.id`. Read `facilities.root_artcc_id`. Keep unresolved time in personal totals and report it separately in the audit. |
| Controller-hours | Within an ARTCC, add each distinct controller's time. Count each CID once in that ARTCC's annual headcount. Someone who visited two ARTCCs counts in both. |
| Staffed hours | Merge eligible intervals across everyone in the ARTCC or across all of vNAS for the network review. Count each instant once if any eligible position was staffed. This says nothing about how much airspace was covered. |
| Time with at least one position staffed | Divide staffed seconds by the entire reporting window, including time before the first session and after the last session. Display as a percentage. |
| Time with at least one Center staffed | Keep only callsign groups ending in `_CTR` (case insensitive), merge overlapping intervals and divide by the same full reporting window. Count simultaneous Centers in different ARTCCs once for vNAS. Center time is included in overall staffed time. |
| Callsign groups | Join via `callsign_session_id` and use `prefix_suffix`, so split callsigns roll up together. Personal rankings use the controller's duration. ARTCC rankings use the union of intervals for each group within that ARTCC. Use full eligible data, independent of Iron Mic's leaderboard limit and contest exclusions. |
| First position | Use the earliest eligible interval. Show the recorded group or a verified position label. For a carry-in from December, say “You were already on position when 2026 began.” |
| Peak staffing | Count simultaneous distinct CIDs within one ARTCC, including the viewer. Use half-open intervals so a relief at exactly the same timestamp never adds an extra controller. Label this as a staffing peak. |

Suppose A works 20:00–22:00Z and B works 21:00–23:00Z in the same ARTCC. That's 4 controller-hours, 3 staffed hours, and a peak of 2 from 21:00–22:00Z. If C relieves A at 22:00Z, the peak remains 2.

### Calculating the shared moment

1. Merge intervals per ARTCC and CID. Resolve conflicting simultaneous assignments before publication. Add a +1 at each start and a −1 at each end. Sum changes at identical timestamps before computing a running count per ARTCC.
2. Record each positive-duration interval at the maximum. Show the earliest peak by default on the public page. For each controller, find the highest staffing count during their own intervals across all ARTCCs. Break ties by preferring an ARTCC peak, then the earliest instant, then ARTCC ID. For other cards use earliest date or alphabetical ID to break ties.
3. Compare the viewer's peak to that ARTCC's maximum. Use the stronger “You were there” copy only for an exact match. Keep the viewer's position and time overlay private. A public link can reference a published peak by its ordinal within the year, without a CID or personal timestamp.
4. Render 30 minutes on each side from aggregate counts, clipping at year boundaries and marking missing observations. If the timeline is too costly for launch, keep the peak number, date and caption.

### Calculating the vNAS peak

Run the same count across all eligible intervals merged per CID, including time with unresolved ARTCC mappings. Choose the earliest instant at the maximum. Count the distinct CIDs in each ARTCC **at that instant** and keep an unattributed bucket. Adding each ARTCC's annual maximum would mix different moments. For the private “You were there” message, require the viewer's eligible interval to contain the featured instant.

Use [activity snapshots](../backend/shared/migrations/20251210212628_add_active_stats.sql) to cross-check timing and coverage. The [processor](../backend/datafeed_processor/src/main.rs) records counts of active sessions without a separate observer filter. Recompute headline figures from the eligible intervals so all three stories use the same definition. The [current report schema](../backend/unwrapped_processor/README.md#reading-schema-3) uses the elapsed portion of each UTC hour in the reporting window, including quiet time. Check for confirmed collection gaps before publication. The generator cannot distinguish missing observations from quiet time using session rows alone.

## Check the data before committing to the cards

The collector has been running since at least January 1, 2026, with occasional brief interruptions reported. Verify the timestamps and historical mappings on a development copy before publishing.

### Development data

Use a consistent snapshot in a separate PostgreSQL database. Start with the following tables from the same point in time. A full production clone is unnecessary.

| Tables | What to keep |
| --- | --- |
| `controller_sessions`, `callsign_sessions`, `position_sessions` | Sessions overlapping the reporting window, including carry-ins and all referenced rows. Preserve timestamps, relationships, original names and CIDs so known sessions can be verified against the source. |
| `facilities`, `facility_positions` | Full directory, including inactive entries and parent records. |
| `session_activity_stats` | Observations from the start of the year through the snapshot, plus the last observation before January 1 if available. |

Leave out authentication sessions, secrets, queued messages and the compressed payload archive. Keep the backup and credentials outside Git and bind the development database to loopback only. For historical mapping discrepancies, request targeted extracts of position and ARTCC IDs at the relevant timestamps. Keep development disconnected from the live fetcher and processor so the next live feed cannot close sessions from the copied snapshot.

### Audit checks

- **Collection gaps.** Compare consecutive `datafeed_messages.enqueued_at` timestamps from the backup to check how regularly the [fetcher](../backend/datafeed_fetcher/src/main.rs) queued the feed. Report the longest gaps and inspect sessions spanning them. The [processor](../backend/datafeed_processor/src/main.rs) writes an activity snapshot only when the feed timestamp changes. A quiet stretch in `session_activity_stats` alone cannot establish a collector outage. Track snapshot coverage separately and keep the raw message history out of the reporting database.
- **Historical ARTCCs.** The [feed](../backend/shared/src/vnas/datafeed.rs) carries `artcc_id`, but [controller sessions](../backend/shared/migrations/20250325162010_initial_create.sql) don't store it. The [updater](../backend/artcc_updater/src/main.rs) maintains a [facility directory](../backend/shared/migrations/20250327090000_create_facilities.sql), without a dated assignment history. Measure unmapped hours by month and position. Compare a sample of mapped positions across months against retained compressed feed payloads, prioritizing peaks, retired positions and high-hour IDs. Resolve exceptions with dated overrides from the feed. Freeze the verified mapping with the report.
- **Session meaning.** A reconnect or primary position change can create a new row. The [update query](../backend/datafeed_processor/src/database/queries.rs) can overwrite observer status and the connected callsign. Check examples against the feed before attributing time. Avoid claims about login counts, uninterrupted shifts or exact callsign changes.
- **Reconciliation.** Compare person-hours across all ARTCCs plus unresolved time to all eligible personal time. Verify staffed hours never exceed controller-hours or the reporting window, and each personal staffing peak is at most the corresponding ARTCC peak. Check the share of controllers who would get each highlight variant.
- **Network and peer checks.** Verify that ARTCC counts plus unattributed controllers at the featured instant equal the network peak. Reconcile network headcount to all distinct CIDs with positive eligible time. Separately reconcile each controller comparison group to CIDs with at least 3,600 eligible seconds in that scope. Publish group sizes and exclusions in “How we counted.”

## Delivery plan

**December 2026 launch.** Publish the year-to-date report daily and use the same command to finalize it after the processor passes January 1, 2027 at 00:00 UTC.

| Order | Work | Ready when |
| --- | --- | --- |
| 1 · Prove the story | Audit all months collected so far. Reconstruct the vNAS peak, an ARTCC's contribution and a consenting tester's personal recap. Also try a visitor and a single-shift controller. | The counts agree with the source feed. A tester can explain both hours figures and identify who is in each comparison group. |
| 2 · Build the report | Add a repeatable Rust batch command with PostgreSQL queries. Accept year and cutoff. Produce annual vNAS, ARTCC and CID results, then compute peer comparisons. Store the cutoff, calculation version and data quality notes. | A second run against the same input produces identical stats. A new version can be validated before switching all three views together. No request scans a year of sessions. |
| 3 · Serve all three views | Extend the [Axum router](../backend/data_api/src/v1/router.rs) with the endpoints below. Verify VATSIM Connect from the deployed frontend through the callback and back to the recap. | Logged-out users can explore vNAS and ARTCCs. Signing out and signing in as another controller never shows the previous recap. |
| 4 · Build the cards | Add Solid routes in [router.tsx](../frontend/src/router.tsx), TanStack Query hooks, a shared story component, comparison details, summary and image export. Link from the home page and navigation. | All three paths work on mobile and desktop. Check keyboard flow, reduced motion, long labels, a missing year, expired login and image readability in Discord. |
| 5 · Enable sharing | Add link storage, owner controls, preview and the shared view. | A signed-out recipient sees only the selected fields. Replacing or revoking a link stops access through the old URL. |
| 6 · Publish | Recompute after year-end, reconcile, review outliers and verify public responses and images. Publish the approved version and keep the previous version available for rollback. | Public links work without login. Sample personal cards match the approved report. Aggregate story completions and image saves can be counted without collecting CIDs. |

### API and access

The [Unwrapped router](../backend/data_api/src/v1/unwrapped/router.rs) is mounted once at `/v1/unwrapped`. The public and personal recap endpoints resolve the selected report in `unwrapped.publications` and pin its ID for all lookups during the request. A new batch stays invisible until publication.

- `GET /v1/unwrapped/years` returns a JSON array sorted newest first, or `[]` before the first publication. Each object has `year`, `reportId`, `cutoff`, `calculationVersion` and `schemaVersion`.
- `GET /v1/unwrapped/{year}/artccs` returns a `report` object with the same metadata and an `artccs` array of `id` and `name` pairs sorted by ID. Unknown and unpublished years both return HTTP 404.

- The vNAS, ARTCC and personal endpoints return the same `report` metadata alongside versioned `stats` from the [report schema](../backend/unwrapped_processor/README.md#reading-schema-3). The vNAS response includes `artccs` sorted by controller time, each with its percentage of network hours and contribution at the featured peak. Unattributed time and headcount remain separate. ARTCC detail adds `id` and `name`. Suppress activity details when the scope has fewer than two contributors.
- The personal response includes `artccs` with the viewer's local results sorted by time and a `highlight` of `shortVisit`, `solo`, `artccPeak`, `biggestCrew` or `activity`. The server reads the CID exclusively from the VATSIM Connect session. A missing login returns 401. Missing reports, unknown ARTCCs and controllers without eligible time have separate 404 messages. Personal responses use `private, no-store`.

#### Local rehearsal

Build with `cargo run --locked -p data_api --features unwrapped-preview` from `backend/` using the existing API settings, OAuth credentials and [development database connection](../backend/unwrapped_processor/README.md#run-against-the-development-snapshot). Set `VNAS_UNWRAPPED_PREVIEW_REPORT_ID` to the UUID from the development generator. This build binds the API to `127.0.0.1:8080`. Keep it local. The extra prefix `/v1/unwrapped/preview/{year}` supports `/vnas`, `/artccs`, `/artccs/{id}` and the authenticated `/me` for that one unvalidated report. Responses have `report.preview = true` and disallow storage. Standard builds omit the preview routes. The regular year picker only lists publications.

With the preview API running, use `VITE_UNWRAPPED_PREVIEW_YEAR=2026 pnpm dev` in `frontend/` and open `/unwrapped`. The development frontend uses the preview endpoints for that year. Production builds always use the published API.

Run `cargo test --locked -p data_api -- unwrapped --include-ignored` with the development connection after generating a preview for an unpublished year. The publication test rolls back its synthetic editions. The request tests use in-memory sessions and never contact VATSIM.

#### Routes

| GET path | Audience | Returns |
| --- | --- | --- |
| `/v1/unwrapped/years` | Public | Published years and their current report versions, newest year first |
| `/v1/unwrapped/{year}/vnas` | Public | Network totals, featured peak and its ARTCC breakdown, hourly profile, busiest day and ARTCC shares |
| `/v1/unwrapped/{year}/artccs` | Public | Published ARTCC IDs and names for the picker |
| `/v1/unwrapped/{year}/artccs/{id}` | Public | Aggregate values, ARTCC comparisons, presence at the vNAS peak and staffing timeline around the earliest peak |
| `/v1/unwrapped/{year}/me` | Signed-in controller | Personal values, comparisons, presence at the vNAS peak, highlight variant and related ARTCC link, using only the CID from the [server session](../backend/data_api/src/v1/session.rs) |
| `/v1/unwrapped/{year}/share/{token}` | Anyone with the link | Selected personal fields for that year only |
| `/v1/unwrapped/{year}/me/shares` | Signed-in owner | Share IDs, status, dates and settings, excluding tokens and hashes |

#### Personal share configuration

[Sharing](../backend/data_api/src/v1/unwrapped/handlers/sharing.rs) is disabled by default. Apply the [share-link migration](../backend/shared/migrations/20261216010000_create_unwrapped_share_links.sql) through the normal migration process. Review the [privacy notice](../frontend/src/components/Privacy.tsx) and exclude both the frontend and API token paths from server, proxy and analytics logs. The [nginx configuration](../frontend/nginx.conf) disables access logging on the frontend token route. Check the deployed site's headers and any upstream logging separately.

The [owner controls and anonymous page](../frontend/src/unwrapped/Sharing.tsx) use the same filtered preview. Test the full flow with `pnpm test:postgres` from `frontend/` before rollout. On the target host check a direct visit to `/unwrapped/2026/share/{token}` in a signed-out browser, verify no-store, noindex and no-referrer, then revoke the link and reload.

Set `VNAS_UNWRAPPED_SHARE_ORIGIN` to the exact frontend origin, such as `https://stats.example.org` or `http://localhost:3000`. HTTPS is required except on loopback. This origin determines the share URL and must match the browser's `Origin` header on all management writes. Use the same origin as the configured frontend login success URL. No share route accepts a preview report. Share reads return the selected fields from the current publication. All management and share responses request no storage, no indexing and no referrer.

Use these authenticated operations under `/v1/unwrapped/{year}`. The CID comes only from the session. Each lookup is scoped to that CID and year.

| Method and path relative to the year | Action |
| --- | --- |
| `POST /me/shares/preview` | Preview the exact shared response without creating a link. |
| `POST /me/shares` | Create a link for a published personal recap. Require an explicit replacement request with the current share ID to rotate an active link. Return the URL once. |
| `PATCH /me/shares/{id}` | Update the approved fields for an active link. |
| `DELETE /me/shares/{id}` | Revoke the link. |

Shared previews and recipient responses include the report year, its public UTC cutoff and only the selected statistics. Preview, create and edit accept a nonempty `fields` array. An edit replaces the entire selection. Creation additionally accepts `replaceId` and a future `expiresAt` in RFC 3339 format. Omit both for a first link with no expiry.

```json
{
  "fields": ["totalSeconds", "activeDays", "topCallsigns", "biggestCrew"]
}
```

The [field allowlist](../backend/data_api/src/v1/unwrapped/models.rs) also includes `positionCount`, `longestActiveDayStreak`, `longestSessionSeconds`, `coworkerCount`, `artccPeaksWitnessed`, `presentAtNetworkPeak`, `timePercentile`, `activeDaysPercentile` and `positionCountPercentile`. Unavailable percentiles are omitted. The shared crew contains just the ARTCC ID, count and peak match. Callsigns include only the group and duration. No selection grants access to a CID, name, calendar, exact timestamps or private timeline.

A successful create returns HTTP 201 with `link` metadata and a one-time `url` pointing at the frontend. An existing active link without its correct replacement ID, or an unavailable published recap, returns 409. The owner list never returns URLs or hashes. Wrong-year, revoked, expired and unknown links return the same 404. Share tests use an isolated transaction with synthetic reports and never create a live share.

For each eligible comparison return the metric, scope, optional ARTCC ID, group size, percentile when available, rank and tie count. Keep controller identifiers and other controllers’ personal reports out of responses.

Return typed values in seconds and UTC timestamps, plus report year, cutoff and version. Distinguish an unpublished year, unknown ARTCC, unauthorized request and a signed-in user with no eligible time. Cache public aggregate data by version. Use `private, no-store` for personal reviews, share management and token-based responses. Clear personal query state on logout.

The [API](../backend/data_api/src/main.rs) accepts credentialed browser calls from the configured frontend origin. The website and API can run on separate HTTPS subdomains of the same site. Follow the [sign-in configuration](../frontend/README.md#sign-in-configuration) and verify the deployed VATSIM callback. Use the [auth provider](../frontend/src/auth/AuthProvider.tsx) for the owner view and share management. Public rankings, vNAS and ARTCC requests omit cookies. Public reports include aggregate statistics and the limited leaderboard fields described above. Suppress small-group breakdowns that would reveal an individual's activity.

### Release tests and scope

- Test 3,599 versus 3,600 seconds, short visits adding up across ARTCCs, a student and instructor, an observer, ATIS suffixes with mixed case, `SJU_APP`, a home ARTCC change and a short reconnect that must remain two sessions.
- Test anonymous access, a second account attempting to manage another controller's link, concurrent creation, edits, replacement, revocation, expiry and wrong-year requests. Verify that republishing updates approved values without exposing new fields. Inspect the response, rendered cards, image and metadata for hidden values.
- Rehearse a second year before the first launch. Publish a test 2026 report, generate a private 2027 preview, then publish and roll back a 2027 correction. Verify that 2026 links, totals and rankings never change, the picker excludes previews, and a 2028 run includes February 29.
- Test crossing New Year's in both directions, UTC midnight, open sessions, observer-only activity, overlapping duplicates, position changes, same-instant relief, feed gaps, retired positions, unresolved IDs, visits to two ARTCCs and ties.
- Test tied leaders, all-equal values, one peer, the 19/20 controller threshold, an ARTCC visitor whose global and local hours differ, and ARTCC peaks at different times. Verify that sign-ins never change the rankings.
- Launch with totals, the shared moment and downloadable summaries for all three views. Include global controller percentiles and ARTCC staffed-hours comparisons first. Add local comparisons, top callsigns and rhythm cards once the data checks pass. If time is tight, trim animation and charts first.
- The report includes the longest uninterrupted callsign relay and contributor counts. Only compare years after confirming comparable coverage.
- Leave out aircraft counts, named events, training milestones, roster membership and named teammate rankings. The first release can tell its story using recorded staffing alone.
