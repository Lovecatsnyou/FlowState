"""Verify the FLOW-39 rollout SQL in a private, disposable PostgreSQL cluster."""
from pathlib import Path
import json
import subprocess as sp
import sys
import tempfile

SUPABASE = Path(__file__).resolve().parents[1]
A = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa"
B = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"
WEB_A = "aaaaaaaa-0000-4000-8000-000000000001"
WEB_B = "bbbbbbbb-0000-4000-8000-000000000001"
DESKTOP_A = "aaaaaaaa-0000-4000-8000-000000000002"

SCHEMA = f"""
CREATE ROLE anon;
CREATE ROLE authenticated;
CREATE ROLE service_role;
CREATE ROLE inherited_tasks;
CREATE ROLE assumable_tasks;
CREATE SCHEMA auth;
CREATE TABLE auth.users(id uuid PRIMARY KEY);
CREATE FUNCTION auth.uid() RETURNS uuid LANGUAGE sql STABLE AS $$
    SELECT nullif(current_setting('request.jwt.claim.sub', true), '')::uuid;
$$;
GRANT USAGE ON SCHEMA auth TO authenticated;

CREATE TABLE public.tasks (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    created_at timestamptz NOT NULL DEFAULT now(),
    title text, subject text, deadline date, estimated_minutes integer, priority text, status text,
    user_id uuid REFERENCES auth.users ON DELETE CASCADE
);
CREATE TABLE public.study_preferences (
    user_id uuid PRIMARY KEY REFERENCES auth.users ON DELETE CASCADE,
    monday_minutes integer NOT NULL DEFAULT 180 CHECK (monday_minutes BETWEEN 0 AND 720),
    tuesday_minutes integer NOT NULL DEFAULT 180 CHECK (tuesday_minutes BETWEEN 0 AND 720),
    wednesday_minutes integer NOT NULL DEFAULT 180 CHECK (wednesday_minutes BETWEEN 0 AND 720),
    thursday_minutes integer NOT NULL DEFAULT 180 CHECK (thursday_minutes BETWEEN 0 AND 720),
    friday_minutes integer NOT NULL DEFAULT 180 CHECK (friday_minutes BETWEEN 0 AND 720),
    saturday_minutes integer NOT NULL DEFAULT 180 CHECK (saturday_minutes BETWEEN 0 AND 720),
    sunday_minutes integer NOT NULL DEFAULT 180 CHECK (sunday_minutes BETWEEN 0 AND 720),
    updated_at timestamptz NOT NULL DEFAULT now()
);
CREATE FUNCTION public.flowstate_study_preferences_updated_at() RETURNS trigger
LANGUAGE plpgsql AS $$ BEGIN NEW.updated_at = now(); RETURN NEW; END $$;
CREATE TRIGGER study_preferences_updated_at BEFORE UPDATE ON public.study_preferences
FOR EACH ROW EXECUTE FUNCTION public.flowstate_study_preferences_updated_at();

ALTER TABLE public.tasks ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.study_preferences ENABLE ROW LEVEL SECURITY;
CREATE POLICY task_select ON public.tasks FOR SELECT TO authenticated USING (user_id = auth.uid());
CREATE POLICY task_insert ON public.tasks FOR INSERT TO authenticated WITH CHECK (user_id = auth.uid());
CREATE POLICY task_update ON public.tasks FOR UPDATE TO authenticated
    USING (user_id = auth.uid()) WITH CHECK (user_id = auth.uid());
CREATE POLICY task_delete ON public.tasks FOR DELETE TO authenticated USING (user_id = auth.uid());
CREATE POLICY preferences_select ON public.study_preferences FOR SELECT TO authenticated USING (user_id = auth.uid());
CREATE POLICY preferences_insert ON public.study_preferences FOR INSERT TO authenticated WITH CHECK (user_id = auth.uid());
CREATE POLICY preferences_update ON public.study_preferences FOR UPDATE TO authenticated
    USING (user_id = auth.uid()) WITH CHECK (user_id = auth.uid());
GRANT SELECT, INSERT, UPDATE, DELETE, TRUNCATE ON public.tasks TO anon, authenticated;
GRANT SELECT, INSERT, UPDATE ON public.study_preferences TO authenticated;
GRANT TRUNCATE ON public.tasks TO service_role;
-- Exercise possible sources not yet known for production.
GRANT SELECT (subject) ON public.tasks TO PUBLIC;
GRANT TRUNCATE ON public.tasks TO PUBLIC, inherited_tasks, assumable_tasks;
GRANT UPDATE (title) ON public.tasks TO anon;
GRANT inherited_tasks TO authenticated WITH INHERIT TRUE, SET FALSE;
GRANT assumable_tasks TO anon WITH INHERIT FALSE, SET TRUE;

INSERT INTO auth.users VALUES ('{A}'), ('{B}');
INSERT INTO public.tasks(id, user_id, title, subject, deadline, estimated_minutes, priority, status) VALUES
    ('{WEB_A}', '{A}', 'Web A', 'A', '2099-12-01', 60, 'Средний', 'pending'),
    ('{WEB_B}', '{B}', 'Web B', 'B', '2099-12-01', 60, 'Средний', 'pending');
INSERT INTO public.study_preferences(user_id, monday_minutes, tuesday_minutes, wednesday_minutes,
        thursday_minutes, friday_minutes, saturday_minutes, sunday_minutes, updated_at)
VALUES ('{A}', 0, 60, 120, 0, 180, 0, 0, '2000-01-01T00:00:00Z');
"""

