CREATE SCHEMA unwrapped;

-- Each batch creates a candidate. Publication is a separate decision per year.
CREATE TABLE unwrapped.reports (
    report_id uuid PRIMARY KEY DEFAULT uuidv7(),
    year integer NOT NULL,
    start_time timestamptz NOT NULL,
    cutoff timestamptz NOT NULL,
    latest_observation timestamptz NOT NULL,
    generated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
    calculation_version text NOT NULL,
    schema_version integer NOT NULL,
    quality jsonb NOT NULL,
    position_artcc_map jsonb NOT NULL,
    validated_at timestamptz,
    UNIQUE (year, report_id, validated_at),
    CHECK (start_time = make_timestamptz(year, 1, 1, 0, 0, 0, 'UTC')),
    CHECK (start_time < cutoff AND cutoff <= latest_observation),
    CHECK (cutoff <= make_timestamptz(year + 1, 1, 1, 0, 0, 0, 'UTC')),
    CHECK (validated_at IS NULL OR cutoff = make_timestamptz(year + 1, 1, 1, 0, 0, 0, 'UTC'))
);

CREATE TABLE unwrapped.publications (
    year integer PRIMARY KEY,
    report_id uuid NOT NULL,
    validated_at timestamptz NOT NULL,
    FOREIGN KEY (year, report_id, validated_at)
        REFERENCES unwrapped.reports (year, report_id, validated_at)
);

CREATE TABLE unwrapped.network_stats (
    report_id uuid PRIMARY KEY REFERENCES unwrapped.reports ON DELETE CASCADE,
    payload jsonb NOT NULL
);

CREATE TABLE unwrapped.controller_stats (
    report_id uuid NOT NULL REFERENCES unwrapped.reports ON DELETE CASCADE,
    cid integer NOT NULL,
    payload jsonb NOT NULL,
    PRIMARY KEY (report_id, cid)
);

CREATE TABLE unwrapped.artcc_stats (
    report_id uuid NOT NULL REFERENCES unwrapped.reports ON DELETE CASCADE,
    artcc_id text NOT NULL,
    name text NOT NULL,
    payload jsonb NOT NULL,
    PRIMARY KEY (report_id, artcc_id)
);

CREATE TABLE unwrapped.controller_artcc_stats (
    report_id uuid NOT NULL,
    cid integer NOT NULL,
    artcc_id text NOT NULL,
    payload jsonb NOT NULL,
    PRIMARY KEY (report_id, cid, artcc_id),
    FOREIGN KEY (report_id, cid) REFERENCES unwrapped.controller_stats ON DELETE CASCADE,
    FOREIGN KEY (report_id, artcc_id) REFERENCES unwrapped.artcc_stats ON DELETE CASCADE
);
