-- Standalone prerequisite for the production pilot. Apply as the table owner.
-- Review audit/tasks_privilege_sources.sql before and after the migration.
BEGIN;
SET LOCAL search_path = pg_catalog;
SET LOCAL lock_timeout = '5s';

REVOKE ALL PRIVILEGES ON TABLE public.tasks FROM PUBLIC, anon, authenticated;

-- Table-level REVOKE does not remove independent column grants.
DO $$
DECLARE
    task_columns text;
BEGIN
    SELECT string_agg(quote_ident(attname), ', ' ORDER BY attnum)
    INTO STRICT task_columns
    FROM pg_attribute
    WHERE attrelid = 'public.tasks'::regclass AND attnum > 0 AND NOT attisdropped;

    EXECUTE format('REVOKE ALL PRIVILEGES (%s) ON TABLE public.tasks FROM PUBLIC, anon, authenticated',
                   task_columns);
END;
$$;

GRANT SELECT, INSERT, UPDATE, DELETE ON TABLE public.tasks TO authenticated;

-- Fail closed for inherited or SET ROLE paths. Shared parent roles and
-- other objects are outside the scope of this migration.
DO $$
DECLARE
    actor record;
BEGIN
    FOR actor IN
        SELECT c.rolname AS client, r.rolname AS role, r.oid
        FROM pg_roles c CROSS JOIN pg_roles r
        WHERE c.rolname IN ('anon', 'authenticated')
          AND (c.oid = r.oid OR pg_has_role(c.oid, r.oid, 'SET'))
    LOOP
        IF has_table_privilege(actor.oid, 'public.tasks',
            'TRUNCATE, REFERENCES, TRIGGER, MAINTAIN, SELECT WITH GRANT OPTION, INSERT WITH GRANT OPTION, UPDATE WITH GRANT OPTION, DELETE WITH GRANT OPTION')
          OR has_any_column_privilege(actor.oid, 'public.tasks',
            'REFERENCES, SELECT WITH GRANT OPTION, INSERT WITH GRANT OPTION, UPDATE WITH GRANT OPTION')
          OR (actor.client = 'anon' AND
            (has_table_privilege(actor.oid, 'public.tasks', 'SELECT, INSERT, UPDATE, DELETE')
              OR has_any_column_privilege(actor.oid, 'public.tasks', 'SELECT, INSERT, UPDATE')))
        THEN
            RAISE EXCEPTION 'Unexpected tasks grant for % via %. Review tasks_privilege_sources.sql.',
                actor.client, actor.role;
        END IF;
    END LOOP;

    IF EXISTS (
        SELECT FROM unnest(ARRAY['SELECT','INSERT','UPDATE','DELETE']) AS required(privilege)
        WHERE NOT has_table_privilege('authenticated', 'public.tasks', required.privilege)
    ) THEN
        RAISE EXCEPTION 'Authenticated tasks CRUD was not preserved';
    END IF;
END;
$$;

NOTIFY pgrst, 'reload schema';
COMMIT;