PULL = "public.flowstate_sync_pull_v1(1,0,32)"
PUSH = f"""public.flowstate_sync_push_v1('{{
    "protocol":1,"operationId":"aaaaaaaa-0000-4000-8000-000000000003",
    "deviceId":"aaaaaaaa-0000-4000-8000-000000000004","kind":"task",
    "entityId":"{DESKTOP_A}","baseVersion":0,"data":{{
        "title":"Desktop A","subject":"A","deadline":"2099-12-01","estimatedMinutes":90,
        "priority":"Средний","status":"pending"
    }}
}}'::jsonb)"""


def check_task_acl(execute):
    security = (SUPABASE / "security/0001_tasks_client_privileges.sql").read_text()
    inventory = (SUPABASE / "audit/tasks_privilege_sources.sql").read_text()
    before = json.loads(execute(inventory))
    assert before["table_owner"] == "postgres"
    assert any(g["grantee"] == "PUBLIC" and g["column_name"] == "subject" for g in before["grants"])
    assert any(m["client"] == "authenticated" and m["granted_role"] == "inherited_tasks"
               and m["inherit_option"] and not m["set_option"] for m in before["role_membership"])
    assert any(m["client"] == "anon" and m["granted_role"] == "assumable_tasks"
               and m["set_option"] and not m["inherit_option"] for m in before["role_membership"])
    execute("REVOKE TRUNCATE ON public.tasks FROM assumable_tasks, inherited_tasks;")
    for client, parent in (("anon", "assumable_tasks"), ("authenticated", "inherited_tasks")):
        execute(f"GRANT TRUNCATE ON public.tasks TO {parent};")
        before = json.loads(execute(inventory))
        try:
            execute(security)
        except RuntimeError as err:
            assert f"Unexpected tasks grant for {client}" in str(err), err
            assert json.loads(execute(inventory)) == before
        else:
            raise AssertionError(f"Unexpected tasks ACL success for {client}")
        execute(f"REVOKE TRUNCATE ON public.tasks FROM {parent};")
    execute(security)
    after = json.loads(execute(inventory))
    assert all(row["client"] != "anon" or row["table_privileges"] == row["column_privileges"] == []
               for row in after["effective_privileges"])
    assert not any(grant["grantee"] == "PUBLIC" for grant in after["grants"])
    authenticated = next(row for row in after["effective_privileges"] if row["role"] == "authenticated")
    assert set(authenticated["table_privileges"]) == {"SELECT", "INSERT", "UPDATE", "DELETE"}
    assert execute("SELECT has_table_privilege('service_role', 'public.tasks', 'TRUNCATE');") == "t"
    assert execute("SELECT has_table_privilege('authenticated', 'public.study_preferences', 'UPDATE');") == "t"
    execute("SELECT title FROM public.tasks;", "anon", denied=True)
    assert execute("SELECT count(*) FROM public.tasks;", "authenticated", A) == "1"
    print("ACL source audit, inherited and SET ROLE rollback, PUBLIC and column revokes, Web grants.", flush=True)


