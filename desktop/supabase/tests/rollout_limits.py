"""Check the reviewed rollout launcher and deadline failures on disposable PostgreSQL."""

from datetime import datetime, timedelta, timezone
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import time
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import rollout
from pilot import A, B, SCHEMA


def check_fixture(pg, root):
    fixture_port = "55483"
    now = datetime.now(timezone.utc)
    service = "flow39_limits_fixture"
    service_file = root / "pg_service.conf"
    service_file.write_text(f"[{service}]\nhost={root}\nport={fixture_port}\nuser=postgres\ndbname=postgres\n")
    os.environ["PGSERVICEFILE"] = str(service_file)
    os.environ["PATH"] = str(pg) + os.pathsep + os.environ["PATH"]
    command = [pg / "psql", "-XAtqw", "--set=ON_ERROR_STOP=1", "-d", f"service={service}"]

    def sql(statement):
        return sp.check_output(command, input=statement, text=True, timeout=15).strip()

    def stage(name, *args, window=now, success=True):
        result = sp.run([sys.executable, "-B", rollout.ROOT / "rollout.py", name, "--service", service,
                         "--window-start", window.isoformat(), *args], text=True,
                        stdout=sp.PIPE, stderr=sp.PIPE, timeout=65)
        assert (result.returncode == 0) == success, (result.stdout, result.stderr)
        return result

    # Reuse the production-shaped fixture without the deliberately inherited grants.
    membership = SCHEMA.index("-- Exercise possible sources")
    records = SCHEMA.index("INSERT INTO auth.users")
    production_shape = (SCHEMA[:membership] + SCHEMA[records:]).replace(
        "GRANT SELECT, INSERT, UPDATE, DELETE, TRUNCATE ON public.tasks TO anon, authenticated;",
        "GRANT SELECT, INSERT, UPDATE, DELETE, TRUNCATE, REFERENCES, TRIGGER, MAINTAIN "
        "ON public.tasks TO anon, authenticated;",
    )
    sql(production_shape)
    for wrong_window in (now - timedelta(minutes=16), now + timedelta(minutes=1)):
        assert "15-minute window" in stage("acl", window=wrong_window, success=False).stderr
    assert sql("SELECT has_table_privilege('anon', 'public.tasks', 'TRUNCATE');") == "t"
    assert rollout.stage_deadline("acl", now, now + timedelta(minutes=14, seconds=45)) == now + rollout.WINDOW
    hashes = stage("check").stdout.splitlines()
    assert len(hashes) == 8 and all(len(line.split()[0]) == 64 for line in hashes)
    with patch.dict(rollout.ARTIFACTS, {"0001_sync_protocol_v1.sql": "invalid"}):
        try:
            rollout.reviewed_sql("0001_sync_protocol_v1.sql")
        except ValueError as error:
            assert "SHA-256 mismatch" in str(error)
        else:
            raise AssertionError("A changed digest must prevent execution")
        rollout.reviewed_sql(rollout.STAGES["stop"])
    assert "tasks ACL before installing" in stage("pilot", success=False).stderr
    assert sql("SELECT to_regnamespace('flowstate_sync') IS NULL;") == "t"
    assert "over 2x" in stage("web-gate", "--baseline-ms", "1", "1", "1", "1",
                              "--observed-ms", "1", "1", "2.01", "1", success=False).stderr

    stage("acl")
    assert sql("SELECT has_table_privilege('anon', 'public.tasks', 'SELECT');") == "f"
    assert sql("SELECT has_table_privilege('authenticated', 'public.tasks', 'MAINTAIN');") == "f"
    assert sql("SELECT has_table_privilege('authenticated', 'public.tasks', 'UPDATE');") == "t"

    # The reviewed pilot must stop at its real 10 s lock timeout without a partial schema.
    with sp.Popen(command, stdin=sp.PIPE, stdout=sp.PIPE, text=True) as blocker:
        try:
            blocker.stdin.write("BEGIN; LOCK public.tasks IN ROW EXCLUSIVE MODE; SELECT 'ready';\n")
            blocker.stdin.flush()
            assert blocker.stdout.readline().strip() == "ready"
            waited = time.monotonic()
            failed = stage("pilot", success=False)
            elapsed = time.monotonic() - waited
            assert "lock timeout" in failed.stderr, failed.stderr
            assert 9 <= elapsed <= 15, elapsed
            assert sql("SELECT to_regnamespace('flowstate_sync') IS NULL;") == "t"
        finally:
            blocker.stdin.close()
            blocker.wait(timeout=10)

    # A sequence of individually short statements must still hit the whole-transaction limit.
    sql("CREATE TABLE public.timeout_probe (n integer);")
    short_deadline = datetime.now(timezone.utc) + timedelta(seconds=2)
    try:
        rollout.run_psql(service, b"BEGIN; INSERT INTO public.timeout_probe VALUES (1);\n"
                         + b"SELECT pg_sleep(0.45);\n" * 6 + b"COMMIT;\n", short_deadline)
    except sp.CalledProcessError:
        pass
    else:
        raise AssertionError("Expected server-side transaction timeout")
    assert "due to transaction timeout" in (root / "server.log").read_text()
    assert sql("SELECT count(*) FROM public.timeout_probe;") == "0"

    stage("pilot")
    evidence = json.loads(stage("postcheck").stdout.splitlines()[0])
    assert (evidence["tasks"], evidence["study_preferences"], evidence["journal_events"],
            evidence["pilot_accounts"]) == (2, 1, 3, 0)
    args = ("--pilot-user", A, "--control-user", B, "--baseline-ms", "1", "1", "1", "1",
            "--observed-ms", "2", "2", "2", "2")
    stage("enroll", *args[:-4], "2.01", "2", "2", "2", success=False)
    assert sql("SELECT count(*) FROM flowstate_sync.pilot_accounts;") == "0"
    stage("enroll", *args)
    assert sql("SELECT user_id FROM flowstate_sync.pilot_accounts;") == A
    stage("enroll", *args, success=False)
    stage("postcheck", success=False)
    assert "15-minute window" in stage("switch", *args, window=now - timedelta(minutes=16), success=False).stderr
    stage("switch", *args)
    assert sql("SELECT user_id FROM flowstate_sync.pilot_accounts;") == B
    stage("switch", *args, success=False)
    stage("stop", window=now - timedelta(minutes=16))
    assert sql("SELECT has_function_privilege('authenticated', "
               "'public.flowstate_sync_push_v1(jsonb)', 'EXECUTE');") == "f"
    assert sql("SELECT user_id FROM flowstate_sync.pilot_accounts;") == B
    stage("switch", "--pilot-user", B, "--control-user", A, *args[4:], success=False)
    assert sql("SELECT count(*) FROM public.tasks;") == "2"
    print("FLOW39_ROLLOUT_LIMITS_OK", flush=True)


def main():
    pg = Path(sp.check_output(["pg_config", "--bindir"], text=True).strip())
    with tempfile.TemporaryDirectory(prefix="flow39-rollout-") as directory:
        root = Path(directory)
        data = root / "data"
        ctl = [pg / "pg_ctl", "-D", data, "-w"]
        sp.run([pg / "initdb", "-D", data, "-U", "postgres", "--auth=trust", "--encoding=UTF8", "--locale=C"],
               check=True, stdout=sp.DEVNULL, timeout=30)
        sp.run([*ctl, "-l", root / "server.log", "-o",
                f"-h '' -k {root} -p 55483 -c log_min_messages=error -c logging_collector=off -c log_destination=stderr",
                "start"],
               check=True, stdout=sp.DEVNULL, timeout=30)
        try:
            check_fixture(pg, root)
        finally:
            sp.run([*ctl, "-m", "fast", "stop"], check=True, stdout=sp.DEVNULL, timeout=30)


if __name__ == "__main__":
    main()
