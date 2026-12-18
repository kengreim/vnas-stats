-- Operator action after review. See ../unwrapped-production.md for required psql variables.
\set ON_ERROR_STOP on
BEGIN;
SET LOCAL lock_timeout = '5s';
CREATE TEMP TABLE release_request ON COMMIT DROP AS
SELECT :'action'::text AS action, :'year'::integer AS year,
       NULLIF(:'expected', 'none')::uuid AS expected,
       NULLIF(:'target', 'none')::uuid AS target;

-- Serialize publication changes, including the first insert. API reads can continue.
LOCK TABLE unwrapped.publications IN SHARE ROW EXCLUSIVE MODE;
DO $$
DECLARE
    req release_request%ROWTYPE;
    current_id uuid;
    candidate unwrapped.reports%ROWTYPE;
BEGIN
    SELECT * INTO STRICT req FROM release_request;
    SELECT report_id INTO current_id FROM unwrapped.publications WHERE year = req.year;
    IF current_id IS DISTINCT FROM req.expected THEN
        RAISE EXCEPTION 'Publication changed for %. Expected %, found %',
            req.year, req.expected, current_id;
    END IF;
    IF req.action = 'withdraw' AND current_id IS NOT NULL AND req.target IS NULL THEN
        DELETE FROM unwrapped.publications WHERE year = req.year;
        RETURN;
    END IF;
    IF req.action NOT IN ('publish', 'restore') OR req.target IS NULL
       OR req.target = current_id THEN
        RAISE EXCEPTION 'Invalid action or target for %', req.year;
    END IF;

    SELECT * INTO STRICT candidate FROM unwrapped.reports
    WHERE year = req.year AND report_id = req.target FOR UPDATE;
    IF candidate.schema_version <> 3
       OR NOT EXISTS (SELECT FROM unwrapped.network_stats WHERE report_id = req.target)
       OR NOT EXISTS (SELECT FROM unwrapped.artcc_stats WHERE report_id = req.target)
       OR NOT EXISTS (SELECT FROM unwrapped.controller_stats WHERE report_id = req.target)
       OR NOT EXISTS (SELECT FROM unwrapped.controller_artcc_stats WHERE report_id = req.target)
    THEN
        RAISE EXCEPTION 'Report % is incomplete or incompatible', req.target;
    END IF;
    IF req.action = 'publish' THEN
        IF EXISTS (SELECT FROM unwrapped.reports
                   WHERE report_id = current_id AND cutoff > candidate.cutoff) THEN
            RAISE EXCEPTION 'Cannot publish an older cutoff. Use restore for an intentional rollback';
        END IF;
        IF candidate.validated_at IS NOT NULL OR candidate.calculation_version <> '1.6' THEN
            RAISE EXCEPTION 'Publish requires an unvalidated calculation 1.6 report';
        END IF;
        UPDATE unwrapped.reports SET validated_at = clock_timestamp()
        WHERE report_id = req.target RETURNING validated_at INTO candidate.validated_at;
    ELSIF candidate.validated_at IS NULL THEN
        RAISE EXCEPTION 'Restore requires a previously validated report';
    END IF;
    INSERT INTO unwrapped.publications (year, report_id, validated_at)
    VALUES (req.year, req.target, candidate.validated_at)
    ON CONFLICT (year) DO UPDATE
    SET report_id = EXCLUDED.report_id, validated_at = EXCLUDED.validated_at;
END
$$;
SELECT r.year, r.action, r.expected AS previous_report, p.report_id AS current_report
FROM release_request r LEFT JOIN unwrapped.publications p USING (year);
COMMIT;
