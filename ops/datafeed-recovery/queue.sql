-- Only the fetcher's destination from 20250325162010_initial_create.sql.
CREATE TABLE public.datafeed_queue (
    id uuid PRIMARY KEY,
    updated_at timestamptz NOT NULL,
    payload jsonb NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);
