-- Read-only preflight and postflight for the standalone tasks ACL migration.
BEGIN READ ONLY;
SET LOCAL search_path = pg_catalog;
SET LOCAL statement_timeout = '10s';

WITH client AS (
    SELECT oid, rolname FROM pg_roles WHERE rolname IN ('anon', 'authenticated')
), reachable AS (
    SELECT c.rolname AS client, c.oid AS client_oid, r.oid AS role_oid, r.rolname AS role,
           pg_has_role(c.oid, r.oid, 'USAGE') AS inherited,
           pg_has_role(c.oid, r.oid, 'SET') AS can_set_role
    FROM client c CROSS JOIN pg_roles r
    WHERE c.oid = r.oid OR pg_has_role(c.oid, r.oid, 'MEMBER')
), target AS (
    SELECT oid, relowner, relacl FROM pg_class WHERE oid = 'public.tasks'::regclass
), acl AS (
    SELECT NULL::name AS column_name, a.*
    FROM target t CROSS JOIN LATERAL aclexplode(coalesce(t.relacl, acldefault('r', t.relowner))) a
    UNION ALL
    SELECT col.attname, a.*
    FROM target t JOIN pg_attribute col ON col.attrelid = t.oid
    CROSS JOIN LATERAL aclexplode(col.attacl) a
    WHERE col.attnum > 0 AND NOT col.attisdropped
), grants AS (
    SELECT r.client, r.role::text AS grantee, r.inherited, r.can_set_role, a.column_name,
           pg_get_userbyid(a.grantor) AS grantor, a.privilege_type, a.is_grantable
    FROM acl a JOIN reachable r ON r.role_oid = a.grantee
    UNION ALL
    SELECT c.rolname, 'PUBLIC', true, false, a.column_name,
           pg_get_userbyid(a.grantor), a.privilege_type, a.is_grantable
    FROM acl a CROSS JOIN client c WHERE a.grantee = 0
), effective AS (
    SELECT r.client, r.role, r.inherited, r.can_set_role,
           ARRAY(SELECT priv FROM unnest(ARRAY['SELECT','INSERT','UPDATE','DELETE',
                         'TRUNCATE','REFERENCES','TRIGGER','MAINTAIN']) priv
                 WHERE has_table_privilege(r.role_oid, t.oid, priv)) AS table_privileges,
           ARRAY(SELECT priv FROM unnest(ARRAY['SELECT','INSERT','UPDATE','REFERENCES']) priv
                 WHERE has_any_column_privilege(r.role_oid, t.oid, priv)) AS column_privileges
    FROM reachable r CROSS JOIN target t
), membership AS (
    SELECT r.client, r.role AS member, pg_get_userbyid(m.roleid) AS granted_role,
           pg_get_userbyid(m.grantor) AS grantor, m.inherit_option, m.set_option, m.admin_option
    FROM reachable r JOIN pg_auth_members m ON m.member = r.role_oid
)
SELECT jsonb_build_object(
    'table_owner', (SELECT pg_get_userbyid(relowner) FROM target),
    'grants', coalesce((SELECT jsonb_agg(g ORDER BY client, grantee, column_name, privilege_type) FROM grants g), '[]'::jsonb),
    'role_membership', coalesce((SELECT jsonb_agg(m ORDER BY client, member, granted_role) FROM membership m), '[]'::jsonb),
    'effective_privileges', coalesce((SELECT jsonb_agg(e ORDER BY client, role) FROM effective e), '[]'::jsonb)
) AS tasks_privilege_sources;
COMMIT;
