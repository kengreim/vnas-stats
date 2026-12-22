-- One snapshot, even if the processor finishes a day during this read.
-- Restrict the lateral scan to missing days (normally just today).
WITH saved AS (
    SELECT day, poll_count, update_count, first_poll, last_poll, longest_interval, gaps
    FROM datafeed_daily_stats
    WHERE computed_at IS NOT NULL AND gap_seconds = $1::int
      AND day < (now() AT TIME ZONE 'UTC')::date
), missing AS MATERIALIZED (
    SELECT day FROM datafeed_stat_dates EXCEPT SELECT day FROM saved
), summaries AS (
    SELECT * FROM saved
    UNION ALL
    SELECT m.day, s.* FROM missing m
    CROSS JOIN LATERAL datafeed_summarize_day(m.day, $1::int) s
), joined AS (
    SELECT *, max(last_poll) OVER (
        ORDER BY day ROWS BETWEEN UNBOUNDED PRECEDING AND 1 PRECEDING
    ) AS prev
    FROM summaries
), days AS (
    SELECT day, poll_count, update_count, first_poll, last_poll,
           greatest(longest_interval, first_poll - prev) AS longest,
           CASE WHEN first_poll - prev > make_interval(secs => $1::int)
                THEN gaps || jsonb_build_object('start', prev, 'end', first_poll)
                ELSE gaps END AS gaps
    FROM joined
), calendar AS (
    SELECT (now() AT TIME ZONE 'UTC')::date - n AS day FROM generate_series(0, 29) n
), daily AS (
    SELECT day, coalesce(poll_count, 0) AS checks, coalesce(update_count, 0) AS updates,
           coalesce(jsonb_array_length(gaps), 0) AS gaps, extract(epoch FROM longest) AS "longestSeconds"
    FROM calendar LEFT JOIN days USING (day)
), recent AS (
    SELECT g.*, extract(epoch FROM g."end" - g."start") AS seconds
    FROM days CROSS JOIN LATERAL jsonb_to_recordset(gaps) g("start" timestamptz, "end" timestamptz)
    ORDER BY g."start" DESC LIMIT 10
), recoveries AS (
    SELECT gap_start AS "start", gap_end AS "end", recovered_count AS "restored",
           largest_gap_us / 1000000.0 AS "longestSeconds", coalesce(severity, 'pending') AS outcome
    FROM datafeed_recoveries ORDER BY gap_start DESC LIMIT 10
)
SELECT jsonb_build_object(
    'asOf', now(), 'firstPoll', min(first_poll), 'lastPoll', max(last_poll),
    'checks', coalesce(sum(poll_count), 0), 'updates', coalesce(sum(update_count), 0),
    'controllerSessions', (SELECT count(*) FROM controller_sessions),
    'callsignSessions', (SELECT count(*) FROM callsign_sessions),
    'positionSessions', (SELECT count(*) FROM position_sessions),
    'gapSeconds', $1::int, 'gapCount', coalesce(sum(jsonb_array_length(gaps)), 0),
    'longestSeconds', extract(epoch FROM max(longest)),
    'restored', (SELECT coalesce(sum(recovered_count), 0) FROM datafeed_recoveries),
    'days', (SELECT jsonb_agg(d ORDER BY day) FROM daily d),
    'recentGaps', coalesce((SELECT jsonb_agg(g ORDER BY g."start" DESC) FROM recent g), '[]'),
    'recoveries', coalesce((SELECT jsonb_agg(r ORDER BY r."start" DESC) FROM recoveries r), '[]')
) FROM days
