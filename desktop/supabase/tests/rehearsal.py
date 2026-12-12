"""Test the restore plan and SQL runner on a synthetic archive in a private local PostgreSQL."""
import copy
from contextlib import redirect_stderr
import hashlib
import io
import importlib.util
import json
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
from unittest.mock import patch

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
    opts = runner.parse_args(["--resume", "--tasks", "20", "--preferences", "5"])
    assert opts.resume and opts.archive is None and (opts.tasks, opts.preferences) == (20, 5)
    for args in (["--resume"], ["--resume", "--tasks", "20"], ["--resume", "--tasks", "-1", "--preferences", "5"],
                 ["archive.dump.gpg", "--resume", "--tasks", "20", "--preferences", "5"]):
        with redirect_stderr(io.StringIO()):
            try:
                runner.parse_args(args)
            except SystemExit as err:
                assert err.code == 2
            else:
                raise AssertionError("Unsafe options were accepted")
    assert runner.parse_args(["archive.dump.gpg"]).tasks == 21
    assert runner.parse_args(["--snapshot", "/mnt/new"]).snapshot == Path("/mnt/new")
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
    fresh = copy.deepcopy(container)
    directory = runner.VAULT / "flow41-test" / "pgdata"
    fresh["Name"] = "/flowstate-rehearsal-flow41-test"
    fresh["Mounts"][0].update(Source=str(directory), Mode="Z")
    assert runner.container_pgdata(fresh, digest, fresh["Name"][1:], directory) == runner.PGDATA
    fresh["Mounts"][0]["Mode"] = "z"
    expect_stop(lambda: runner.container_pgdata(fresh, digest, fresh["Name"][1:], directory))
    expect_stop(lambda: runner.restore_plan("3; 0 0 FOREIGN TABLE public unknown postgres"))
    expect_stop(lambda: runner.restore_plan("7; 0 0 TABLE public tasks postgres"))
    print("Preflight guards: digest, mounts, network, logs, restart and TOC.")


def check_snapshot_checksum():
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        counts = {"tasks": {"total": 2}, "study_preferences": {"total": 1},
                  "duplicate_task_ids": 0, "duplicate_preferences_owners": 0}
        files = {"flowstate.dump": b"synthetic test archive",
                 "production_aggregates.json": json.dumps(counts).encode()}
        digest = hashlib.sha256(files["flowstate.dump"]).hexdigest()
        files["flowstate.dump.sha256"] = f"{digest}  flowstate.dump\n".encode()
        files["RECOVERY_POINT.json"] = json.dumps({
            "archiveSha256": digest, "dumpClientVersion": "17.9",
            "aggregatesSha256": hashlib.sha256(files["production_aggregates.json"]).hexdigest(),
        }).encode()
        for name, payload in files.items():
            path = root / name
            path.write_bytes(payload)
            path.chmod(0o600)

        def inspect():
            with runner.verified_snapshot(root, root) as (archive, expected, actual):
                assert (archive.read(), expected, actual) == (files["flowstate.dump"], (2, 1), digest)

        with patch.object(runner, "verify_vault_directory"):
            inspect()
            for name in ("flowstate.dump", "production_aggregates.json", "flowstate.dump.sha256"):
                path = root / name
                path.write_bytes(b"modified")
                expect_stop(inspect)
                path.write_bytes(files[name])
            (root / "flowstate.dump").chmod(0o644)
            expect_stop(inspect)
        print("Fresh archive guard: matching checksums required; tampering and broad permissions refused.")


