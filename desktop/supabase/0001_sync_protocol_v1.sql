-- Prepared for an isolated Supabase database. See desktop/docs/SYNC_TESTING.md.
BEGIN;
SET LOCAL lock_timeout = '10s';
LOCK TABLE public.tasks, public.study_preferences IN SHARE ROW EXCLUSIVE MODE;

CREATE SCHEMA flowstate_sync;
REVOKE ALL ON SCHEMA flowstate_sync FROM PUBLIC, anon, authenticated;

CREATE TABLE flowstate_sync.cursors (
    user_id uuid PRIMARY KEY REFERENCES auth.users(id) ON DELETE CASCADE,
    version bigint NOT NULL CHECK (version > 0)
);

CREATE TABLE flowstate_sync.journal (
    user_id uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
    version bigint NOT NULL,
    kind text NOT NULL CHECK (kind IN ('task', 'preferences')),
    entity_id text NOT NULL,
    snapshot jsonb NOT NULL,
    PRIMARY KEY (user_id, version)
);
CREATE INDEX sync_journal_entity ON flowstate_sync.journal (user_id, kind, entity_id, version DESC);

CREATE TABLE flowstate_sync.receipts (
    user_id uuid NOT NULL REFERENCES auth.users(id) ON DELETE CASCADE,
    operation_id uuid NOT NULL,
    request jsonb NOT NULL,
    result jsonb NOT NULL,
    PRIMARY KEY (user_id, operation_id)
);

ALTER TABLE flowstate_sync.cursors ENABLE ROW LEVEL SECURITY;
ALTER TABLE flowstate_sync.journal ENABLE ROW LEVEL SECURITY;
ALTER TABLE flowstate_sync.receipts ENABLE ROW LEVEL SECURITY;
REVOKE ALL ON ALL TABLES IN SCHEMA flowstate_sync FROM PUBLIC, anon, authenticated;

CREATE FUNCTION flowstate_sync.lock_owner(p_owner uuid)
RETURNS void LANGUAGE sql STRICT SET search_path = pg_catalog AS $$
    SELECT pg_advisory_xact_lock(hashtextextended('flowstate.sync.v1:' || p_owner::text, 0));
$$;

CREATE FUNCTION flowstate_sync.is_uuid(p_value text)
RETURNS boolean LANGUAGE sql IMMUTABLE STRICT SET search_path = pg_catalog AS $$
    SELECT p_value ~ '^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$';
$$;

CREATE FUNCTION flowstate_sync.valid_deadline(p_value text)
RETURNS boolean LANGUAGE plpgsql IMMUTABLE STRICT SET search_path = pg_catalog AS $$
BEGIN
    RETURN p_value ~ '^[0-9]{4}-[0-9]{2}-[0-9]{2}$'
        AND p_value::date BETWEEN DATE '0001-01-01' AND DATE '9999-12-31'
        AND to_char(p_value::date, 'YYYY-MM-DD') = p_value;
EXCEPTION WHEN datetime_field_overflow OR invalid_datetime_format THEN
    RETURN false;
END;
$$;

CREATE FUNCTION flowstate_sync.valid_payload(p_kind text, p_data jsonb)
RETURNS boolean LANGUAGE plpgsql IMMUTABLE STRICT SET search_path = pg_catalog AS $$
DECLARE
    day text;
    days CONSTANT text[] := ARRAY['monday','tuesday','wednesday','thursday','friday','saturday','sunday'];
