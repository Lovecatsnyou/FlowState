"""Verify FLOW-39 on a fresh synthetic Auth/PostgREST stack and report timings."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from contextlib import contextmanager
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time
from urllib.error import HTTPError

import protocol

SUPABASE = Path(__file__).resolve().parents[1]


def sql_command():
    socket = os.environ["FLOWSTATE_SYNC_LIVE_PG_SOCKET"]
    assert Path(socket).is_absolute(), "Use a local PostgreSQL Unix socket"
    database = os.environ["FLOWSTATE_SYNC_LIVE_PG_DATABASE"]
    return ["psql", "-XAtq", "-v", "ON_ERROR_STOP=1", "-h", socket, "-d", database]


def sql(statement):
    return subprocess.check_output(sql_command(), input=statement, text=True, timeout=30).strip()


@contextmanager
def transaction(statement):
    with subprocess.Popen(sql_command(), stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                          text=True) as process:
        try:
            process.stdin.write(f"BEGIN;\nSET LOCAL lock_timeout = '5s';\n{statement}\nSELECT 'ready';\n")
            process.stdin.flush()
            assert process.stdout.readline().strip() == "ready"
            yield
            process.stdin.write("COMMIT;\n")
            process.stdin.close()
            assert process.wait(timeout=10) == 0
        finally:
            if process.poll() is None:
                process.terminate()


def wait_for(predicate):
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(0.02)
    raise AssertionError("Expected condition did not become true")


def expect_denial(call, status):
    try:
        call()
    except HTTPError as error:
        assert error.code == status, error.code
    else:
        raise AssertionError(f"Expected HTTP {status}")


def timings(call):
    samples = []
    for _ in range(7):
        start = time.perf_counter()
        call()
        samples.append(round((time.perf_counter() - start) * 1000, 3))
    return {"median": statistics.median(samples), "min": min(samples), "max": max(samples)}


def apply_and_measure():
    # Mark transaction boundaries in psql output without changing the migration's SQL.
    migration = subprocess.check_output([sys.executable, "-B", SUPABASE / "prepare_pilot.py"], text=True)
    lock = "LOCK TABLE public.tasks, public.study_preferences IN SHARE ROW EXCLUSIVE MODE;"
    backfill = "SELECT flowstate_sync.append_change(t.user_id, 'task'"
    backfill_end = "FROM public.study_preferences p ORDER BY p.user_id;"
    assert all(migration.count(marker) == 1 for marker in (lock, backfill, backfill_end, "\nCOMMIT;"))
    auth_locks = """SELECT 'auth_lock=' || mode FROM pg_locks
        WHERE pid = pg_backend_pid() AND relation = 'auth.users'::regclass
          AND mode = 'ShareRowExclusiveLock' AND granted;"""
    measured = (
        "SET application_name = 'flow39_pilot_measure';\n"
        + migration.replace(lock, lock + "\n" + r"\echo acquired")
        .replace(backfill, r"\echo backfill_started" + "\n" + backfill)
        .replace(backfill_end, backfill_end + "\n" + r"\echo backfill_finished" + "\n" + auth_locks)
        .replace("\nCOMMIT;", "\nCOMMIT;\n" + r"\echo committed")
    )
    stamps = {}
    markers = {"acquired", "backfill_started", "backfill_finished", "committed", "auth_lock=ShareRowExclusiveLock"}
    with tempfile.TemporaryFile(mode="w+") as script, ThreadPoolExecutor(max_workers=1) as pool:
        script.write(measured)
        script.seek(0)
        with transaction("LOCK TABLE public.tasks IN ROW EXCLUSIVE MODE;"):
            submitted = time.perf_counter()
            process = subprocess.Popen(sql_command(), stdin=script, stdout=subprocess.PIPE, text=True)

            def collect():
                for line in process.stdout:
                    if line.strip() in markers:
                        stamps[line.strip()] = time.perf_counter()

            output = pool.submit(collect)
            try:
                wait_for(lambda: sql("""SELECT EXISTS (SELECT FROM pg_stat_activity
                    WHERE application_name = 'flow39_pilot_measure' AND wait_event_type = 'Lock');""") == "t")
                time.sleep(0.1)
            except BaseException:
                process.kill()
                process.wait()
                raise
        try:
            assert process.wait(timeout=30) == 0
            output.result(timeout=2)
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
            process.stdout.close()
    assert "auth_lock=ShareRowExclusiveLock" in stamps
    return {
        "auth_users_lock": "ShareRowExclusiveLock",
        "wait_with_induced_blocker_ms": round((stamps["acquired"] - submitted) * 1000, 2),
        "hold_through_commit_ms": round((stamps["committed"] - stamps["acquired"]) * 1000, 2),
        "backfill_ms": round((stamps["backfill_finished"] - stamps["backfill_started"]) * 1000, 2),
    }


def web_task(token, owner, title):
    row = {
        "id": protocol.task_operation()["entityId"], "user_id": owner, "title": title,
        "subject": "Семинар", "deadline": "2099-12-01", "estimated_minutes": 60,
        "priority": "Средний", "status": "pending",
    }
    protocol.request("/rest/v1/tasks", row, token, expected=201)
    return row


def verify_shutdown(token, owner):
    # The Push must be inside PostgreSQL and waiting for the owner's advisory lock.
    operation = protocol.task_operation()
    with ThreadPoolExecutor(max_workers=1) as pool:
        with transaction(f"DO $$ BEGIN PERFORM flowstate_sync.lock_owner('{owner}'); END $$;"):
            pending = pool.submit(protocol.push, token, operation)
            wait_for(lambda: sql("""SELECT EXISTS (SELECT FROM pg_stat_activity
                WHERE usename = 'authenticator' AND wait_event = 'advisory'
                  AND wait_event_type = 'Lock');""") == "t")
            start = time.perf_counter()
            sql((SUPABASE / "security/0002_stop_sync_pilot.sql").read_text())
            stop_ms = round((time.perf_counter() - start) * 1000, 3)
            expect_denial(lambda: protocol.pull(token), 403)
            expect_denial(lambda: protocol.push(token, protocol.task_operation()), 403)
        assert pending.result(timeout=12)["outcome"] == "applied"

    operation_id = operation["operationId"]
    assert sql(f"SELECT count(*) FROM flowstate_sync.receipts WHERE operation_id = '{operation_id}';") == "1"
    entity = operation["entityId"]
    assert protocol.request(f"/rest/v1/tasks?id=eq.{entity}&select=id", bearer=token) == [{"id": entity}]
    row = web_task(token, owner, "Web after stop")
    protocol.request(f"/rest/v1/tasks?id=eq.{row['id']}", bearer=token, method="DELETE", expected=204)
    return stop_ms


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--with-desktop", action="store_true", help="Run the existing Rust live test before stopping the pilot")
    options = parser.parse_args()
    a, user_a = protocol.login("A")
    b, user_b = protocol.login("B")
    assert user_a != user_b
    assert sql(f"""SELECT to_regnamespace('flowstate_sync') IS NULL
        AND NOT EXISTS (SELECT FROM auth.users WHERE id NOT IN ('{user_a}','{user_b}'))
        AND (SELECT count(*) FROM auth.users) = 2
        AND NOT EXISTS (SELECT FROM public.tasks)
        AND NOT EXISTS (SELECT FROM public.study_preferences);""") == "t", "Requires a fresh synthetic database"

    row = web_task(a, user_a, "Web before ACL")
    web_path = f"/rest/v1/tasks?id=eq.{row['id']}"
    other = web_task(b, user_b, "Separate Web account")
    assert protocol.request(web_path, bearer=b) == []
    protocol.request("/rest/v1/study_preferences", {"user_id": user_a, "monday_minutes": 75}, a, expected=201)
    assert protocol.request(f"/rest/v1/study_preferences?user_id=eq.{user_a}", bearer=b) == []

    web_revision = 0

    def web_write():
        nonlocal web_revision
        web_revision += 1
        protocol.request(web_path, {"title": f"Измерение Web PATCH {web_revision}"},
                         a, method="PATCH", expected=204)

    sql("""
        INSERT INTO auth.users (id) SELECT gen_random_uuid() FROM generate_series(1,100);
        INSERT INTO public.tasks(user_id,title,subject,deadline,estimated_minutes,priority,status)
        SELECT u.id, 'Synthetic benchmark', 'Test', '2099-12-01', 60, 'Средний', 'pending'
        FROM auth.users u CROSS JOIN generate_series(1,100) WHERE u.email IS NULL;
        INSERT INTO public.study_preferences(user_id) SELECT id FROM auth.users WHERE email IS NULL;
    """)
    result = {"web_patch_before_ms": timings(web_write)}
    sql((SUPABASE / "security/0001_tasks_client_privileges.sql").read_text())
    protocol.request("/rest/v1/tasks?select=id", bearer=protocol.public_key, expected=401)
    for token, owner in ((a, user_a), (b, user_b)):
        scratch = web_task(token, owner, "Web CRUD after ACL")
        path = f"/rest/v1/tasks?id=eq.{scratch['id']}"
        assert protocol.request(path + "&select=title", bearer=token) == [{"title": scratch["title"]}]
        protocol.request(path, {"title": "Updated after ACL"}, token, method="PATCH", expected=204)
        assert protocol.request(path + "&select=title", bearer=token) == [{"title": "Updated after ACL"}]
        protocol.request(path, bearer=token, method="DELETE", expected=204)
    result.update(apply_and_measure())
    counts = sql("""SELECT (SELECT count(*) FROM public.tasks),
        (SELECT count(*) FROM public.study_preferences), (SELECT count(*) FROM flowstate_sync.journal);""")
    assert counts == "10002|101|10103", counts
    sizes = sql("""SELECT pg_total_relation_size('flowstate_sync.journal'),
        pg_total_relation_size('flowstate_sync.cursors'), pg_total_relation_size('flowstate_sync.receipts');""")
    result["bytes"] = dict(zip(("journal", "cursors", "receipts"), map(int, sizes.split("|"))))
    result["backfill_rows"] = 10103
    # Observe the schema reload before asserting that the empty allow-list rejects both users.
    def rpc_known():
        try:
            protocol.pull(a)
        except HTTPError as error:
            assert error.code in (403, 404), error.code
            return error.code == 403
        raise AssertionError("The empty pilot must deny RPC")

    wait_for(rpc_known)
    for token in (a, b):
        expect_denial(lambda: protocol.pull(token), 403)
        expect_denial(lambda: protocol.push(token, protocol.task_operation()), 403)
    sql(f"INSERT INTO flowstate_sync.pilot_accounts VALUES ('{user_a}');")
    assert [change["entityId"] for change in protocol.pull(a)["changes"] if change["kind"] == "task"] == [row["id"]]
    expect_denial(lambda: protocol.pull(b), 403)
    expect_denial(lambda: protocol.push(b, protocol.task_operation()), 403)
    assert protocol.request(f"/rest/v1/tasks?id=eq.{other['id']}", bearer=b)[0]["id"] == other["id"]

    before_patch = protocol.pull(a)["highwater"]
    result["web_patch_after_ms"] = timings(web_write)
    assert protocol.pull(a)["highwater"] == before_patch + 7
    result["sync_pull_ms"] = timings(lambda: protocol.pull(a))
    result["sync_push_ms"] = timings(lambda: protocol.push(a, protocol.task_operation()))
    sql(f"INSERT INTO flowstate_sync.pilot_accounts VALUES ('{user_b}');")
    protocol.main()
    if options.with_desktop:
        subprocess.run(
            ["cargo", "test", "--manifest-path", str(SUPABASE.parent / "src-tauri/Cargo.toml"), "--locked",
             "exchanges_between_devices_with_a_real_supabase_gateway", "--", "--ignored", "--nocapture"],
            check=True, timeout=360,
        )

    protocol.request("/rest/v1/study_preferences", {"user_id": user_b, "monday_minutes": 120}, b, expected=201)
    preferences = f"/rest/v1/study_preferences?user_id=eq.{user_b}"
    first = protocol.request(preferences, bearer=b)[0]
    assert protocol.request(preferences, bearer=a) == []
    after_insert = protocol.pull(b)["highwater"]
    protocol.request(preferences, {"monday_minutes": 120}, b, method="PATCH", expected=204)
    assert protocol.request(preferences, bearer=b)[0]["updated_at"] > first["updated_at"]
    assert protocol.pull(b, after_insert)["changes"] == []
    protocol.request(preferences, {"monday_minutes": 135}, b, method="PATCH", expected=204)
    changes = protocol.pull(b, after_insert)["changes"]
    assert len(changes) == 1 and changes[0]["kind"] == "preferences" and changes[0]["data"]["monday"] == 135

    assert protocol.push(b, protocol.task_operation())["outcome"] == "applied"
    admin = Path(os.environ["FLOW39_LIVE_ADMIN_KEY_FILE"]).read_text().strip()
    protocol.request(f"/auth/v1/admin/users/{user_b}", bearer=admin, method="DELETE")
    expect_denial(lambda: protocol.request("/auth/v1/user", bearer=b), 403)
    expect_denial(lambda: protocol.pull(b), 403)
    assert sql(f"""SELECT NOT EXISTS (SELECT FROM auth.users WHERE id = '{user_b}')
        AND NOT EXISTS (SELECT FROM public.tasks WHERE user_id = '{user_b}')
        AND NOT EXISTS (SELECT FROM public.study_preferences WHERE user_id = '{user_b}')
        AND NOT EXISTS (SELECT FROM flowstate_sync.pilot_accounts WHERE user_id = '{user_b}')
        AND NOT EXISTS (SELECT FROM flowstate_sync.journal WHERE user_id = '{user_b}')
        AND NOT EXISTS (SELECT FROM flowstate_sync.cursors WHERE user_id = '{user_b}')
        AND NOT EXISTS (SELECT FROM flowstate_sync.receipts WHERE user_id = '{user_b}');""") == "t"
    assert protocol.pull(a)["changes"]
    result["stop_rpc_transaction_ms"] = verify_shutdown(a, user_a)
    print(json.dumps({"result": "FLOW39_PILOT_API_OK", **result}, indent=2), flush=True)


if __name__ == "__main__":
    main()
