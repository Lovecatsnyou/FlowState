-- Move the single pilot slot from the current participant to the approved control account.
BEGIN;
LOCK TABLE flowstate_sync.pilot_accounts IN SHARE ROW EXCLUSIVE MODE;

WITH switched AS (
    UPDATE flowstate_sync.pilot_accounts
    SET user_id = :'control_user'::uuid
    WHERE user_id = :'pilot_user'::uuid
      AND :'pilot_user'::uuid <> :'control_user'::uuid
      AND EXISTS (SELECT FROM auth.users WHERE id = :'control_user'::uuid)
      AND (SELECT count(*) FROM flowstate_sync.pilot_accounts) = 1
      AND has_function_privilege('authenticated', 'public.flowstate_sync_pull_v1(integer,bigint,integer)', 'EXECUTE')
      AND has_function_privilege('authenticated', 'public.flowstate_sync_push_v1(jsonb)', 'EXECUTE')
    RETURNING 1
)
SELECT count(*) = 1 AS flow41_switched FROM switched \gset
\if :flow41_switched
\else
DO $$ BEGIN RAISE EXCEPTION 'Pilot switch requires the single expected participant, a distinct existing control account, and enabled RPCs'; END $$;
\endif

COMMIT;
