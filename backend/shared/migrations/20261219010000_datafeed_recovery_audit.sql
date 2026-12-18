-- The primary now automatically accepts confirmed gaps. Retire the manual
-- override that bypassed downloading an entire window.
ALTER TABLE datafeed_ingestion DROP COLUMN accept_gap_until;

-- One durable record per pair of consecutive production polls. Retrying an
-- unfinished window increments attempts without multiplying incident counts.
CREATE TABLE datafeed_recoveries (
    id uuid PRIMARY KEY,
    gap_start timestamptz NOT NULL,
    gap_end timestamptz NOT NULL CHECK (gap_end > gap_start),
    UNIQUE (gap_start, gap_end),
    detected_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    last_attempt_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    attempts integer NOT NULL DEFAULT 1,
    trigger_seconds bigint NOT NULL,
    critical_seconds bigint NOT NULL,
    published_at timestamptz,
    backup_through timestamptz CHECK (backup_through >= gap_end),
    severity text CHECK (severity IN ('ok', 'warning', 'critical')),
    largest_gap_us bigint,
    remaining_gaps jsonb,
    recovered_poll_ids uuid[],
    recovered_count integer GENERATED ALWAYS AS (cardinality(recovered_poll_ids)) STORED,
    webhook_attempt_at timestamptz,
    webhook_sent_at timestamptz,
    CHECK ((published_at IS NULL AND severity IS NULL) OR
           (published_at IS NOT NULL AND severity IS NOT NULL AND backup_through IS NOT NULL
            AND largest_gap_us IS NOT NULL AND remaining_gaps IS NOT NULL AND recovered_poll_ids IS NOT NULL))
);
CREATE INDEX datafeed_recoveries_pending_alerts ON datafeed_recoveries(published_at)
    WHERE severity = 'critical' AND webhook_sent_at IS NULL;
