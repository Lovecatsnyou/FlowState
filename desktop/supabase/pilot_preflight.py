"""Owner-local preparation for FLOW-41. Database connections are read-only."""

import argparse
import hashlib
import json
import math
import os
from pathlib import Path
import re
import resource
import select
import statistics
import subprocess
import sys
from urllib.parse import parse_qs, urlsplit

from pg_archive_client import archive_tool
from rehearsal.vault import VAULT, RehearsalError, verify_encrypted_vault, verify_vault_directory
from rollout import ARTIFACTS, ROOT, reviewed_sql

AUDITS = ("production_metadata", "production_aggregates", "tasks_privilege_sources")
PROJECT_HOST = "vmrraxukhbhqbhffjazz.supabase.co"
WEB_OPERATIONS = {"GET": "read", "POST": "create", "PATCH": "update", "DELETE": "delete"}


def audit_body(name):
    lines = (ROOT / "audit" / f"{name}.sql").read_text(encoding="utf-8").splitlines()
    start = next(i for i, line in enumerate(lines) if not line.startswith("--"))
    if lines[start] not in {"BEGIN READ ONLY;", "BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;"} or lines[-1] != "COMMIT;":
        raise ValueError(f"Unexpected transaction wrapper in {name}")
    return "\n".join(lines[start + 1:-1]) + "\n"


