-- Keep out-of-order versions out of the archive used by session replay,
-- but retain the complete JSON and account for every successful poll.
CREATE TABLE datafeed_stale_payloads (
    updated_at timestamptz PRIMARY KEY,
    payload jsonb NOT NULL
);

-- A message points to exactly one archive. The watermark belongs to the poll:
-- another observation of the same stale version can have a later watermark.
ALTER TABLE datafeed_messages
    ALTER COLUMN payload_id DROP NOT NULL,
    ADD COLUMN stale_updated_at timestamptz REFERENCES datafeed_stale_payloads(updated_at),
    ADD COLUMN stale_high_water timestamptz,
    ADD CONSTRAINT datafeed_message_archive CHECK (
        (payload_id IS NOT NULL AND stale_updated_at IS NULL AND stale_high_water IS NULL)
        OR (payload_id IS NULL AND stale_updated_at IS NOT NULL
            AND stale_high_water IS NOT NULL AND stale_updated_at < stale_high_water)
    );

CREATE INDEX idx_datafeed_messages_stale ON datafeed_messages (processed_at DESC)
    WHERE stale_updated_at IS NOT NULL;