BEGIN
    IF jsonb_typeof(p_data) <> 'object' OR octet_length(p_data::text) > 16384 THEN
        RETURN false;
    END IF;
    IF p_kind = 'task' THEN
        RETURN coalesce(
            p_data - ARRAY['title','subject','deadline','estimatedMinutes','priority','status'] = '{}'::jsonb
            AND jsonb_typeof(p_data->'title') = 'string'
            AND p_data->>'title' ~ '[^[:space:]]'
            AND octet_length(p_data->>'title') <= 4096
            AND jsonb_typeof(p_data->'subject') = 'string'
            AND p_data->>'subject' ~ '[^[:space:]]'
            AND octet_length(p_data->>'subject') <= 4096
            AND flowstate_sync.valid_deadline(p_data->>'deadline')
            AND jsonb_typeof(p_data->'estimatedMinutes') = 'number'
            AND p_data->>'estimatedMinutes' ~ '^[1-9][0-9]{0,9}$'
            AND (p_data->>'estimatedMinutes')::numeric BETWEEN 1 AND 2147483647
            AND p_data->>'priority' IN ('Низкий', 'Средний', 'Высокий')
            AND p_data->>'status' IN ('pending', 'in_progress', 'completed'), false);
    END IF;
    IF p_kind = 'preferences' AND p_data - days = '{}'::jsonb THEN
        FOREACH day IN ARRAY days LOOP
            IF NOT coalesce(jsonb_typeof(p_data->day) = 'number'
                AND p_data->>day ~ '^[0-9]{1,3}$'
                AND (p_data->>day)::numeric BETWEEN 0 AND 720, false) THEN
                RETURN false;
            END IF;
        END LOOP;
        RETURN true;
    END IF;
    RETURN false;
EXCEPTION WHEN invalid_text_representation OR numeric_value_out_of_range THEN
    RETURN false;
END;
$$;

CREATE FUNCTION flowstate_sync.append_change(
    p_owner uuid, p_kind text, p_entity text, p_row jsonb, p_deleted boolean
) RETURNS void LANGUAGE plpgsql SET search_path = pg_catalog AS $$
DECLARE
    revision bigint;
    payload jsonb;
    created bigint;
    incompatible boolean := false;
BEGIN
    IF p_owner IS NULL THEN
        RETURN;
    END IF;
    -- The RPC and authenticated web writes also take this lock before touching rows.
    PERFORM flowstate_sync.lock_owner(p_owner);
    IF NOT EXISTS (SELECT FROM auth.users WHERE id = p_owner) THEN
        RETURN; -- Auth account deletion cascades through both data and history.
    END IF;

    IF NOT p_deleted AND p_kind = 'task' THEN
        payload := jsonb_build_object(
            'title', p_row->'title', 'subject', p_row->'subject',
            'deadline', p_row->'deadline', 'estimatedMinutes', p_row->'estimated_minutes',
            'priority', p_row->'priority', 'status', p_row->'status');
        IF (p_row->>'created_at')::timestamptz BETWEEN
            TIMESTAMPTZ '0001-01-01 00:00:00+00' AND TIMESTAMPTZ '9999-12-31 23:59:59+00' THEN
            created := floor(extract(epoch FROM (p_row->>'created_at')::timestamptz) * 1000)::bigint;
        END IF;
    ELSIF NOT p_deleted THEN
        payload := jsonb_build_object(
            'monday', p_row->'monday_minutes', 'tuesday', p_row->'tuesday_minutes',
            'wednesday', p_row->'wednesday_minutes', 'thursday', p_row->'thursday_minutes',
            'friday', p_row->'friday_minutes', 'saturday', p_row->'saturday_minutes',
            'sunday', p_row->'sunday_minutes');
    END IF;
    IF NOT p_deleted AND (NOT coalesce(flowstate_sync.valid_payload(p_kind, payload), false)
        OR (p_kind = 'task' AND created IS NULL)) THEN
        payload := NULL;
        incompatible := true;
    END IF;

    INSERT INTO flowstate_sync.cursors (user_id, version) VALUES (p_owner, 1)
    ON CONFLICT (user_id) DO UPDATE SET version = flowstate_sync.cursors.version + 1
    RETURNING version INTO revision;
    INSERT INTO flowstate_sync.journal (user_id, version, kind, entity_id, snapshot)
    VALUES (p_owner, revision, p_kind, p_entity, jsonb_build_object(
        'version', revision, 'kind', p_kind, 'entityId', p_entity, 'data', payload,
        'createdAt', created, 'changedAt', floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint,
        'incompatible', incompatible
    ));