def check_preferences_trigger(execute):
    def state():
        return execute(f"""SELECT updated_at, (SELECT count(*) FROM flowstate_sync.journal
            WHERE user_id = '{A}' AND kind = 'preferences')
            FROM public.study_preferences WHERE user_id = '{A}';""").split("|")

    old_stamp, old_count = state()
    execute(f"""INSERT INTO public.study_preferences(user_id, monday_minutes, tuesday_minutes,
                 wednesday_minutes, thursday_minutes, friday_minutes, saturday_minutes, sunday_minutes)
                 VALUES ('{A}', 0, 60, 120, 0, 180, 0, 0)
                 ON CONFLICT (user_id) DO UPDATE SET monday_minutes = excluded.monday_minutes;""",
            "authenticated", A)
    web_stamp, web_count = state()
    assert web_stamp > old_stamp and web_count == old_count

    base = int(execute(f"""SELECT max(version) FROM flowstate_sync.journal
                           WHERE user_id = '{A}' AND kind = 'preferences';"""))
    operation = {
        "protocol": 1, "operationId": "aaaaaaaa-0000-4000-8000-000000000005",
        "deviceId": "aaaaaaaa-0000-4000-8000-000000000004", "kind": "preferences",
        "entityId": "weekly", "baseVersion": base,
        "data": dict(monday=15, tuesday=60, wednesday=120, thursday=0, friday=180, saturday=0, sunday=0),
    }
    request = json.dumps(operation)
    push = f"SELECT public.flowstate_sync_push_v1('{request}'::jsonb);"
    result = json.loads(execute(push, "authenticated", A))
    assert result["outcome"] == "applied" and result["change"]["data"] == operation["data"]
    assert execute("SELECT monday_minutes FROM public.study_preferences;", "authenticated", A) == "15"
    after_stamp, after_count = state()
    assert after_stamp > web_stamp and int(after_count) == int(web_count) + 1
    assert json.loads(execute(push, "authenticated", A)) == result
    assert state() == [after_stamp, after_count]
    print("Preferences updated_at changes normally; only a weekly data change creates a journal version.", flush=True)


