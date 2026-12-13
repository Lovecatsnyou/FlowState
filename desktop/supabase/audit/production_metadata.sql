-- Run in Supabase SQL Editor as the owner. Review expressions before sharing.
BEGIN READ ONLY;
SET LOCAL statement_timeout = '10s';
SET LOCAL lock_timeout = '2s';

WITH wanted_tables(table_name) AS (
    VALUES ('tasks'), ('study_preferences')
), relations AS (
    SELECT c.oid, c.relname, c.relkind, c.relowner, c.relrowsecurity, c.relforcerowsecurity
    FROM wanted_tables w
    JOIN pg_catalog.pg_class c ON c.relname = w.table_name
    JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace AND n.nspname = 'public'
), client_roles AS (
    SELECT oid, rolname, rolbypassrls FROM pg_catalog.pg_roles
    WHERE rolname IN ('anon', 'authenticated')
), columns AS (
    SELECT r.relname AS table_name, a.attnum, a.attname AS name,
           pg_catalog.format_type(a.atttypid, a.atttypmod) AS type, a.attnotnull AS not_null,
           a.attidentity AS identity_kind, a.attgenerated AS generation_kind,
           pg_catalog.pg_get_expr(d.adbin, d.adrelid) AS default_or_generation_expression
    FROM relations r JOIN pg_catalog.pg_attribute a ON a.attrelid = r.oid
    LEFT JOIN pg_catalog.pg_attrdef d ON d.adrelid = r.oid AND d.adnum = a.attnum
    WHERE a.attnum > 0 AND NOT a.attisdropped
), constraints AS (
    SELECT c.conrelid::regclass::text AS relation, c.conname AS name,
           c.contype AS type, c.convalidated AS validated,
           c.condeferrable AS deferrable,
           CASE WHEN c.contype = 'f' THEN c.confrelid::regclass::text END AS referenced_relation,
           CASE c.confdeltype WHEN 'a' THEN 'NO ACTION' WHEN 'r' THEN 'RESTRICT'
               WHEN 'c' THEN 'CASCADE' WHEN 'n' THEN 'SET NULL' WHEN 'd' THEN 'SET DEFAULT' END AS on_delete,
           pg_catalog.pg_get_constraintdef(c.oid) AS definition
    FROM pg_catalog.pg_constraint c
    WHERE c.conrelid IN (SELECT oid FROM relations) OR c.confrelid IN (SELECT oid FROM relations)
), indexes AS (
    SELECT r.relname AS table_name, i.indexrelid::regclass::text AS index_name,
           i.indisunique AS unique_index, i.indisvalid AS valid,
           pg_catalog.pg_get_indexdef(i.indexrelid) AS definition
    FROM relations r JOIN pg_catalog.pg_index i ON i.indrelid = r.oid
), triggers AS (
    SELECT r.relname AS table_name, t.tgname AS name, t.tgenabled AS enabled,
           t.tgfoid::regprocedure::text AS function_signature,
           CASE WHEN (t.tgtype & 2) <> 0 THEN 'BEFORE'
                WHEN (t.tgtype & 64) <> 0 THEN 'INSTEAD OF' ELSE 'AFTER' END AS timing,
           CASE WHEN (t.tgtype & 1) <> 0 THEN 'ROW' ELSE 'STATEMENT' END AS level,
           array_remove(ARRAY[
               CASE WHEN (t.tgtype & 4) <> 0 THEN 'INSERT' END,
               CASE WHEN (t.tgtype & 8) <> 0 THEN 'DELETE' END,
               CASE WHEN (t.tgtype & 16) <> 0 THEN 'UPDATE' END,
               CASE WHEN (t.tgtype & 32) <> 0 THEN 'TRUNCATE' END], NULL) AS events,
           t.tgqual IS NOT NULL AS has_when, t.tgnargs AS argument_count
    FROM relations r JOIN pg_catalog.pg_trigger t ON t.tgrelid = r.oid
    WHERE NOT t.tgisinternal
), table_access AS (
    SELECT r.relname AS table_name, cr.rolname AS role,
           pg_catalog.has_schema_privilege(cr.oid, 'public', 'USAGE') AS public_usage,
           pg_catalog.has_table_privilege(cr.oid, r.oid, 'SELECT') AS can_select,
           pg_catalog.has_table_privilege(cr.oid, r.oid, 'INSERT') AS can_insert,
           pg_catalog.has_table_privilege(cr.oid, r.oid, 'UPDATE') AS can_update,
           pg_catalog.has_table_privilege(cr.oid, r.oid, 'DELETE') AS can_delete,
           pg_catalog.has_table_privilege(cr.oid, r.oid, 'TRUNCATE') AS can_truncate
    FROM relations r CROSS JOIN client_roles cr
), column_access AS (
    SELECT r.relname AS table_name, a.name AS column_name, cr.rolname AS role,
           pg_catalog.has_column_privilege(cr.oid, r.oid, a.attnum, 'SELECT') AS can_select,
           pg_catalog.has_column_privilege(cr.oid, r.oid, a.attnum, 'INSERT') AS can_insert,
           pg_catalog.has_column_privilege(cr.oid, r.oid, a.attnum, 'UPDATE') AS can_update,
           pg_catalog.has_column_privilege(cr.oid, r.oid, a.attnum, 'REFERENCES') AS can_reference
    FROM relations r JOIN columns a ON a.table_name = r.relname CROSS JOIN client_roles cr
), routines AS (
    SELECT p.oid::regprocedure::text AS signature, n.nspname AS schema_name,
           pg_catalog.pg_get_userbyid(p.proowner) AS owner, p.prosecdef AS security_definer,
           p.provolatile AS volatility,
           (SELECT substring(setting FROM 13) FROM unnest(p.proconfig) setting
            WHERE setting LIKE 'search_path=%') AS search_path,
           ARRAY(SELECT cr.rolname FROM client_roles cr
                 WHERE pg_catalog.has_function_privilege(cr.oid, p.oid, 'EXECUTE')) AS client_execute,
           EXISTS (SELECT FROM pg_catalog.aclexplode(coalesce(p.proacl, acldefault('f', p.proowner))) acl
                   WHERE acl.grantee = 0 AND acl.privilege_type = 'EXECUTE') AS public_execute
    FROM pg_catalog.pg_proc p
    JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
    WHERE (n.nspname = 'public' AND p.prokind = 'f')
       OR n.nspname = 'flowstate_sync'
       OR p.oid = pg_catalog.to_regprocedure('auth.uid()')
       OR p.oid IN (SELECT t.tgfoid FROM pg_catalog.pg_trigger t
                    JOIN relations r ON r.oid = t.tgrelid WHERE NOT t.tgisinternal)
), private_access AS (
    SELECT n.nspname AS schema_name, cr.rolname AS role,
           pg_catalog.has_schema_privilege(cr.oid, n.oid, 'USAGE') AS can_use,
           ARRAY(SELECT c.relname FROM pg_catalog.pg_class c
                 WHERE c.relnamespace = n.oid AND c.relkind IN ('r', 'p', 'v', 'm', 'f')
                   AND pg_catalog.has_any_column_privilege(cr.oid, c.oid, 'SELECT')) AS readable_relations
    FROM pg_catalog.pg_namespace n CROSS JOIN client_roles cr WHERE n.nspname = 'flowstate_sync'
)
SELECT jsonb_build_object(
    'server_version', current_setting('server_version'),
    'relations', (SELECT jsonb_agg(jsonb_build_object('name', w.table_name, 'exists', r.oid IS NOT NULL,
        'kind', r.relkind, 'owner', pg_catalog.pg_get_userbyid(r.relowner),
        'rls', r.relrowsecurity, 'force_rls', r.relforcerowsecurity)
        ORDER BY w.table_name) FROM wanted_tables w LEFT JOIN relations r ON r.relname = w.table_name),
    'roles', COALESCE((SELECT jsonb_agg(cr ORDER BY cr.rolname) FROM client_roles cr), '[]'::jsonb),
    'columns', COALESCE((SELECT jsonb_agg(c ORDER BY c.table_name, c.attnum) FROM columns c), '[]'::jsonb),
    'constraints', COALESCE((SELECT jsonb_agg(c ORDER BY c.relation, c.name) FROM constraints c), '[]'::jsonb),
    'indexes', COALESCE((SELECT jsonb_agg(i ORDER BY i.table_name, i.index_name) FROM indexes i), '[]'::jsonb),
    'triggers', COALESCE((SELECT jsonb_agg(t ORDER BY t.table_name, t.name) FROM triggers t), '[]'::jsonb),
    'policies', COALESCE((SELECT jsonb_agg(p ORDER BY p.tablename, p.policyname) FROM pg_catalog.pg_policies p
        JOIN wanted_tables w ON w.table_name = p.tablename WHERE p.schemaname = 'public'), '[]'::jsonb),
    'table_privileges', COALESCE((SELECT jsonb_agg(a ORDER BY a.table_name, a.role) FROM table_access a), '[]'::jsonb),
    'column_privileges', COALESCE((SELECT jsonb_agg(a ORDER BY a.table_name, a.column_name, a.role) FROM column_access a), '[]'::jsonb),
    'rpc_and_trigger_functions', COALESCE((SELECT jsonb_agg(r ORDER BY r.schema_name, r.signature) FROM routines r), '[]'::jsonb),
    'private_schema_exists', pg_catalog.to_regnamespace('flowstate_sync') IS NOT NULL,
    'private_schema_access', COALESCE((SELECT jsonb_agg(a ORDER BY a.role) FROM private_access a), '[]'::jsonb)
) AS flowstate_metadata;
COMMIT;
