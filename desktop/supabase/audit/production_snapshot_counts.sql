-- Owner only. Run independently from the local rehearsal in the production SQL Editor.
-- Counts are a point-in-time observation, not an assertion about an earlier backup.
BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;
SET LOCAL search_path = pg_catalog;
SET LOCAL statement_timeout = '10s';
SET LOCAL lock_timeout = '2s';
SET LOCAL TIME ZONE 'UTC';

SELECT jsonb_build_object(
    'observed_at_utc', statement_timestamp(),
    'tasks', (SELECT count(*) FROM public.tasks),
    'study_preferences', (SELECT count(*) FROM public.study_preferences)
) AS flowstate_snapshot_counts;
COMMIT;
