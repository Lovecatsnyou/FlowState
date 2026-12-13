-- Combine with 0001 in a single transaction using prepare_pilot.py for a new deployment.
BEGIN;

CREATE TABLE flowstate_sync.pilot_accounts (
    user_id uuid PRIMARY KEY REFERENCES auth.users(id) ON DELETE CASCADE
);

ALTER TABLE flowstate_sync.pilot_accounts ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON TABLE flowstate_sync.pilot_accounts FROM PUBLIC, anon, authenticated;

CREATE FUNCTION flowstate_sync.require_pilot_account()
RETURNS void LANGUAGE plpgsql STABLE SET search_path = pg_catalog AS $$
BEGIN
    IF NOT EXISTS (SELECT FROM flowstate_sync.pilot_accounts WHERE user_id = auth.uid()) THEN
        RAISE EXCEPTION 'Synchronization is restricted to pilot accounts' USING ERRCODE = '42501';
    END IF;
END;
$$;

ALTER FUNCTION public.flowstate_sync_pull_v1(integer,bigint,integer) SET SCHEMA flowstate_sync;
ALTER FUNCTION public.flowstate_sync_push_v1(jsonb) SET SCHEMA flowstate_sync;

REVOKE ALL ON ALL FUNCTIONS IN SCHEMA flowstate_sync FROM PUBLIC, anon, authenticated;

CREATE FUNCTION public.flowstate_sync_pull_v1(protocol integer, cursor bigint, page_size integer)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    PERFORM flowstate_sync.require_pilot_account();
    RETURN flowstate_sync.flowstate_sync_pull_v1(protocol, cursor, page_size);
END;
$$;

CREATE FUNCTION public.flowstate_sync_push_v1(request jsonb)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    PERFORM flowstate_sync.require_pilot_account();
    RETURN flowstate_sync.flowstate_sync_push_v1(request);
END;
$$;

REVOKE ALL ON FUNCTION public.flowstate_sync_pull_v1(integer,bigint,integer) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION public.flowstate_sync_push_v1(jsonb) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.flowstate_sync_pull_v1(integer,bigint,integer) TO authenticated;
GRANT EXECUTE ON FUNCTION public.flowstate_sync_push_v1(jsonb) TO authenticated;
NOTIFY pgrst, 'reload schema';
COMMIT;