END;
$$;

CREATE FUNCTION flowstate_sync.before_web_write()
RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
BEGIN
    PERFORM flowstate_sync.lock_owner(auth.uid());
    RETURN NULL;
END;
$$;

CREATE FUNCTION flowstate_sync.record_web_write()
RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
DECLARE
    entity_kind text := CASE WHEN TG_TABLE_NAME = 'tasks' THEN 'task' ELSE 'preferences' END;
    old_id text;
    new_id text;
    old_row jsonb;
    new_row jsonb;
BEGIN
    IF TG_OP <> 'INSERT' THEN
        old_row := to_jsonb(OLD);
        old_id := CASE WHEN entity_kind = 'task' THEN old_row->>'id' ELSE 'weekly' END;
    END IF;
    IF TG_OP <> 'DELETE' THEN
        new_row := to_jsonb(NEW);
        new_id := CASE WHEN entity_kind = 'task' THEN new_row->>'id' ELSE 'weekly' END;
    END IF;
    IF entity_kind = 'preferences' THEN
        -- The existing Web trigger can change only this timestamp on an otherwise identical upsert.
        old_row := old_row - 'updated_at';
        new_row := new_row - 'updated_at';
    END IF;
    IF TG_OP = 'DELETE' OR (TG_OP = 'UPDATE' AND
        (OLD.user_id IS DISTINCT FROM NEW.user_id OR old_id IS DISTINCT FROM new_id)) THEN
        PERFORM flowstate_sync.append_change(OLD.user_id, entity_kind, old_id, old_row, true);
    END IF;
    IF TG_OP <> 'DELETE' AND new_row IS DISTINCT FROM old_row THEN
        PERFORM flowstate_sync.append_change(NEW.user_id, entity_kind, new_id, new_row, false);
    END IF;
    RETURN NULL;
END;
$$;

CREATE TRIGGER flowstate_sync_before_write
BEFORE INSERT OR UPDATE OR DELETE ON public.tasks
FOR EACH STATEMENT EXECUTE FUNCTION flowstate_sync.before_web_write();
CREATE TRIGGER flowstate_sync_before_write
BEFORE INSERT OR UPDATE OR DELETE ON public.study_preferences
FOR EACH STATEMENT EXECUTE FUNCTION flowstate_sync.before_web_write();
CREATE TRIGGER flowstate_sync_record
AFTER INSERT OR UPDATE OR DELETE ON public.tasks
FOR EACH ROW EXECUTE FUNCTION flowstate_sync.record_web_write();
CREATE TRIGGER flowstate_sync_record
AFTER INSERT OR UPDATE OR DELETE ON public.study_preferences
FOR EACH ROW EXECUTE FUNCTION flowstate_sync.record_web_write();

-- Initial history and triggers become visible atomically.
SELECT flowstate_sync.append_change(t.user_id, 'task', t.id::text, to_jsonb(t), false)
FROM public.tasks t WHERE t.user_id IS NOT NULL ORDER BY t.user_id, t.id;
SELECT flowstate_sync.append_change(p.user_id, 'preferences', 'weekly', to_jsonb(p), false)
FROM public.study_preferences p ORDER BY p.user_id;

CREATE FUNCTION public.flowstate_sync_pull_v1(protocol integer, cursor bigint, page_size integer)
RETURNS jsonb LANGUAGE plpgsql STABLE SECURITY DEFINER SET search_path = pg_catalog AS $$
DECLARE
    actor uuid := auth.uid();
    highwater bigint;
    changes jsonb;
    last_version bigint;
