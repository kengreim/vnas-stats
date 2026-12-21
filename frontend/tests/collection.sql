-- Yesterday at noon UTC. Polls 3..6 backfill a 75s primary outage.
-- The 65s interval is exactly at the threshold. Only the 90s interval is a gap.
BEGIN;
SET LOCAL TIME ZONE 'UTC';
CREATE TEMP TABLE polls ON COMMIT DROP AS
SELECT n, uuidv7() AS queue_id, CURRENT_DATE - interval '12 hours' + n * interval '1 second' AS t
FROM unnest(ARRAY[0,65,80,95,110,125,140,230]) AS n;

INSERT INTO datafeed_payloads (id,updated_at,payload_compressed,original_size_bytes,created_at)
SELECT uuidv7(), t - interval '2 hours', '', 0, t FROM polls WHERE n IN (0,140);
INSERT INTO datafeed_messages (id,queue_id,payload_id,enqueued_at,processed_at)
SELECT uuidv7(),queue_id,id,t,now() FROM polls JOIN datafeed_payloads
ON (n < 140) = (created_at = CURRENT_DATE - interval '12 hours') ORDER BY n DESC;

INSERT INTO datafeed_recoveries (id,gap_start,gap_end,trigger_seconds,critical_seconds,
    published_at,backup_through,severity,largest_gap_us,remaining_gaps,recovered_poll_ids)
SELECT uuidv7(), min(t), max(t), 65, 360, now(), max(t), 'ok', 15000000, '[]',
       array_agg(queue_id ORDER BY t) FILTER (WHERE n BETWEEN 80 AND 125)
FROM polls WHERE n BETWEEN 65 AND 140;
UPDATE datafeed_ingestion SET enabled = true, ready = true, last_poll = (SELECT max(t) FROM polls);
COMMIT;

-- A global limit would hide both TRACON and Center. The closed Center
-- session overlaps February but ends exactly at the UTC March boundary.
INSERT INTO callsign_sessions(id, prefix, suffix, start_time, end_time, is_active)
SELECT uuidv7(), 'T' || n, 'TWR', '2024-01-01 00:00Z', '2024-01-02 00:00Z', false
FROM generate_series(1, 155) n;

INSERT INTO callsign_sessions(id, prefix, suffix, start_time, end_time, is_active)
SELECT uuidv7(), 'A' || n, CASE WHEN n%2=0 THEN 'APP' ELSE 'DEP' END,
       '2024-01-01 00:00Z', '2024-01-01 01:00Z', false
FROM generate_series(1, 30) n;

INSERT INTO callsign_sessions(id, prefix, suffix, start_time, end_time, is_active) VALUES
(uuidv7(), 'OAK', 'CTR', '2024-01-31 23:30Z', '2024-03-01 00:00Z', false),
(uuidv7(), 'SJU', 'APP', '2024-03-01 00:00Z', '2024-03-01 01:00Z', false),
(uuidv7(), 'XYZ', 'DEL', '2024-04-01 00:00Z', '2024-04-01 01:00Z', false);
