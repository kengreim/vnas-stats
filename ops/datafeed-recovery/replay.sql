-- The caller has already loaded the archive into incoming inside BEGIN.
-- Let production continue enqueueing during COPY. Fence consumers for the merge.
LOCK TABLE public.datafeed_queue IN EXCLUSIVE MODE;
CREATE TEMP TABLE limits AS SELECT
    (:'checkpoint'::jsonb->>'last_poll')::timestamptz AS lo,
    (:'checkpoint'::jsonb->>'last_version')::timestamptz AS last_version,
    :'first_poll'::timestamptz AS hi,
    :'gap'::int AS gap_limit,
    :'checkpoint'::jsonb = (SELECT * FROM current_checkpoint) AS unchanged;

DO $$
DECLARE b limits;
BEGIN
    SELECT * INTO STRICT b FROM limits;
    IF NOT b.unchanged THEN
        RAISE EXCEPTION 'Processed history changed since hold. Do not replay.';
    END IF;
    IF b.lo >= b.hi OR NOT EXISTS (SELECT FROM public.datafeed_queue WHERE created_at=b.hi)
       OR NOT EXISTS (SELECT FROM incoming WHERE created_at < b.lo)
       OR NOT EXISTS (SELECT FROM incoming WHERE created_at > b.hi) THEN
        RAISE EXCEPTION 'Missing overlap at one or both boundaries';
    END IF;
    IF EXISTS (SELECT FROM incoming WHERE payload->>'updatedAt' IS NULL
               OR abs(extract(epoch FROM (payload->>'updatedAt')::timestamptz - updated_at)) > 0.000001
               OR jsonb_typeof(payload->'controllers') IS DISTINCT FROM 'array') THEN
        RAISE EXCEPTION 'Unexpected feed format or version';
    END IF;
    IF EXISTS (SELECT FROM incoming i JOIN public.datafeed_queue q USING(id)
               WHERE (q.created_at,q.updated_at,q.payload) IS DISTINCT FROM (i.created_at,i.updated_at,i.payload))
       OR EXISTS (SELECT FROM public.datafeed_queue q WHERE created_at < b.hi
                  AND NOT EXISTS (SELECT FROM incoming i WHERE i.id=q.id)) THEN
        RAISE EXCEPTION 'Unexpected row or UUID collision in production queue';
    END IF;
END $$;

-- Count every poll inside the outage, even consecutive identical versions.
-- Also rescue one copy of versions seen only in the overlap after the archived
-- high-water mark. Exclude this archive's own rows when retrying an import.
CREATE TEMP TABLE chosen AS
WITH ranked AS (
    SELECT i.id, i.created_at, i.updated_at,
           row_number() OVER (PARTITION BY updated_at ORDER BY
              (created_at > lo AND created_at < hi) DESC, created_at,id) AS n
    FROM incoming i CROSS JOIN limits
)
SELECT r.id, r.updated_at, r.created_at FROM ranked r CROSS JOIN limits
WHERE (r.created_at > lo AND r.created_at < hi)
   OR EXISTS (SELECT FROM public.datafeed_queue q WHERE q.id=r.id)
   OR (r.n=1 AND r.updated_at > last_version AND NOT EXISTS (
       SELECT FROM public.datafeed_queue q WHERE q.updated_at=r.updated_at
       AND NOT EXISTS (SELECT FROM incoming i WHERE i.id=q.id)
   ));

CREATE TEMP TABLE coverage AS
WITH polls AS (
    SELECT lo AS t FROM limits UNION ALL SELECT hi FROM limits
    UNION ALL SELECT created_at FROM chosen,limits WHERE created_at BETWEEN lo AND hi
), gaps AS (SELECT t-lag(t) OVER (ORDER BY t) AS duration FROM polls)
SELECT max(extract(epoch FROM duration)) AS seconds FROM gaps;

DO $$
DECLARE worst numeric;
BEGIN
    SELECT seconds INTO worst FROM coverage;
    IF worst > (SELECT gap_limit FROM limits) THEN
        RAISE EXCEPTION 'Largest gap is % seconds. Check capture and both clocks.', worst;
    END IF;
    IF EXISTS (SELECT FROM chosen JOIN public.datafeed_messages ON queue_id=chosen.id) THEN
        RAISE EXCEPTION 'An archive UUID was already processed';
    END IF;
    IF EXISTS (SELECT FROM chosen c CROSS JOIN limits WHERE c.updated_at < last_version
               AND NOT EXISTS (SELECT FROM public.datafeed_payloads p WHERE p.updated_at=c.updated_at)) THEN
        RAISE EXCEPTION 'Unseen version predates processed history';
    END IF;
    IF EXISTS (
        SELECT FROM (
            SELECT updated_at,payload FROM incoming
            UNION ALL SELECT updated_at,payload FROM public.datafeed_queue
        ) v GROUP BY updated_at HAVING count(DISTINCT payload)>1
    ) THEN
        RAISE EXCEPTION 'Conflicting payloads for the same feed timestamp';
    END IF;
END $$;

-- Record the exact expected message history before enabling the processor.
CREATE TEMP TABLE result AS
SELECT coalesce(jsonb_agg(to_jsonb(c) ORDER BY c.created_at,c.id),'[]') AS manifest,
       count(DISTINCT c.updated_at) AS versions,
       count(*) FILTER (WHERE c.created_at<=lo OR c.created_at>=hi) AS overlap_versions
FROM chosen c CROSS JOIN limits;
SELECT md5(manifest::text) = :'expected' OR :'expected' = 'review' AS matches FROM result
\gset
\if :matches
WITH added AS (
    INSERT INTO public.datafeed_queue (id,updated_at,payload,created_at)
    SELECT id,updated_at,payload,created_at FROM incoming JOIN chosen USING(id,updated_at,created_at)
    ORDER BY created_at,id ON CONFLICT (id) DO NOTHING RETURNING id
)
SELECT jsonb_build_object('manifest',manifest,'fingerprint',md5(manifest::text),
    'selected',jsonb_array_length(manifest),'versions',versions,'overlap_versions',overlap_versions,
    'max_gap_seconds',(SELECT seconds FROM coverage),'new_rows',(SELECT count(*) FROM added))
FROM result;
\else
DO $$ BEGIN RAISE EXCEPTION 'Selection changed. Review again.'; END $$;
\endif