def run_checks(postgres: Path, socket_dir: Path):
    db = "postgres"
    connection = ["-h", socket_dir, "-U", "postgres"]
    def execute(sql: str, role=None, user=None, denied=False):
        if role:
            assert role in {"authenticated", "anon"}
            sql = f"SET ROLE {role};\n" + (
                f"SET request.jwt.claim.sub = '{user}';\n" if user else ""
            ) + sql
        result = sp.run(
            [postgres / "psql", "-XAtq", "-v", "ON_ERROR_STOP=1",
             "-v", "VERBOSITY=verbose", *connection, "-d", db],
            input=sql, text=True, capture_output=True, timeout=25,
        )
        if denied:
            assert result.returncode and "42501:" in result.stderr, result.stderr
        elif result.returncode:
            raise RuntimeError(result.stderr)
        return result.stdout.strip()

    print(f"PostgreSQL {execute('SHOW server_version;')}", flush=True)
    execute(SCHEMA)
    dump = socket_dir / "model.dump"
    sp.run([postgres / "pg_dump", *connection, "-d", db,
            "--format=custom", "--compress=none", "--schema=public", "--schema=auth", "-f", dump], check=True, timeout=30)
    sp.run([postgres / "createdb", *connection, "rehearsal"], check=True, timeout=30)
    db = "rehearsal"
    contents = sp.check_output([postgres / "pg_restore", "--list", dump], text=True, timeout=30)
    restore_list = socket_dir / "restore.list"
    # Retain the built-in public namespace and its initialization privileges.
    restore_list.write_text("\n".join(
        ";" + line if " SCHEMA - public " in line and not line.startswith(";") else line
        for line in contents.splitlines()
    ) + "\n")
    sp.run([postgres / "pg_restore", *connection, "-d", db, "--exit-on-error",
            "--single-transaction", "--use-list", restore_list, dump], check=True, timeout=30)
    assert execute("SELECT (SELECT count(*) FROM public.tasks), (SELECT count(*) FROM public.study_preferences);") == "2|1"
    print("Model backup restored to a fresh database with schema, grants and fixture rows.", flush=True)
    check_task_acl(execute)
    prepared = sp.check_output([sys.executable, SUPABASE / "prepare_pilot.py"], text=True)
    # Force an error in the second migration and check that the first rolls back too.
    failing = prepared.replace("CREATE TABLE flowstate_sync.pilot_accounts (",
                               "CREATE TABLE public.tasks (", 1)
    try:
        execute(failing)
    except RuntimeError as err:
        assert "42P07:" in str(err), err
    else:
        raise AssertionError("Expected failed atomic application")
    assert execute("SELECT to_regnamespace('flowstate_sync') IS NULL;") == "t"
    assert execute("SELECT to_regprocedure('public.flowstate_sync_push_v1(jsonb)') IS NULL;") == "t"

    execute(prepared)
    assert execute("SELECT count(*) FROM flowstate_sync.journal;") == "3"
    for endpoint in (PULL, PUSH):
        execute(f"SELECT {endpoint};", "anon", denied=True)
        execute(f"SELECT {endpoint};", "authenticated", A, denied=True)
    assert execute("SELECT count(*) FROM public.tasks;", "authenticated", A) == "1"
    print("Atomic Backfill and rollback on failure; empty pilot denies both RPCs.", flush=True)

    execute(f"INSERT INTO flowstate_sync.pilot_accounts VALUES ('{A}');")
    assert execute(f"SELECT jsonb_array_length({PULL}->'changes');", "authenticated", A) == "2"
    assert execute(f"""SELECT count(*) FROM jsonb_array_elements({PULL}->'changes') c
        WHERE c->>'entityId' IN ('{WEB_A}', 'weekly');""", "authenticated", A) == "2"
    execute(f"SELECT {PULL};", "authenticated", B, denied=True)
    execute(f"SELECT {PUSH};", "authenticated", B, denied=True)
    for statement in (
        "SELECT * FROM flowstate_sync.pilot_accounts;",
        "SELECT * FROM flowstate_sync.journal;",
        "SELECT flowstate_sync.flowstate_sync_pull_v1(1,0,32);",
    ):
        execute(statement, "authenticated", A, denied=True)
    print("Backfilled task and preferences are available only to their enrolled owner.", flush=True)

    assert execute(f"SELECT {PUSH}->>'outcome';", "authenticated", A) == "applied"
    assert execute(f"SELECT title FROM public.tasks WHERE id='{DESKTOP_A}';", "authenticated", A) == "Desktop A"
    assert execute(f"SELECT count(*) FROM public.tasks WHERE id='{DESKTOP_A}';", "authenticated", B) == "0"
    assert execute(f"SELECT {PUSH}->>'outcome';", "authenticated", A) == "applied"
    assert execute("SELECT count(*) FROM flowstate_sync.receipts;") == "1"

    check_preferences_trigger(execute)

    execute(f"DELETE FROM public.tasks WHERE id='{WEB_A}';", "authenticated", A)
    assert execute(f"""SELECT count(*) FROM jsonb_array_elements({PULL}->'changes') c
        WHERE c->>'entityId' = '{WEB_A}' AND c->'data' = 'null'::jsonb;""", "authenticated", A) == "1"
    print("Desktop Push appears via Web RLS; retry receipt, Web deletion and tombstone are preserved.", flush=True)

    execute("""REVOKE EXECUTE ON FUNCTION public.flowstate_sync_pull_v1(integer,bigint,integer),
          public.flowstate_sync_push_v1(jsonb) FROM authenticated;""")
    execute(f"SELECT {PULL};", "authenticated", A, denied=True)
    execute(f"SELECT {PUSH};", "authenticated", A, denied=True)
    execute(f"UPDATE public.tasks SET title='Web still active' WHERE id='{DESKTOP_A}';", "authenticated", A)
    assert execute(f"SELECT title FROM public.tasks WHERE id='{DESKTOP_A}';", "authenticated", A) == "Web still active"
    assert execute("SELECT count(*) FROM flowstate_sync.receipts;") == "2"
    web_new = execute(f"""INSERT INTO public.tasks(user_id, title, subject, deadline,
                      estimated_minutes, priority, status)
                      VALUES ('{B}', 'New Web task', 'B', '2099-12-01', 10, 'Средний', 'pending')
                      RETURNING id;""", "authenticated", B)
    assert execute(f"SELECT count(*) FROM public.tasks WHERE id='{web_new}';", "authenticated", A) == "0"
    assert execute(f"SELECT title FROM public.tasks WHERE id='{web_new}';", "authenticated", B) == "New Web task"
    execute(f"DELETE FROM public.tasks WHERE id='{web_new}';", "authenticated", B)
    execute(f"DELETE FROM auth.users WHERE id='{A}';")
    for relation in ("pilot_accounts", "journal", "receipts", "cursors"):
        assert execute(f"SELECT count(*) FROM flowstate_sync.{relation} WHERE user_id='{A}';") == "0"
    assert execute("SELECT count(*) FROM public.tasks;") == "1"
    print("Kill switch preserves Web writes and receipts; account deletion cascades without touching another owner.", flush=True)


def main():
    postgres = Path(sp.check_output(["pg_config", "--bindir"], text=True).strip())
    with tempfile.TemporaryDirectory(prefix="flow39-pg-") as directory:
        root = Path(directory)
        data = root / "data"
        sp.run([postgres / "initdb", "-D", data, "--username=postgres", "--auth=trust", "--encoding=UTF8", "--locale=C"],
               check=True, stdout=sp.DEVNULL, timeout=30)
        sp.run([postgres / "pg_ctl", "-D", data, "-l", root / "server.log",
                "-o", f"-h '' -k {root}", "-w", "start"], check=True, stdout=sp.DEVNULL, timeout=30)
        try:
            run_checks(postgres, root)
        finally:
            sp.run([postgres / "pg_ctl", "-D", data, "-m", "fast", "-w", "stop"],
                   check=True, stdout=sp.DEVNULL, timeout=30)


if __name__ == "__main__":
    main()