def snapshot(destination, service, pg_bin=None):
    if not re.fullmatch(r"[A-Za-z0-9_-]+", service):
        raise ValueError("Use a named libpq service")
    if destination.resolve().is_relative_to(ROOT.parents[1]):
        raise ValueError("Choose a new directory outside the repository on the owner's encrypted volume")
    pg_dump, client_version = archive_tool("pg_dump", pg_bin)
    pg_restore, _ = archive_tool("pg_restore", pg_bin)
    for name in ARTIFACTS:
        reviewed_sql(name)
    audits = "".join(map(audit_body, AUDITS))
    destination.mkdir(mode=0o700)
    connection = f"service={service} sslmode=verify-full connect_timeout=10 options='-c default_transaction_read_only=on'"
    archive = destination / "flowstate.dump"
    partial = destination / "flowstate.dump.partial"
    with (destination / "private.log").open("xb") as log:
        command = ["psql", "-XAtqw", "-v", "ON_ERROR_STOP=1", "-d", connection]
        with subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=log, text=True, encoding="utf-8") as keeper:
            try:
                keeper.stdin.write("""
BEGIN ISOLATION LEVEL REPEATABLE READ READ ONLY;
SET LOCAL idle_in_transaction_session_timeout = '6min';
SELECT jsonb_build_object(
  'snapshot', pg_export_snapshot(),
  'capturedAt', to_char(transaction_timestamp() AT TIME ZONE 'UTC', 'YYYY-MM-DD"T"HH24:MI:SS.US"Z"'),
  'serverVersion', current_setting('server_version'),
  'tls', (SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid())
);
""")
                keeper.stdin.flush()
                if not select.select([keeper.stdout], [], [], 25)[0]:
                    raise ValueError("Timed out starting the read-only snapshot")
                line = keeper.stdout.readline()
                if not line:
                    raise ValueError("Unable to export the snapshot; inspect the private log")
                manifest = json.loads(line)
                if manifest.pop("tls") is not True:
                    raise ValueError("The selected libpq service must connect over TLS")
                snapshot_id = manifest.pop("snapshot")
                if not re.fullmatch(r"[0-9A-Fa-f]+-[0-9A-Fa-f]+-[0-9]+", snapshot_id):
                    raise ValueError("Invalid PostgreSQL snapshot identifier")
                subprocess.run([pg_dump, "--no-password", "--dbname", connection,
                                "--format=custom", "--schema=public", "--schema=auth",
                                f"--snapshot={snapshot_id}", f"--file={partial}"],
                               check=True, stderr=log, timeout=300)
                stdout, _ = keeper.communicate(audits + "COMMIT;\n", timeout=60)
                if keeper.returncode:
                    raise ValueError("Read-only audit failed; inspect the private log")
            finally:
                if keeper.poll() is None:
                    keeper.kill()
        contents = subprocess.check_output([pg_restore, "--list", partial],
                                           stderr=log, text=True, encoding="utf-8", timeout=30)

    reports = list(map(json.loads, stdout.splitlines()))
    if len(reports) != len(AUDITS):
        raise ValueError("The same-snapshot audit did not return all reports")
    for schema, table in (("auth", "users"), ("public", "tasks"), ("public", "study_preferences")):
        for kind in ("TABLE", "TABLE DATA"):
            if not re.search(rf"^\d+; \d+ \d+ {kind} {schema} {table} ", contents, re.MULTILINE):
                raise ValueError(f"Archive TOC is missing {kind} {schema}.{table}")
    for name, report in zip(AUDITS, reports, strict=True):
        data = (json.dumps(report, indent=2) + "\n").encode("utf-8")
        (destination / f"{name}.json").write_bytes(data)
        if name == "production_aggregates":
            manifest["aggregatesSha256"] = hashlib.sha256(data).hexdigest()
    (destination / "flowstate.contents").write_text(contents, encoding="utf-8")
    digest = hashlib.sha256()
    with partial.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    manifest["archiveSha256"] = digest.hexdigest()
    manifest["dumpClientVersion"] = client_version
    partial.rename(archive)
    (destination / "flowstate.dump.sha256").write_text(
        f"{manifest['archiveSha256']}  {archive.name}\n", encoding="utf-8")
    (destination / "RECOVERY_POINT.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    print(json.dumps(manifest, indent=2))


def baseline(har, web_origin):
    web = urlsplit(web_origin)
    if web.scheme not in {"http", "https"} or web.hostname not in {"localhost", "127.0.0.1", "::1"} or \
            web.path not in {"", "/"} or any((web.username, web.password, web.query, web.fragment)):
        raise ValueError("Use the local Web origin, for example http://127.0.0.1:3000")
    samples = {op: [] for op in WEB_OPERATIONS.values()}
    for entry in json.loads(har.read_text(encoding="utf-8"))["log"]["entries"]:
        request = entry["request"]
        url = urlsplit(request["url"])
        method = request["method"]
        if method == "GET":
            matched = (url.scheme, url.netloc, url.path) == (web.scheme, web.netloc, "/tasks") and \
                "_rsc" not in parse_qs(url.query, keep_blank_values=True)
        else:
            matched = method in {"POST", "PATCH", "DELETE"} and \
                (url.scheme, url.netloc, url.path) == ("https", PROJECT_HOST, "/rest/v1/tasks")
        if not matched:
            continue
        if not 200 <= entry["response"]["status"] < 300:
            raise ValueError(f"Failed {WEB_OPERATIONS[method]} request in capture")
        elapsed = entry["time"]
        if not isinstance(elapsed, (int, float)) or isinstance(elapsed, bool) or not math.isfinite(elapsed) or elapsed <= 0:
            raise ValueError(f"Invalid timing for {WEB_OPERATIONS[method]}")
        samples[WEB_OPERATIONS[method]].append(elapsed)
    if missing := [name for name, times in samples.items() if not times]:
        raise ValueError(f"Missing CRUD timings: {', '.join(missing)}")
    return {name: {"samples": len(times), "medianMs": statistics.median(times)} for name, times in samples.items()}


def main():
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    recovery = commands.add_parser("snapshot", help="make a read-only audit and recovery point from one PostgreSQL snapshot")
    recovery.add_argument("destination", type=Path)
    recovery.add_argument("--service", default="flowstate-production-readonly")
    recovery.add_argument("--pg-bin", type=Path, help="directory containing pg_dump and pg_restore 17")
    timings = commands.add_parser("baseline", help="summarize a local browser capture without printing requests or credentials")
    timings.add_argument("har", type=Path)
    timings.add_argument("--web-origin", default="http://127.0.0.1:3000")
    args = parser.parse_args()
    try:
        if args.command == "snapshot":
            resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
            destination = args.destination.absolute()
            verify_encrypted_vault()
            verify_vault_directory(destination.parent, VAULT)
            snapshot(destination, args.service, args.pg_bin)
        else:
            result = baseline(args.har, args.web_origin)
            print(json.dumps(result, indent=2))
            print("--baseline-ms", *(data["medianMs"] for data in result.values()))
    except (KeyError, TypeError, json.JSONDecodeError, subprocess.SubprocessError, OSError):
        print("FLOW41_PREFLIGHT_ERROR: check local tools, input format and any private snapshot log", file=sys.stderr)
        return 1
    except (RehearsalError, ValueError) as error:
        print(f"FLOW41_PREFLIGHT_ERROR: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
