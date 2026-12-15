-- Stop new RPC requests while preserving Web writes, sync history, and client queues.
BEGIN;
SET LOCAL lock_timeout = '10s';
REVOKE EXECUTE ON FUNCTION public.flowstate_sync_pull_v1(integer,bigint,integer),
    public.flowstate_sync_push_v1(jsonb) FROM authenticated;
NOTIFY pgrst, 'reload schema';
COMMIT;
