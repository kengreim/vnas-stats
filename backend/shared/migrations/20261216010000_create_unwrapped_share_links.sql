-- A link follows the publication for one year through corrections and rollbacks.
CREATE TABLE unwrapped.share_links (
    id uuid PRIMARY KEY DEFAULT uuidv7(),
    cid integer NOT NULL,
    year integer NOT NULL CHECK (year BETWEEN 2026 AND 9998),
    token_hash bytea NOT NULL UNIQUE CHECK (octet_length(token_hash) = 32),
    visibility_settings jsonb NOT NULL CHECK (
        jsonb_typeof(visibility_settings) = 'array' AND jsonb_array_length(visibility_settings) > 0
    ),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    expires_at timestamptz,
    revoked_at timestamptz
);

CREATE UNIQUE INDEX share_links_one_live_per_controller_year
    ON unwrapped.share_links (cid, year) WHERE revoked_at IS NULL;
