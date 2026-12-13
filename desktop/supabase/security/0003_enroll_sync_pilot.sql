-- First enrollment only. Pass the approved pilot and control UUIDs through psql.
BEGIN;
LOCK TABLE flowstate_sync.pilot_accounts IN SHARE ROW EXCLUSIVE MODE;

WITH enrolled AS (
    INSERT INTO flowstate_sync.pilot_accounts (user_id)
    SELECT :'pilot_user'::uuid
    WHERE :'pilot_user'::uuid <> :'control_user'::uuid
      AND (SELECT count(*) FROM auth.users WHERE id IN (:'pilot_user'::uuid, :'control_user'::uuid)) = 2
      AND NOT EXISTS (SELECT FROM flowstate_sync.pilot_accounts)
      AND has_function_privilege('authenticated', 'public.flowstate_sync_pull_v1(integer,bigint,integer)', 'EXECUTE')
      AND has_function_privilege('authenticated', 'public.flowstate_sync_push_v1(jsonb)', 'EXECUTE')
    RETURNING 1
)
SELECT count(*) = 1 AS flow39_enrolled FROM enrolled \gset
\if :flow39_enrolled
\else
DO $$ BEGIN RAISE EXCEPTION 'Pilot enrollment requires two distinct existing accounts, an empty allow-list, and enabled RPCs'; END $$;
\endif

COMMIT;
