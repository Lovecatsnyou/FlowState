"""Test the restore plan and SQL runner on a synthetic archive in a private local PostgreSQL."""
import copy
import importlib.util
import json
from pathlib import Path
import subprocess as sp
import sys
import tempfile

sys.dont_write_bytecode = True
from pilot import SCHEMA

SUPABASE = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location("owner_rehearsal", SUPABASE / "rehearsal/run.py")
runner = importlib.util.module_from_spec(spec)
spec.loader.exec_module(runner)


def expect_stop(operation):
    try:
        operation()
    except runner.RehearsalError:
        return
    raise AssertionError("Expected early stop")


def check_guards():
    container = {
        "Name": "/" + runner.CONTAINER, "State": {"Running": True, "Paused": False},
        "HostConfig": {"NetworkMode": "none", "LogConfig": {"Type": "none"}, "RestartPolicy": {"Name": "no"}},
        "NetworkSettings": {"Networks": {"none": {}}},
        "Mounts": [{"Source": str(runner.VAULT / "pgdata"), "Destination": "/var/lib/postgresql/data",
                    "Type": "bind", "RW": True}],
    }
    digest = ["postgres@" + runner.IMAGE_DIGEST]
    assert runner.container_pgdata(container, digest) == "/var/lib/postgresql/data"
    expect_stop(lambda: runner.container_pgdata(container, ["postgres@wrong"]))
    for setting, value in (("NetworkMode", "bridge"), ("LogConfig", {"Type": "json-file"}),
                           ("PortBindings", {"5432/tcp": []}), ("RestartPolicy", {"Name": "always"})):
        invalid = copy.deepcopy(container)
        invalid["HostConfig"][setting] = value
        expect_stop(lambda: runner.container_pgdata(invalid, digest))
    invalid = copy.deepcopy(container)
    invalid["Mounts"][0]["Source"] = "/tmp"
    expect_stop(lambda: runner.container_pgdata(invalid, digest))
    expect_stop(lambda: runner.restore_plan("3; 0 0 FOREIGN TABLE public unknown postgres"))
    expect_stop(lambda: runner.restore_plan("7; 0 0 TABLE public tasks postgres"))
    print("Preflight guards: digest, mounts, network, logs, restart and TOC.")


def test_archive(bindir, root):
    socket = ["-h", root, "-U", "postgres"]

    def call(command, *args, sql=None):
        opts = {"input": sql, "text": True, "capture_output": True, "timeout": 35}
        result = sp.run([bindir / command, *args], **opts)
        if result.returncode:
            raise RuntimeError(result.stderr)
        return result.stdout.strip()

    def psql(sql, db="postgres"):
        return call("psql", *socket, "-d", db, "-XAtq", "-v", "ON_ERROR_STOP=1", sql=sql)

    print(psql("SELECT version();"), flush=True)
    psql(SCHEMA)
    psql(runner.role_bootstrap())
    assert psql("SELECT NOT rolcanlogin AND NOT rolinherit AND NOT rolbypassrls FROM pg_roles "
                "WHERE rolname = 'supabase_auth_admin';") == "t"
    psql("ALTER SCHEMA auth OWNER TO supabase_auth_admin; ALTER TABLE auth.users OWNER TO supabase_auth_admin;")
    psql("REVOKE TRUNCATE ON public.tasks FROM inherited_tasks, assumable_tasks;")
    archive, toc, rendered = (root / name for name in ("model.dump", "restore.list", "restore.sql"))
    call("pg_dump", *socket, "-d", "postgres", "-Fc", "--compress=none",
         "--schema=public", "--schema=auth", "-f", archive)
    plan, extensions = runner.restore_plan(call("pg_restore", "--list", archive))
    assert not extensions
    toc.write_text(plan)
    call("pg_restore", "--use-list", toc, "--file", rendered, archive)
    call("createdb", *socket, runner.DATABASE)
    assert psql(runner.EMPTY_DATABASE) == "f"
    expected_guard = "t" if psql("SHOW server_version_num;") == "170012" else "f"
    assert psql(runner.EMPTY_DATABASE, runner.DATABASE) == expected_guard
    call("psql", *socket, "-d", runner.DATABASE, "-Xq", "-v", "ON_ERROR_STOP=1", "-1", "-f", rendered)
    assert psql(runner.EMPTY_DATABASE, runner.DATABASE) == "f"
    audit = (SUPABASE / "audit/production_aggregates.sql").read_text()
    assert psql("SELECT pg_get_userbyid(relowner) FROM pg_class WHERE oid = 'auth.users'::regclass;",
                runner.DATABASE) == "supabase_auth_admin"
    counts = json.loads(psql(audit, runner.DATABASE))
    runner.verify_aggregates(counts, (2, 1))
    expect_stop(lambda: runner.verify_aggregates(counts, (21, 5)))
    script = runner.rehearsal_sql()
    try:
        psql(script.replace("SAVEPOINT synthetic_checks;", "SELECT 1 / 0;"), runner.DATABASE)
    except RuntimeError as err:
        assert "division by zero" in str(err)
    else:
        raise AssertionError("Expected failed rehearsal after applying migrations")
    assert psql("SELECT to_regnamespace('flowstate_sync') IS NULL;", runner.DATABASE) == "t"
    assert psql(script, runner.DATABASE) == "FLOW39_SQL_REHEARSAL_OK"
    assert json.loads(psql(audit, runner.DATABASE)) == counts
    print("Synthetic restore, aggregate validation, ACL, dual-user Web CRUD and RLS, pilot, backfill, replay, RPC revoke and full rollback.")


def main():
    check_guards()
    bindir = Path(sp.check_output(["pg_config", "--bindir"], text=True).strip())
    with tempfile.TemporaryDirectory(prefix="flow39-rehearsal-test-") as directory:
        root = Path(directory)
        data = root / "pgdata"
        sp.run([bindir / "initdb", "-D", data, "--username=postgres", "--auth=trust",
                "--encoding=UTF8", "--locale=C"], check=True, stdout=sp.DEVNULL, timeout=30)
        sp.run([bindir / "pg_ctl", "-D", data, "-l", root / "server.log",
                "-o", f"-h '' -k {root}", "-w", "start"], check=True, stdout=sp.DEVNULL, timeout=30)
        try:
            test_archive(bindir, root)
        finally:
            sp.run([bindir / "pg_ctl", "-D", data, "-m", "fast", "-w", "stop"],
                   check=True, stdout=sp.DEVNULL, timeout=30)


if __name__ == "__main__":
    main()
