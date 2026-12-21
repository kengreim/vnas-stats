-- The HA checkpoint advances with the queue insert. In direct mode the
-- processor consumes oldest first, so use the last processed poll and queue.
WITH latest AS (
    SELECT processed_at, enqueued_at FROM datafeed_messages
    ORDER BY processed_at DESC LIMIT 1
), state AS (
    SELECT enabled AND NOT ready AS reconciling,
           CASE WHEN enabled THEN last_poll
                ELSE greatest((SELECT max(created_at) FROM datafeed_queue),
                              (SELECT enqueued_at FROM latest)) END AS poll,
           (SELECT processed_at FROM latest) AS processed
    FROM datafeed_ingestion WHERE singleton
)
SELECT jsonb_build_object(
    'asOf', now(),
    'lastPoll', poll,
    'lastProcessed', processed,
    'lastUpdate', (SELECT max(updated_at) FROM datafeed_payloads),
    'pending', (SELECT count(*) FROM datafeed_queue),
    'activeSessions', (SELECT count(*) FROM controller_sessions WHERE is_active),
    'state', CASE
        WHEN reconciling THEN 'reconciling'
        WHEN poll IS NULL THEN 'empty'
        WHEN poll < now() - make_interval(secs => $1::int) THEN 'pollDelayed'
        WHEN processed IS NULL OR processed < now() - make_interval(secs => $1::int) THEN 'processingDelayed'
        WHEN (SELECT min(created_at) FROM datafeed_queue) < now() - make_interval(secs => $1::int) THEN 'catchingUp'
        ELSE 'current' END
) FROM state