BEGIN
    IF actor IS NULL OR NOT EXISTS (SELECT FROM auth.users WHERE id = actor) THEN
        RAISE EXCEPTION 'Authentication required' USING ERRCODE = '28000';
    END IF;
    IF protocol IS DISTINCT FROM 1 THEN
        RETURN jsonb_build_object('protocol', 1, 'outcome', 'incompatible');
    END IF;
    IF cursor IS NULL OR cursor < 0 OR page_size IS NULL OR page_size NOT BETWEEN 1 AND 32 THEN
        RAISE EXCEPTION 'Invalid page parameters' USING ERRCODE = '22023';
    END IF;

    SELECT coalesce((SELECT s.version FROM flowstate_sync.cursors s WHERE s.user_id = actor), 0)
    INTO highwater;
    IF cursor > highwater THEN
        RETURN jsonb_build_object('protocol', 1, 'outcome', 'cursor_invalid');
    END IF;
    SELECT coalesce(jsonb_agg(j.snapshot ORDER BY j.version), '[]'::jsonb), coalesce(max(j.version), cursor)
    INTO changes, last_version
    FROM (
        SELECT l.snapshot, l.version FROM flowstate_sync.journal l
        WHERE l.user_id = actor AND l.version > cursor AND l.version <= highwater
        ORDER BY l.version LIMIT page_size
    ) j;
    RETURN jsonb_build_object('protocol', 1, 'outcome', 'ok', 'changes', changes,
        'cursor', last_version, 'highwater', highwater);
END;
$$;

CREATE FUNCTION public.flowstate_sync_push_v1(request jsonb)
RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$
DECLARE
    actor uuid := auth.uid();
    op_id uuid;
    entity_kind text := request->>'kind';
    target_id text := request->>'entityId';
    payload jsonb := request->'data';
    old_request jsonb;
    result jsonb;
    current_change jsonb;
    cloud_version bigint;
    applied boolean := true;
