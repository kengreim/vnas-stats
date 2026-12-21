-- Run with psql -X -v year=2026 -v target=UUID -f ... against the intended database.
\set ON_ERROR_STOP on
BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;
SET LOCAL TIME ZONE 'UTC';

-- Require one exact report and its network row. A missing result stops psql.
SELECT r.report_id AS candidate
FROM unwrapped.reports r JOIN unwrapped.network_stats USING (report_id)
WHERE r.year = :'year'::integer AND r.report_id = :'target'::uuid
\gset

SELECT current_database(), current_user, r.year, r.report_id, r.generated_at,
       r.start_time, r.cutoff, r.latest_observation, r.validated_at,
       r.calculation_version, r.schema_version, p.report_id AS current_publication
FROM unwrapped.reports r LEFT JOIN unwrapped.publications p USING (year)
WHERE r.report_id = :'candidate';

SELECT quality FROM unwrapped.reports WHERE report_id = :'candidate';

WITH areas AS (
    SELECT count(*) AS artccs,
           sum((payload #>> '{activity,totalSeconds}')::numeric) AS seconds,
           sum((payload ->> 'controllersAtNetworkPeak')::integer) AS at_peak
    FROM unwrapped.artcc_stats WHERE report_id = :'candidate'
), people AS (
    SELECT count(*) AS controllers,
           sum((payload #>> '{activity,totalSeconds}')::numeric) AS seconds
    FROM unwrapped.controller_stats WHERE report_id = :'candidate'
)
SELECT a.artccs, c.controllers, n.payload ->> 'controllerCount' AS reported_controllers,
       n.payload #>> '{activity,sessionCount}' AS sessions,
       round(t.seconds / 3600, 2) AS controller_hours,
       round(t.seconds - c.seconds, 6) AS controller_delta_seconds,
       round(t.seconds - a.seconds - (r.quality ->> 'unmappedSeconds')::numeric, 6)
           AS artcc_delta_seconds,
       (n.payload #>> '{peak,count}')::integer - a.at_peak
           - (r.quality ->> 'unmappedAtNetworkPeak')::integer AS peak_delta,
       n.payload #>> '{ironMic,completedMonths}' AS completed_months,
       n.payload -> 'peak' AS peak
FROM unwrapped.network_stats n JOIN unwrapped.reports r USING (report_id)
CROSS JOIN areas a CROSS JOIN people c
CROSS JOIN LATERAL (SELECT (n.payload #>> '{activity,totalSeconds}')::numeric AS seconds) t
WHERE n.report_id = :'candidate';

SELECT a.artcc_id, a.name, a.payload ->> 'controllerCount' AS reported_controllers,
       (SELECT count(*) FROM unwrapped.controller_artcc_stats l
        WHERE l.report_id = a.report_id AND l.artcc_id = a.artcc_id) AS local_rows,
       round((a.payload #>> '{activity,totalSeconds}')::numeric / 3600, 2) AS hours,
       a.payload #>> '{peak,count}' AS peak,
       a.payload ->> 'centerCoveragePercent' AS center_coverage_percent
FROM unwrapped.artcc_stats a WHERE a.report_id = :'candidate' ORDER BY a.artcc_id;
COMMIT;
