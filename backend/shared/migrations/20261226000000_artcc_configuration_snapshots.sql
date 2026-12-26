-- One complete ARTCC document per observed change. Keep the archive independent
-- of mutable directory rows, including when facilities are retired or moved.
CREATE TABLE artcc_configuration_snapshots (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    artcc_id text NOT NULL,
    source_updated_at timestamptz NOT NULL,
    captured_at timestamptz NOT NULL,
    content_hash bytea NOT NULL CHECK (octet_length(content_hash) = 32),
    payload_compressed bytea NOT NULL,
    original_size_bytes integer NOT NULL CHECK (original_size_bytes > 0),
    compression_algo text NOT NULL DEFAULT 'zstd' CHECK (compression_algo = 'zstd')
);

-- Compare against the last observation only. A -> B -> A is three snapshots.
CREATE INDEX idx_artcc_configuration_latest
    ON artcc_configuration_snapshots (artcc_id, captured_at DESC, id DESC)
    INCLUDE (content_hash);
