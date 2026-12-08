-- Runs only on the local copy. No row contents or row fingerprints are returned.
\set QUIET 1
SET statement_timeout = '45s';
SET TIME ZONE 'UTC';

DO $$
BEGIN
    IF to_regnamespace('flowstate_sync') IS NOT NULL
       OR to_regprocedure('public.flowstate_sync_push_v1(jsonb)') IS NOT NULL
       OR to_regprocedure('public.flowstate_sync_pull_v1(integer,bigint,integer)') IS NOT NULL
       OR to_regprocedure('auth.uid()') IS NULL
       OR NOT EXISTS (
           SELECT FROM pg_trigger WHERE tgrelid = 'public.study_preferences'::regclass
             AND tgname = 'study_preferences_updated_at' AND tgenabled IN ('O', 'A')
       )
       OR (SELECT count(*) FROM pg_class WHERE oid IN ('public.tasks'::regclass,
          'public.study_preferences'::regclass) AND relrowsecurity
          AND pg_get_userbyid(relowner) = 'postgres') <> 2
       OR (SELECT count(*) FROM pg_constraint WHERE contype = 'f' AND convalidated
           AND confrelid = 'auth.users'::regclass AND confdeltype = 'c'
           AND conrelid IN ('public.tasks'::regclass, 'public.study_preferences'::regclass)) <> 2 THEN
        RAISE EXCEPTION 'Restored schema, owners, RLS, trigger or foreign keys differ from the audited structure';
    END IF;
END;
$$;

CREATE FUNCTION pg_temp.snapshot() RETURNS jsonb
LANGUAGE sql STABLE SET search_path = pg_catalog AS $$
  SELECT jsonb_build_array(
    (SELECT encode(sha256(convert_to(coalesce(string_agg(to_jsonb(t)::text, E'\n' ORDER BY id), ''), 'UTF8')), 'hex')
     FROM public.tasks t),
    (SELECT encode(sha256(convert_to(coalesce(string_agg(to_jsonb(p)::text, E'\n' ORDER BY user_id), ''), 'UTF8')), 'hex')
     FROM public.study_preferences p),
    (SELECT encode(sha256(convert_to(coalesce(string_agg(to_jsonb(u)::text, E'\n' ORDER BY id), ''), 'UTF8')), 'hex')
     FROM auth.users u));
$$;

CREATE TEMP TABLE flow39_before AS
SELECT pg_temp.snapshot() AS rows,
       (SELECT relacl FROM pg_class WHERE oid = 'public.tasks'::regclass) AS table_acl,
       (SELECT jsonb_agg(attacl ORDER BY attnum) FROM pg_attribute
        WHERE attrelid = 'public.tasks'::regclass AND attnum > 0) AS column_acl;

BEGIN;
-- APPLY ACL
-- APPLY SYNC
-- APPLY PILOT

DO $$
BEGIN
    IF pg_temp.snapshot() IS DISTINCT FROM (SELECT rows FROM flow39_before)
       OR (SELECT count(*) FROM flowstate_sync.journal)
            <> (SELECT count(*) FROM public.tasks) + (SELECT count(*) FROM public.study_preferences)
       OR EXISTS (SELECT FROM flowstate_sync.journal WHERE snapshot->'incompatible' <> 'false'::jsonb)
       OR EXISTS (SELECT FROM flowstate_sync.pilot_accounts)
       OR has_schema_privilege('authenticated', 'flowstate_sync', 'USAGE')
       OR has_function_privilege('anon', 'public.flowstate_sync_pull_v1(integer,bigint,integer)', 'EXECUTE')
       OR has_function_privilege('anon', 'public.flowstate_sync_push_v1(jsonb)', 'EXECUTE') THEN
        RAISE EXCEPTION 'Backfill, preserved data or closed pilot assertion failed';
    END IF;
END;
$$;

SAVEPOINT synthetic_checks;
DO $$
DECLARE
    a uuid := gen_random_uuid();
    b uuid := gen_random_uuid();
    task_id uuid := gen_random_uuid();
    device uuid := gen_random_uuid();
    op_id uuid := gen_random_uuid();
    push jsonb;
    answer jsonb;
    stamp timestamptz;
    versions bigint;
