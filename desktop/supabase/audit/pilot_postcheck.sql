-- Check the installed protocol before enrollment. Only aggregate values leave the database.
BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;
SET LOCAL search_path = pg_catalog;
SET LOCAL lock_timeout = '2s';
SET LOCAL statement_timeout = '10s';

DO $$
BEGIN
    IF EXISTS (SELECT FROM flowstate_sync.pilot_accounts)
       OR has_schema_privilege('anon', 'flowstate_sync', 'USAGE')
       OR has_schema_privilege('authenticated', 'flowstate_sync', 'USAGE')
       OR has_function_privilege('anon', 'public.flowstate_sync_pull_v1(integer,bigint,integer)', 'EXECUTE')
       OR has_function_privilege('anon', 'public.flowstate_sync_push_v1(jsonb)', 'EXECUTE')
       OR NOT has_function_privilege('authenticated', 'public.flowstate_sync_pull_v1(integer,bigint,integer)', 'EXECUTE')
       OR NOT has_function_privilege('authenticated', 'public.flowstate_sync_push_v1(jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'Unexpected initial pilot list or RPC privileges';
    END IF;

    IF EXISTS (
        SELECT FROM public.tasks t
        WHERE NOT EXISTS (
            SELECT FROM flowstate_sync.journal j
            WHERE j.user_id = t.user_id AND j.kind = 'task' AND j.entity_id = t.id::text
              AND j.snapshot->'incompatible' = 'false'::jsonb AND j.snapshot->'data' <> 'null'::jsonb
        )
    ) OR EXISTS (
        SELECT FROM public.study_preferences p
        WHERE NOT EXISTS (
            SELECT FROM flowstate_sync.journal j
            WHERE j.user_id = p.user_id AND j.kind = 'preferences' AND j.entity_id = 'weekly'
              AND j.snapshot->'incompatible' = 'false'::jsonb AND j.snapshot->'data' <> 'null'::jsonb
        )
    ) OR EXISTS (SELECT FROM flowstate_sync.journal WHERE snapshot->'incompatible' IS DISTINCT FROM 'false'::jsonb) THEN
        RAISE EXCEPTION 'Current rows are missing compatible Backfill history or an incompatible event was recorded';
    END IF;
END;
$$;

SELECT jsonb_build_object(
    'tasks', (SELECT count(*) FROM public.tasks),
    'study_preferences', (SELECT count(*) FROM public.study_preferences),
    'journal_events', (SELECT count(*) FROM flowstate_sync.journal),
    'pilot_accounts', (SELECT count(*) FROM flowstate_sync.pilot_accounts),
    'journal_bytes', pg_total_relation_size('flowstate_sync.journal'),
    'cursors_bytes', pg_total_relation_size('flowstate_sync.cursors'),
    'receipts_bytes', pg_total_relation_size('flowstate_sync.receipts')
) AS flow39_pilot_postcheck;
COMMIT;
