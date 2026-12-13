"""Run a reviewed FLOW-39 stage against an explicitly selected libpq service."""

import argparse
from datetime import datetime, timedelta, timezone
import hashlib
import math
from pathlib import Path
import re
import subprocess
import sys
import time
from uuid import UUID

from prepare_pilot import render_pilot

ROOT = Path(__file__).resolve().parent
WINDOW = timedelta(minutes=15)
STAGE_LIMIT = timedelta(seconds=60)
ARTIFACTS = {
    "security/0001_tasks_client_privileges.sql": "1fabe0e5d9d1a1bf92fdd0799a1542e2e7e857954a6f4403a206a9fb18b8348d",
    "0001_sync_protocol_v1.sql": "1e6f4b5a79d78163c9fc628790403e03fc901ed386a0f11ff1cfc65078be2ea9",
    "0002_sync_pilot_access.sql": "56372384e2cfe251d1dc7ee3268057a2a6ac6a3e8d43eb0817468dd944146c10",
    "flowstate-pilot.sql": "c2ea6eb6e0a34ffef6d99bc25b9755fb435a8fc46ce79c930c80a07067103be7",
    "security/0002_stop_sync_pilot.sql": "30e87be8c6fdae57efc10f0d324be1a7f05b6de8391766da2615e8e97551fd91",
    "security/0003_enroll_sync_pilot.sql": "24a3fba3121a6da4eb85da79931745ed09f9ae5985a07e2c5ef58e7e8d8287cc",
    "security/0004_switch_sync_pilot.sql": "9761cb33fb17c05ef53399832487d7994c6c995cf5ab96662d7456a9082d7c73",
    "audit/pilot_postcheck.sql": "389caacfb41222645d148eeed5d5368e33175968e37c6fcee0f3f700000843eb",
}
STAGES = {
    "acl": "security/0001_tasks_client_privileges.sql",
    "pilot": "flowstate-pilot.sql",
    "postcheck": "audit/pilot_postcheck.sql",
    "enroll": "security/0003_enroll_sync_pilot.sql",
    "switch": "security/0004_switch_sync_pilot.sql",
    "stop": "security/0002_stop_sync_pilot.sql",
}
# Runs in the same direct PostgreSQL session, immediately before the reviewed SQL.
# Leave 250 ms for server cancellation to reach the client before its own deadline.
SESSION_LIMITS = r"""
SELECT floor(extract(epoch FROM (:'flow39_deadline'::timestamptz - clock_timestamp())) * 1000)
       - 250 AS flow39_budget_ms,
       clock_timestamp() < :'flow39_deadline'::timestamptz - interval '250 milliseconds'
           AS flow39_has_time,
       current_user = 'postgres' AND NOT pg_is_in_recovery() AS flow39_owner
\gset
\if :flow39_owner
\else
DO $$ BEGIN RAISE EXCEPTION 'Use the verified writable postgres owner service'; END $$;
\endif
\if :flow39_has_time
SELECT set_config('transaction_timeout', LEAST(:flow39_budget_ms, 59750)::text, false) AS applied_budget \gset
\else
DO $$ BEGIN RAISE EXCEPTION 'FLOW-39 execution deadline has passed on the server'; END $$;
\endif
SET lock_timeout = '10s';
SET statement_timeout = '60s';
SET application_name = 'flow39_rollout';
"""


ACL_PREREQUISITE = b"""
DO $$
BEGIN
    IF has_any_column_privilege('anon', 'public.tasks', 'SELECT, INSERT, UPDATE, REFERENCES')
       OR has_table_privilege('anon', 'public.tasks', 'DELETE, TRUNCATE, TRIGGER, MAINTAIN')
       OR has_table_privilege('authenticated', 'public.tasks', 'TRUNCATE, REFERENCES, TRIGGER, MAINTAIN')
       OR has_any_column_privilege('authenticated', 'public.tasks', 'REFERENCES')
       OR EXISTS (
           SELECT FROM unnest(ARRAY['SELECT','INSERT','UPDATE','DELETE']) AS required(privilege)
           WHERE NOT has_table_privilege('authenticated', 'public.tasks', required.privilege)
       ) THEN
        RAISE EXCEPTION 'Apply and verify the FLOW-39 tasks ACL before installing the pilot';
    END IF;
END;
$$;
"""


