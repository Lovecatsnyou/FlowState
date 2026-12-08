"""Verify the FLOW-39 rollout SQL in a private, disposable PostgreSQL cluster."""
from pathlib import Path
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
CREATE SCHEMA auth;
CREATE TABLE auth.users(id uuid PRIMARY KEY);
CREATE FUNCTION auth.uid() RETURNS uuid LANGUAGE sql STABLE AS $$
    SELECT nullif(current_setting('request.jwt.claim.sub', true), '')::uuid;
$$;
GRANT USAGE ON SCHEMA auth TO authenticated;

CREATE TABLE public.tasks (
    id uuid PRIMARY KEY, user_id uuid NOT NULL REFERENCES auth.users ON DELETE CASCADE,
    title text NOT NULL, subject text NOT NULL, deadline date, estimated_minutes integer,
    priority text NOT NULL, status text NOT NULL, created_at timestamptz NOT NULL DEFAULT now()
);
CREATE TABLE public.study_preferences (
    user_id uuid PRIMARY KEY REFERENCES auth.users ON DELETE CASCADE,
    monday_minutes integer NOT NULL, tuesday_minutes integer NOT NULL, wednesday_minutes integer NOT NULL,
    thursday_minutes integer NOT NULL, friday_minutes integer NOT NULL, saturday_minutes integer NOT NULL,
    sunday_minutes integer NOT NULL
);
ALTER TABLE public.tasks ENABLE ROW LEVEL SECURITY;
ALTER TABLE public.study_preferences ENABLE ROW LEVEL SECURITY;
CREATE POLICY task_owner ON public.tasks TO authenticated
    USING (user_id = auth.uid()) WITH CHECK (user_id = auth.uid());
CREATE POLICY preferences_owner ON public.study_preferences TO authenticated
    USING (user_id = auth.uid()) WITH CHECK (user_id = auth.uid());
GRANT SELECT, INSERT, UPDATE, DELETE ON public.tasks, public.study_preferences TO authenticated;

INSERT INTO auth.users VALUES ('{A}'), ('{B}');
INSERT INTO public.tasks VALUES
    ('{WEB_A}', '{A}', 'Web A', 'A', '2099-12-01', 60, 'Средний', 'pending', now()),
    ('{WEB_B}', '{B}', 'Web B', 'B', '2099-12-01', 60, 'Средний', 'pending', now());
INSERT INTO public.study_preferences VALUES ('{A}', 0, 60, 120, 0, 180, 0, 0);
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


def run_checks(postgres: Path, socket_dir: Path):
    def execute(sql: str, role=None, user=None, denied=False):
        if role:
            assert role in {"authenticated", "anon"}
            sql = f"SET ROLE {role};\n" + (
                f"SET request.jwt.claim.sub = '{user}';\n" if user else ""
            ) + sql
        result = sp.run(
            [postgres / "psql", "-XAtq", "-v", "ON_ERROR_STOP=1",
             "-v", "VERBOSITY=verbose", "-h", socket_dir, "-d", "postgres"],
            input=sql, text=True, capture_output=True, timeout=25,
        )
        if denied:
            assert result.returncode and "42501:" in result.stderr, result.stderr
        elif result.returncode:
            raise RuntimeError(result.stderr)
        return result.stdout.strip()

    execute(SCHEMA)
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
    assert execute("SELECT count(*) FROM flowstate_sync.receipts;") == "1"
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
        sp.run([postgres / "initdb", "-D", data, "--auth=trust", "--encoding=UTF8", "--locale=C"],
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
