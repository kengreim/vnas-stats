-- Validation approves a snapshot at its actual cutoff, including a partial year.
-- Identify the original unnamed check by its validated_at column. Leave the
-- reporting-window checks and the publication's validation FK intact.
DO $$
DECLARE
    full_year_check name;
BEGIN
    SELECT c.conname INTO STRICT full_year_check
    FROM pg_constraint c
    JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = ANY(c.conkey)
    WHERE c.conrelid = 'unwrapped.reports'::regclass AND c.contype = 'c'
      AND a.attname = 'validated_at';
    EXECUTE format('ALTER TABLE unwrapped.reports DROP CONSTRAINT %I', full_year_check);
END
$$;
