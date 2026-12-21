-- One statement gives all totals the same snapshot. Only order a timestamp,
-- never the payloads. Keep singleton rows for long intervals and group the
-- other polls by UTC day before building the bounded public response.
WITH polls AS (
    SELECT enqueued_at AS t, lag(enqueued_at) OVER (ORDER BY enqueued_at) AS prev
    FROM datafeed_messages
), groups AS (
    SELECT (t AT TIME ZONE 'UTC')::date AS day,
           CASE WHEN t - prev > make_interval(secs => $1::int) THEN prev END AS gap_start,
           min(t) AS first_poll, max(t) AS last_poll, count(*) AS checks,
           max(t - prev) AS longest
    FROM polls GROUP BY 1, 2
), days AS (
    SELECT day, sum(checks) AS checks, count(gap_start) AS gaps, max(longest) AS longest
    FROM groups GROUP BY day
), updates AS (
    -- created_at is the original capture time of the first poll with this
    -- version. updated_at belongs to the upstream feed and may be much older.
    SELECT (created_at AT TIME ZONE 'UTC')::date AS day, count(*) AS changes
    FROM datafeed_payloads GROUP BY 1
), calendar AS (
    SELECT (now() AT TIME ZONE 'UTC')::date - n AS day FROM generate_series(0, 29) n
), daily AS (
    SELECT day, coalesce(checks, 0) AS checks, coalesce(changes, 0) AS updates,
           coalesce(gaps, 0) AS gaps, extract(epoch FROM longest) AS "longestSeconds"
    FROM calendar LEFT JOIN days USING (day) LEFT JOIN updates USING (day)
), gaps AS (
    SELECT gap_start AS "start", last_poll AS "end", extract(epoch FROM longest) AS seconds
    FROM groups WHERE gap_start IS NOT NULL ORDER BY gap_start DESC LIMIT 10
), recoveries AS (
    SELECT gap_start AS "start", gap_end AS "end", recovered_count AS "restored",
           largest_gap_us / 1000000.0 AS "longestSeconds", coalesce(severity, 'pending') AS outcome
    FROM datafeed_recoveries ORDER BY gap_start DESC LIMIT 10
)
SELECT jsonb_build_object(
    'asOf', now(), 'firstPoll', min(first_poll), 'lastPoll', max(last_poll),
    'checks', coalesce(sum(checks), 0), 'updates', (SELECT coalesce(sum(changes), 0) FROM updates),
    'controllerSessions', (SELECT count(*) FROM controller_sessions),
    'callsignSessions', (SELECT count(*) FROM callsign_sessions),
    'positionSessions', (SELECT count(*) FROM position_sessions),
    'gapSeconds', $1::int, 'gapCount', count(gap_start),
    'longestSeconds', extract(epoch FROM max(longest)),
    'restored', (SELECT coalesce(sum(recovered_count), 0) FROM datafeed_recoveries),
    'days', (SELECT jsonb_agg(d ORDER BY day) FROM daily d),
    'recentGaps', coalesce((SELECT jsonb_agg(g ORDER BY g."start" DESC) FROM gaps g), '[]'),
    'recoveries', coalesce((SELECT jsonb_agg(r ORDER BY r."start" DESC) FROM recoveries r), '[]')
) FROM groups