BEGIN
    INSERT INTO auth.users (id) VALUES (a), (b);
    PERFORM set_config('request.jwt.claim.sub', a::text, true);
    PERFORM set_config('request.jwt.claims', jsonb_build_object('sub', a, 'role', 'authenticated')::text, true);
    SET LOCAL ROLE authenticated;

    INSERT INTO public.tasks (id, user_id, title, subject, deadline, estimated_minutes, priority, status)
    VALUES (task_id, a, 'Synthetic FLOW-39', 'Rehearsal', DATE '2099-12-01', 10, 'Средний', 'pending');
    UPDATE public.tasks t SET estimated_minutes = 11 WHERE t.id = task_id;
    IF NOT EXISTS (SELECT FROM public.tasks t WHERE t.id = task_id AND t.estimated_minutes = 11) THEN
        RAISE EXCEPTION 'Web insert, update or select failed';
    END IF;
    INSERT INTO public.study_preferences (user_id, monday_minutes, updated_at)
    VALUES (a, 180, '2000-01-01T00:00:00Z');
    RESET ROLE;
    SELECT count(*) INTO versions FROM flowstate_sync.journal WHERE user_id = a;
    SET LOCAL ROLE authenticated;
    INSERT INTO public.study_preferences (user_id, monday_minutes) VALUES (a, 180)
    ON CONFLICT (user_id) DO UPDATE SET monday_minutes = excluded.monday_minutes;
    SELECT updated_at INTO stamp FROM public.study_preferences WHERE user_id = a;
    RESET ROLE;
    IF stamp IS NULL OR stamp <= '2000-01-01T00:00:00Z'
       OR versions <> (SELECT count(*) FROM flowstate_sync.journal WHERE user_id = a) THEN
        RAISE EXCEPTION 'Preferences timestamp or no-op journal assertion failed';
    END IF;

    SET LOCAL ROLE authenticated;
    BEGIN
        PERFORM public.flowstate_sync_pull_v1(1, 0, 32);
        RAISE EXCEPTION 'Unlisted account accessed pilot';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    BEGIN
        PERFORM public.flowstate_sync_push_v1('{}'::jsonb);
        RAISE EXCEPTION 'Unlisted account could push';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    RESET ROLE;
    INSERT INTO flowstate_sync.pilot_accounts VALUES (a);

    PERFORM set_config('request.jwt.claim.sub', b::text, true);
    PERFORM set_config('request.jwt.claims', jsonb_build_object('sub', b, 'role', 'authenticated')::text, true);
    SET LOCAL ROLE authenticated;
    IF EXISTS (SELECT FROM public.tasks t WHERE t.id = task_id)
       OR EXISTS (SELECT FROM public.study_preferences WHERE user_id = a) THEN
        RAISE EXCEPTION 'RLS allows seeing another synthetic account';
    END IF;
    UPDATE public.tasks t SET estimated_minutes = 60 WHERE t.id = task_id;
    IF FOUND THEN RAISE EXCEPTION 'RLS allowed changing another synthetic account'; END IF;
    RESET ROLE;

    PERFORM set_config('request.jwt.claim.sub', a::text, true);
    PERFORM set_config('request.jwt.claims', jsonb_build_object('sub', a, 'role', 'authenticated')::text, true);
    SELECT max(version) INTO versions FROM flowstate_sync.journal WHERE user_id = a AND kind = 'preferences';
    push := jsonb_build_object('protocol', 1, 'operationId', op_id, 'deviceId', device,
        'kind', 'preferences', 'entityId', 'weekly', 'baseVersion', versions,
        'data', '{"monday":15,"tuesday":180,"wednesday":180,"thursday":180,"friday":180,"saturday":180,"sunday":180}'::jsonb);
    SET LOCAL ROLE authenticated;
    IF public.flowstate_sync_pull_v1(1, 0, 32)->>'outcome' IS DISTINCT FROM 'ok' THEN
        RAISE EXCEPTION 'Allowlisted pull failed';
    END IF;
    answer := public.flowstate_sync_push_v1(push);
    IF answer->>'outcome' IS DISTINCT FROM 'applied'
       OR public.flowstate_sync_push_v1(push) IS DISTINCT FROM answer
       OR (SELECT monday_minutes FROM public.study_preferences WHERE user_id = a) IS DISTINCT FROM 15 THEN
        RAISE EXCEPTION 'Desktop push, receipt replay or preferences write failed';
    END IF;
    DELETE FROM public.tasks t WHERE t.id = task_id;
    IF NOT FOUND THEN RAISE EXCEPTION 'Web delete failed'; END IF;
    RESET ROLE;
    IF (SELECT count(*) FROM flowstate_sync.receipts WHERE user_id = a AND flowstate_sync.receipts.operation_id = op_id) <> 1
       OR (SELECT count(*) FROM flowstate_sync.journal WHERE user_id = a AND kind = 'preferences') <> 2
       OR NOT EXISTS (SELECT FROM flowstate_sync.journal
           WHERE user_id = a AND entity_id = task_id::text AND snapshot->'data' = 'null'::jsonb) THEN
        RAISE EXCEPTION 'Receipt idempotence, preferences journal or tombstone failed';
    END IF;

    REVOKE EXECUTE ON FUNCTION public.flowstate_sync_pull_v1(integer,bigint,integer),
        public.flowstate_sync_push_v1(jsonb) FROM authenticated;
    SET LOCAL ROLE authenticated;
    BEGIN
        PERFORM public.flowstate_sync_pull_v1(1, 0, 32);
        RAISE EXCEPTION 'Pilot RPC remained active after revoke';
    EXCEPTION WHEN insufficient_privilege THEN NULL;
    END;
    IF NOT EXISTS (SELECT FROM public.study_preferences WHERE user_id = a) THEN
        RAISE EXCEPTION 'Web access failed after pilot revoke';
    END IF;
    RESET ROLE;
END;
$$;
ROLLBACK TO SAVEPOINT synthetic_checks;

DO $$
BEGIN
    IF pg_temp.snapshot() IS DISTINCT FROM (SELECT rows FROM flow39_before) THEN
        RAISE EXCEPTION 'Original rows changed during the rehearsal';
    END IF;
END;
$$;
ROLLBACK;

DO $$
BEGIN
    IF pg_temp.snapshot() IS DISTINCT FROM (SELECT rows FROM flow39_before)
       OR to_regnamespace('flowstate_sync') IS NOT NULL
       OR to_regprocedure('public.flowstate_sync_push_v1(jsonb)') IS NOT NULL
       OR to_regprocedure('public.flowstate_sync_pull_v1(integer,bigint,integer)') IS NOT NULL
       OR (SELECT relacl FROM pg_class WHERE oid = 'public.tasks'::regclass)
            IS DISTINCT FROM (SELECT table_acl FROM flow39_before)
       OR (SELECT jsonb_agg(attacl ORDER BY attnum) FROM pg_attribute
           WHERE attrelid = 'public.tasks'::regclass AND attnum > 0)
            IS DISTINCT FROM (SELECT column_acl FROM flow39_before) THEN
        RAISE EXCEPTION 'Rollback or data preservation check failed';
    END IF;
END;
$$;
SELECT 'FLOW39_SQL_REHEARSAL_OK';
