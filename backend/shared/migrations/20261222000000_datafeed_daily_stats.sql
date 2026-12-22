-- Build against processed history only. The fetcher keeps writing datafeed_queue.
CREATE INDEX idx_datafeed_payloads_created_at ON datafeed_payloads (created_at);
CREATE INDEX idx_datafeed_messages_enqueued_at ON datafeed_messages (enqueued_at);

-- A NULL computed_at marks an unfinished or invalidated day. The worker
-- locks one day at a time, independently of the ingestion fence.
CREATE TABLE datafeed_daily_stats (
    day date PRIMARY KEY,
    poll_count bigint,
    update_count bigint,
    first_poll timestamptz,
    last_poll timestamptz,
    longest_interval interval,
    gaps jsonb,
    gap_seconds integer,
    computed_at timestamptz,
    CHECK (computed_at IS NULL OR
           (poll_count IS NOT NULL AND update_count IS NOT NULL AND
            gaps IS NOT NULL AND gap_seconds IS NOT NULL))
);

-- History is append-only. Serialize late inserts against a refresh of the
-- same day, including a transaction committing across UTC midnight. A
-- repeated poll can change the gaps even if its payload already exists.
CREATE FUNCTION invalidate_datafeed_day() RETURNS trigger LANGUAGE plpgsql AS $$
DECLARE
    capture timestamptz;
BEGIN
    IF TG_TABLE_NAME = 'datafeed_messages' THEN
        capture := NEW.enqueued_at;
    ELSE
        capture := NEW.created_at;
    END IF;
    INSERT INTO datafeed_daily_stats (day) VALUES ((capture AT TIME ZONE 'UTC')::date)
    ON CONFLICT (day) DO UPDATE SET computed_at = NULL
    WHERE datafeed_daily_stats.computed_at IS NOT NULL;
    RETURN NULL;
END;
$$;

CREATE TRIGGER invalidate_poll_day AFTER INSERT ON datafeed_messages
    FOR EACH ROW EXECUTE FUNCTION invalidate_datafeed_day();
CREATE TRIGGER invalidate_update_day AFTER INSERT ON datafeed_payloads
    FOR EACH ROW EXECUTE FUNCTION invalidate_datafeed_day();

-- Indexed bounds make the calendar independent of backfill progress.
-- Generate UTC midnights without using the connection's local time zone.
CREATE VIEW datafeed_stat_dates WITH (security_invoker = true) AS
SELECT d::date AS day FROM generate_series(
    date_trunc('day', least((SELECT min(enqueued_at) FROM datafeed_messages),
                            (SELECT min(created_at) FROM datafeed_payloads)) AT TIME ZONE 'UTC'),
    greatest((SELECT max(enqueued_at) FROM datafeed_messages),
             (SELECT max(created_at) FROM datafeed_payloads)) AT TIME ZONE 'UTC',
    interval '1 day'
) AS dates(d);

-- The worker and the API use exactly the same half-open UTC window.
-- Only internal intervals are stored. The API joins consecutive nonempty
-- days so a late poll cannot leave a stale gap on a subsequent day.
CREATE FUNCTION datafeed_summarize_day(p_day date, p_gap_seconds integer)
RETURNS TABLE (poll_count bigint, update_count bigint, first_poll timestamptz,
               last_poll timestamptz, longest_interval interval, gaps jsonb)
LANGUAGE sql STABLE ROWS 1 SET timezone = 'UTC' AS $$
    SELECT count(*),
           (SELECT count(*) FROM datafeed_payloads
             WHERE created_at >= (p_day::timestamp AT TIME ZONE 'UTC')
               AND created_at < ((p_day + 1)::timestamp AT TIME ZONE 'UTC')),
           min(t), max(t), max(t - prev),
           coalesce(jsonb_agg(jsonb_build_object('start', prev, 'end', t))
               FILTER (WHERE t - prev > make_interval(secs => p_gap_seconds)), '[]')
    FROM (
        SELECT enqueued_at AS t, lag(enqueued_at) OVER (ORDER BY enqueued_at) AS prev
        FROM datafeed_messages
        WHERE enqueued_at >= (p_day::timestamp AT TIME ZONE 'UTC')
          AND enqueued_at < ((p_day + 1)::timestamp AT TIME ZONE 'UTC')
    ) polls
$$;