def check_fresh_container():
    with tempfile.TemporaryDirectory(prefix="flow41-") as tmp:
        root = Path(tmp)
        with patch.object(runner, "verify_vault_directory"), \
                patch.object(runner, "probe", side_effect=["image", "fresh-id", "fresh-id"]) as probe, \
                patch.object(runner, "verify_container", return_value=("fresh-id", runner.PGDATA)), \
                patch.object(runner.sp, "run", return_value=sp.CompletedProcess([], 0)) as run:
            with runner.fresh_container(root) as result:
                assert result == ("fresh-id", runner.PGDATA)
            create = probe.call_args_list[1].args
            assert f"{root / 'pgdata'}:{runner.PGDATA}:Z" in create
            for option, value in (("--network", "none"), ("--log-driver", "none"),
                                  ("--restart", "no"), ("--pull", "never")):
                assert create[create.index(option) + 1] == value
            assert "--privileged" not in create
            assert run.call_args.args[0][-1] == "fresh-id"
            assert (root / "pgdata").is_dir()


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
    assert psql(runner.ISOLATED_DATABASE) == "f"
    expected_guard = "t" if psql("SHOW server_version_num;") == "170012" else "f"
    assert psql(runner.ISOLATED_DATABASE, runner.DATABASE) == expected_guard
    assert psql(runner.EMPTY_DATABASE, runner.DATABASE) == "t"
    class RestoreFixture(runner.LocalRun):
        def psql(self, sql, phase, *, file=None, atomic=False):
            if file is None and not atomic:
                return psql(sql, runner.DATABASE)
            flags = ["-1"] if atomic else []
            sp.run([bindir / "psql", *socket, "-d", runner.DATABASE, "-Xq", "-v", "ON_ERROR_STOP=1",
                    *flags, "-f", "-"], stdin=file,
                   input=None if file else sql.encode(), check=True, timeout=30)

    if psql("SHOW server_version_num;").startswith("17"):
        with archive.open("rb") as file:
            RestoreFixture(root, "synthetic", str(bindir / "pg_restore")).restore(file)
    else:
        call("psql", *socket, "-d", runner.DATABASE, "-Xq", "-v", "ON_ERROR_STOP=1", "-1", "-f", rendered)
    assert psql(runner.EMPTY_DATABASE, runner.DATABASE) == "f"
    audit = (SUPABASE / "audit/production_aggregates.sql").read_text()
    assert psql("SELECT pg_get_userbyid(relowner) FROM pg_class WHERE oid = 'auth.users'::regclass;",
                runner.DATABASE) == "supabase_auth_admin"
    counts = json.loads(psql(audit, runner.DATABASE))
    runner.verify_aggregates(counts, (2, 1))
    expect_stop(lambda: runner.verify_aggregates(counts, (21, 5)))
    script = runner.rehearsal_sql((2, 1))
    try:
        psql(script.replace("SAVEPOINT synthetic_checks;", "SELECT 1 / 0;"), runner.DATABASE)
    except RuntimeError as err:
        assert "division by zero" in str(err)
    else:
        raise AssertionError("Expected failed rehearsal after applying migrations")
    assert psql("SELECT to_regnamespace('flowstate_sync') IS NULL;", runner.DATABASE) == "t"
    class FixtureRun(runner.LocalRun):
        def psql(self, sql, phase):
            try:
                return psql(sql, runner.DATABASE)
            except RuntimeError as err:
                raise runner.RehearsalError(phase) from err

        def restore(self, archive):
            raise AssertionError("Resume must never open an archive")

    fixture = FixtureRun(root, "synthetic")
    pgdata = psql("SHOW data_directory;", runner.DATABASE)
    if expected_guard == "t":
        expect_stop(lambda: fixture.execute(str(root / "wrong-pgdata"), (2, 1)))
        expect_stop(lambda: fixture.execute(pgdata, (2, 1), archive=archive))
        execute = lambda expected: fixture.execute(pgdata, expected)
    else:
        expect_stop(lambda: fixture.execute(pgdata, (2, 1)))
        execute = fixture.rehearse

    expect_stop(lambda: execute((21, 5)))
    try:
        psql(runner.rehearsal_sql((21, 5)), runner.DATABASE)
    except RuntimeError as err:
        assert "Snapshot counts changed after read-only preflight" in str(err)
    else:
        raise AssertionError("The in-transaction count guard accepted a mismatch")
    assert psql("SELECT to_regnamespace('flowstate_sync') IS NULL;", runner.DATABASE) == "t"
    for drift, revert in (
        ("CREATE SCHEMA flowstate_sync;", "DROP SCHEMA flowstate_sync;"),
        ("ALTER TABLE public.tasks DISABLE ROW LEVEL SECURITY;", "ALTER TABLE public.tasks ENABLE ROW LEVEL SECURITY;"),
        ("REVOKE TRUNCATE ON public.tasks FROM anon, PUBLIC;", "GRANT TRUNCATE ON public.tasks TO anon, PUBLIC;"),
    ):
        psql(drift, runner.DATABASE)
        expect_stop(lambda: execute((2, 1)))
        psql(revert, runner.DATABASE)

    assert execute((2, 1)) == counts
    assert json.loads(psql(audit, runner.DATABASE)) == counts
    reconciliation = (SUPABASE / "audit/production_snapshot_counts.sql").read_text()
    report = json.loads(psql(reconciliation, runner.DATABASE))
    assert set(report) == {"observed_at_utc", "tasks", "study_preferences"}
    assert report["tasks"] == 2 and report["study_preferences"] == 1
    print("Synthetic restore and resume: archive skipped, counts enforced, schema/ACL/RLS drift refused, "
          "dual-user Web CRUD, pilot, backfill, replay, RPC revoke and rollback.")


def main():
    check_guards()
    check_snapshot_checksum()
    check_fresh_container()
    bindir = Path(os.environ["FLOWSTATE_TEST_PG_BIN"]) if "FLOWSTATE_TEST_PG_BIN" in os.environ else \
        Path(sp.check_output(["pg_config", "--bindir"], text=True).strip())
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
