-- Read-only checks for the audited source state, before any FLOW-39 migration.
DO $$
BEGIN
    IF to_regnamespace('flowstate_sync') IS NOT NULL
       OR to_regprocedure('public.flowstate_sync_push_v1(jsonb)') IS NOT NULL
       OR to_regprocedure('public.flowstate_sync_pull_v1(integer,bigint,integer)') IS NOT NULL
       OR to_regprocedure('auth.uid()') IS NULL
       OR (SELECT count(*) FROM pg_roles WHERE rolname IN ('anon', 'authenticated')
            AND NOT rolbypassrls AND NOT rolsuper) <> 2
       OR EXISTS (
           SELECT FROM pg_trigger
           WHERE tgrelid IN ('public.tasks'::regclass, 'public.study_preferences'::regclass)
             AND tgname IN ('flowstate_sync_before_write', 'flowstate_sync_record')
       )
       OR NOT EXISTS (
           SELECT FROM pg_trigger WHERE tgrelid = 'public.study_preferences'::regclass
             AND tgname = 'study_preferences_updated_at' AND tgenabled IN ('O', 'A')
             AND (tgtype & 19) = 19 AND tgfoid = to_regprocedure('public.flowstate_study_preferences_updated_at()')
       )
       OR (SELECT count(*) FROM pg_class WHERE oid IN ('public.tasks'::regclass,
          'public.study_preferences'::regclass) AND relrowsecurity
          AND pg_get_userbyid(relowner) = 'postgres') <> 2
       OR (SELECT count(*) FROM pg_constraint WHERE contype = 'f' AND convalidated
           AND confrelid = 'auth.users'::regclass AND confdeltype = 'c'
           AND conrelid IN ('public.tasks'::regclass, 'public.study_preferences'::regclass)) <> 2 THEN
        RAISE EXCEPTION 'Restored schema, owners, RLS, trigger or foreign keys differ from the audited structure';
    END IF;

    IF EXISTS (
        SELECT FROM (VALUES
            ('tasks', 'SELECT'), ('tasks', 'INSERT'), ('tasks', 'UPDATE'), ('tasks', 'DELETE'),
            ('study_preferences', 'SELECT'), ('study_preferences', 'INSERT'), ('study_preferences', 'UPDATE')
        ) AS expected(relation, operation)
        WHERE NOT EXISTS (
            SELECT FROM pg_policies
            WHERE schemaname = 'public' AND tablename = expected.relation
              AND cmd IN (expected.operation, 'ALL') AND 'authenticated'::name = ANY(roles)
        )
        OR NOT has_table_privilege('authenticated', 'public.' || expected.relation, expected.operation)
    ) OR EXISTS (
        SELECT FROM (VALUES ('anon'), ('authenticated')) AS client(role)
        CROSS JOIN (VALUES ('SELECT'), ('INSERT'), ('UPDATE'), ('DELETE'), ('TRUNCATE')) AS required(privilege)
        WHERE NOT has_table_privilege(client.role, 'public.tasks', required.privilege)
    ) THEN
        RAISE EXCEPTION 'Source ACL or RLS policies differ from the audited pre-migration state';
    END IF;
END;
$$;