BEGIN
    IF actor IS NULL OR NOT EXISTS (SELECT FROM auth.users WHERE id = actor) THEN
        RAISE EXCEPTION 'Authentication required' USING ERRCODE = '28000';
    END IF;
    IF request->'protocol' IS DISTINCT FROM '1'::jsonb THEN
        RETURN jsonb_build_object('protocol', 1, 'outcome', 'incompatible');
    END IF;
    IF NOT coalesce(jsonb_typeof(request) = 'object'
        AND octet_length(request::text) <= 32768
        AND request - ARRAY['protocol','operationId','deviceId','kind','entityId','baseVersion','data'] = '{}'::jsonb
        AND flowstate_sync.is_uuid(request->>'operationId')
        AND flowstate_sync.is_uuid(request->>'deviceId')
        AND (CASE
            WHEN entity_kind = 'task' THEN flowstate_sync.is_uuid(target_id)
            WHEN entity_kind = 'preferences' THEN target_id = 'weekly'
            ELSE false END)
        AND jsonb_typeof(request->'baseVersion') = 'number'
        AND request->>'baseVersion' ~ '^[0-9]{1,19}$'
        AND (request->>'baseVersion')::numeric <= 9223372036854775807
        AND payload IS NOT NULL, false) THEN
        RETURN jsonb_build_object('protocol', 1, 'outcome', 'rejected');
    END IF;

    op_id := (request->>'operationId')::uuid;
    PERFORM flowstate_sync.lock_owner(actor);
    SELECT r.request, r.result INTO old_request, result FROM flowstate_sync.receipts r
    WHERE r.user_id = actor AND r.operation_id = op_id;
    IF FOUND THEN
        IF old_request = request THEN
            RETURN result;
        END IF;
        RETURN jsonb_build_object('protocol', 1, 'outcome', 'operation_reused');
    END IF;

    SELECT j.snapshot INTO current_change
    FROM flowstate_sync.journal j WHERE j.user_id = actor
        AND j.kind = entity_kind AND j.entity_id = target_id
    ORDER BY j.version DESC LIMIT 1;
    cloud_version := coalesce((current_change->>'version')::bigint, 0);

    IF (payload = 'null'::jsonb AND entity_kind <> 'task')
        OR (payload <> 'null'::jsonb AND NOT coalesce(flowstate_sync.valid_payload(entity_kind, payload), false)) THEN
        result := jsonb_build_object('protocol', 1, 'outcome', 'rejected');
    ELSIF cloud_version <> (request->>'baseVersion')::bigint
        OR (current_change IS NOT NULL AND (
            (current_change->>'incompatible')::boolean OR
            (entity_kind = 'task' AND current_change->'data' = 'null'::jsonb AND payload <> 'null'::jsonb)
        )) THEN
        result := jsonb_build_object('protocol', 1, 'outcome', 'conflict', 'change', current_change);
    ELSE
        IF entity_kind = 'task' AND payload = 'null'::jsonb THEN
            DELETE FROM public.tasks WHERE user_id = actor AND id = target_id::uuid;
        ELSIF entity_kind = 'task' THEN
            INSERT INTO public.tasks AS t (id, user_id, title, subject, deadline, estimated_minutes, priority, status)
            VALUES (target_id::uuid, actor, payload->>'title', payload->>'subject',
                (payload->>'deadline')::date, (payload->>'estimatedMinutes')::integer,
                payload->>'priority', payload->>'status')
            ON CONFLICT (id) DO UPDATE SET title = excluded.title, subject = excluded.subject,
                deadline = excluded.deadline, estimated_minutes = excluded.estimated_minutes,
                priority = excluded.priority, status = excluded.status
            WHERE t.user_id = actor;
            applied := FOUND;
        ELSE
            INSERT INTO public.study_preferences (user_id, monday_minutes, tuesday_minutes, wednesday_minutes,
                thursday_minutes, friday_minutes, saturday_minutes, sunday_minutes)
            VALUES (actor, (payload->>'monday')::integer, (payload->>'tuesday')::integer,
                (payload->>'wednesday')::integer, (payload->>'thursday')::integer,
                (payload->>'friday')::integer, (payload->>'saturday')::integer, (payload->>'sunday')::integer)
            ON CONFLICT (user_id) DO UPDATE SET monday_minutes = excluded.monday_minutes,
                tuesday_minutes = excluded.tuesday_minutes, wednesday_minutes = excluded.wednesday_minutes,
                thursday_minutes = excluded.thursday_minutes, friday_minutes = excluded.friday_minutes,
                saturday_minutes = excluded.saturday_minutes, sunday_minutes = excluded.sunday_minutes;
        END IF;
        IF applied THEN
            SELECT j.snapshot INTO current_change FROM flowstate_sync.journal j
            WHERE j.user_id = actor AND j.kind = entity_kind AND j.entity_id = target_id
            ORDER BY j.version DESC LIMIT 1;
            result := jsonb_build_object('protocol', 1, 'outcome', 'applied', 'change', current_change);
        ELSE
            result := jsonb_build_object('protocol', 1, 'outcome', 'rejected');
        END IF;
    END IF;
    INSERT INTO flowstate_sync.receipts (user_id, operation_id, request, result)
    VALUES (actor, op_id, request, result);
    RETURN result;
END;
$$;

REVOKE ALL ON ALL FUNCTIONS IN SCHEMA flowstate_sync FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION public.flowstate_sync_pull_v1(integer,bigint,integer) FROM PUBLIC, anon, authenticated;
REVOKE ALL ON FUNCTION public.flowstate_sync_push_v1(jsonb) FROM PUBLIC, anon, authenticated;
GRANT EXECUTE ON FUNCTION public.flowstate_sync_pull_v1(integer,bigint,integer) TO authenticated;
GRANT EXECUTE ON FUNCTION public.flowstate_sync_push_v1(jsonb) TO authenticated;
NOTIFY pgrst, 'reload schema';
COMMIT;
