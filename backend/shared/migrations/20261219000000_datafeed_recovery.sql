-- HA is opt-in. Keep existing installations consuming their queue until armed.
CREATE TABLE datafeed_ingestion (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    enabled boolean NOT NULL DEFAULT false,
    ready boolean NOT NULL DEFAULT false,
    last_poll timestamptz,
    accept_gap_until timestamptz
);
INSERT INTO datafeed_ingestion DEFAULT VALUES;