def reviewed_sql(name):
    data = render_pilot().encode("utf-8") if name == "flowstate-pilot.sql" else (ROOT / name).read_bytes()
    if hashlib.sha256(data).hexdigest() != ARTIFACTS[name]:
        raise ValueError(f"SHA-256 mismatch: {name}")
    return data



def stage_deadline(stage, start, now):
    if stage in {"stop", "postcheck"}:
        return now + STAGE_LIMIT
    if start is None or not start <= now < start + WINDOW:
        raise ValueError("This stage requires the approved UTC start of a currently open 15-minute window")
    return min(now + STAGE_LIMIT, start + WINDOW)


def run_psql(service, sql, deadline, variables=()):
    if not re.fullmatch(r"[A-Za-z0-9_-]+", service):
        raise ValueError("Use a named libpq service (letters, digits, underscore or hyphen)")
    budget = (deadline - datetime.now(timezone.utc)).total_seconds()
    if budget <= 0.25:
        raise ValueError("Insufficient time before the FLOW-39 execution deadline")
    command = [
        "psql", "-XAtqw", "--set=ON_ERROR_STOP=1", "--dbname", f"service={service}",
        f"--set=flow39_deadline={deadline.isoformat()}", *variables, "--file=-",
    ]
    return subprocess.run(command, input=SESSION_LIMITS.encode("utf-8") + sql,
                          check=True, timeout=budget, stdout=subprocess.PIPE).stdout


def utc_start(value):
    instant = datetime.fromisoformat(value)
    if instant.utcoffset() != timedelta(0):
        raise argparse.ArgumentTypeError("Specify the approved UTC start with Z or +00:00")
    return instant


def check_web_latency(baseline, observed):
    names = ("read", "create", "update", "delete")
    if baseline is None or observed is None or not all(
        math.isfinite(value) and value > 0 for value in (*baseline, *observed)
    ):
        raise ValueError("Provide positive finite Web timings in ms for read, create, update and delete")
    for name, before, after in zip(names, baseline, observed, strict=True):
        if after > 2 * before:
            raise ValueError(f"Web {name} is over 2x baseline ({after:g} ms vs {before:g} ms)")



def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("stage", choices=("check", "web-gate", *STAGES))
    parser.add_argument("--service", help="Verified database session service from pg_service.conf")
    parser.add_argument("--window-start", type=utc_start)
    parser.add_argument("--pilot-user", type=UUID)
    parser.add_argument("--control-user", type=UUID)
    parser.add_argument("--baseline-ms", nargs=4, type=float, metavar="MS")
    parser.add_argument("--observed-ms", nargs=4, type=float, metavar="MS")
    args = parser.parse_args()
    if args.stage in STAGES and not args.service:
        parser.error("--service is required for database stages")
    if args.stage in {"enroll", "switch"}:
        if not args.pilot_user or not args.control_user or args.pilot_user == args.control_user:
            parser.error("Provide two distinct account UUIDs")
        variables = (f"--set=pilot_user={args.pilot_user}", f"--set=control_user={args.control_user}")
    else:
        variables = ()
    try:
        if args.stage in {"enroll", "switch", "web-gate"}:
            check_web_latency(args.baseline_ms, args.observed_ms)
        if args.stage == "web-gate":
            print("FLOW39_WEB_GATE_OK")
            return 0
        if args.stage == "check":
            for name in ARTIFACTS:
                reviewed_sql(name)
            for name, digest in ARTIFACTS.items():
                print(f"{digest}  {name}")
            return 0
        sql = reviewed_sql(STAGES[args.stage])
        if args.stage == "pilot":
            reviewed_sql("0001_sync_protocol_v1.sql")
            reviewed_sql("0002_sync_pilot_access.sql")
            sql = ACL_PREREQUISITE + sql
        deadline = stage_deadline(args.stage, args.window_start, datetime.now(timezone.utc))
        start = time.monotonic()
        result = run_psql(args.service, sql, deadline, variables)
        if result.strip():
            print(result.decode("utf-8").strip())
        print(f"FLOW39_{args.stage.upper()}_OK ({time.monotonic() - start:.2f} s)")
        return 0
    except (OSError, ValueError) as error:
        print(f"FLOW39_STOP: {error}", file=sys.stderr)
    except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
        print("FLOW39_STOP: verify the last transaction in a read-only session before any retry", file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
