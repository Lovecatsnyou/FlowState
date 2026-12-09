"""Owner-operated SQL rehearsal. The Docker and GPG path is for the local encrypted vault."""
import argparse
import json
import os
from pathlib import Path
import re
import resource
import subprocess as sp
import sys
import tempfile

SUPABASE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SUPABASE))
sys.dont_write_bytecode = True
from prepare_pilot import statements

VAULT = Path("/mnt/flowstate-rehearsal")
CONTAINER = "flowstate-rehearsal-db"
DATABASE = "flowstate_rehearsal"
IMAGE_DIGEST = "sha256:97fb53376be3e4fb1a8a61421daa69dcc3bf2fa39bda3259f5245f9a455af1a9"
PG_RESTORE = "/usr/lib/postgresql/17/bin/pg_restore"
DOCKER = ["docker", "--host", "unix:///var/run/docker.sock"]
REQUIRED_TABLES = {("auth", "users"), ("public", "tasks"), ("public", "study_preferences")}
SQL = Path(__file__).with_name("verify.sql")
SOURCE_CHECK = SQL.with_name("verify_source.sql")
ROLES = (
    "anon", "authenticated", "authenticator", "service_role", "supabase_admin",
    "supabase_auth_admin", "supabase_storage_admin", "dashboard_user", "supabase_read_only_user",
)
ISOLATED_DATABASE = """
SELECT current_database() = 'flowstate_rehearsal' AND current_user = 'postgres'
   AND inet_server_addr() IS NULL AND current_setting('listen_addresses') = ''
   AND current_setting('logging_collector') = 'off'
   AND current_setting('log_destination') = 'stderr'
   AND current_setting('server_version_num') = '170012'
   AND NOT EXISTS (SELECT FROM pg_tablespace WHERE spcname NOT IN ('pg_default', 'pg_global'));
"""

EMPTY_DATABASE = """
SELECT NOT EXISTS (SELECT FROM pg_namespace
                   WHERE nspname NOT IN ('pg_catalog', 'pg_toast', 'information_schema', 'public'))
   AND NOT EXISTS (SELECT FROM pg_class WHERE relnamespace = 'public'::regnamespace)
   AND NOT EXISTS (SELECT FROM pg_proc WHERE pronamespace = 'public'::regnamespace)
   AND NOT EXISTS (SELECT FROM pg_type WHERE typnamespace = 'public'::regnamespace)
   AND NOT EXISTS (SELECT FROM pg_extension WHERE extname <> 'plpgsql');
"""


class RehearsalError(Exception):
    pass


def require(condition, message):
    if not condition:
        raise RehearsalError(message)


def probe(*cmd):
    result = sp.run(cmd, check=False, capture_output=True, text=True, timeout=30)
    require(result.returncode == 0, f"Не удалось проверить {cmd[0]}.")
    return result.stdout.strip()


def verify_vault():
    mount = json.loads(probe("findmnt", "--json", "--mountpoint", str(VAULT),
                             "--output", "TARGET,SOURCE,FSTYPE"))["filesystems"]
    require(len(mount) == 1 and mount[0]["target"] == str(VAULT)
            and mount[0]["fstype"] == "ext4", "Нужна точная точка монтирования vault ext4.")
    source = mount[0]["source"]
    require(source.startswith("/dev/") and probe("lsblk", "-dn", "-o", "TYPE", source) == "crypt",
            "Точка монтирования должна находиться на устройстве dm-crypt.")
    pgdata = VAULT / "pgdata"
    require(pgdata.is_dir() and pgdata.resolve() == pgdata
            and probe("findmnt", "-rn", "--target", str(pgdata), "-o", "TARGET") == str(VAULT),
            "Каталог PGDATA должен находиться на том же зашифрованном томе.")
    require(len(Path("/proc/swaps").read_text().splitlines()) == 1, "Требуется отсутствие swap.")


def container_pgdata(info, digests):
    host, state = info["HostConfig"], info["State"]
    mounts = info["Mounts"]
    require(info["Name"] == f"/{CONTAINER}" and state["Running"] and not state["Paused"],
            "Требуется работающий выделенный контейнер.")
    require(any(digest.rsplit("@", 1) == [name, IMAGE_DIGEST] for digest in digests
                for name in ("postgres", "docker.io/library/postgres")),
            "Digest образа PostgreSQL не совпадает с утверждённым.")
    require(host["NetworkMode"] == "none" and not host.get("PortBindings")
            and host["LogConfig"]["Type"] == "none" and host["RestartPolicy"]["Name"] == "no"
            and not host.get("Privileged") and not state.get("Restarting")
            and host.get("PidMode") != "host"
            and set(info["NetworkSettings"]["Networks"]) <= {"none"},
            "Изоляция сети, логов или перезапуска контейнера не соответствует заданию.")
    require(len(mounts) == 1 and mounts[0]["Type"] == "bind"
            and mounts[0]["Source"] == str(VAULT / "pgdata") and mounts[0]["RW"],
            "Разрешён только bind mount выделенного каталога PGDATA.")
    return mounts[0]["Destination"]


def verify_container():
    info, = json.loads(probe(*DOCKER, "container", "inspect", CONTAINER))
    digests = json.loads(probe(*DOCKER, "image", "inspect", "--format", "{{json .RepoDigests}}", info["Image"]))
    return info["Id"], container_pgdata(info, digests or [])


def restore_plan(contents):
    seen = set()
    extensions = set()
    plan = []
    for line in contents.splitlines():
        obj = re.match(r"^\d+; \d+ \d+ (TABLE DATA|TABLE) (\w+) (\w+) ", line)
        if obj:
            seen.add(tuple(obj.groups()))
        ext = re.match(r"^\d+; \d+ \d+ EXTENSION - ([\w-]+)(?: |$)", line)
        if ext:
            extensions.add(ext[1])
        require(not re.match(r"^\d+; \d+ \d+ (FOREIGN TABLE|FOREIGN DATA WRAPPER|SERVER|USER MAPPING|EVENT TRIGGER|SUBSCRIPTION|TABLESPACE)\b", line),
                "Архив содержит объект вне допустимой локальной репетиции. Проверьте TOC в vault.")
        plan.append(";" + line if re.match(r"^\d+; \d+ \d+ SCHEMA - public ", line) else line)
    require(all((kind, schema, table) in seen for schema, table in REQUIRED_TABLES
                for kind in ("TABLE", "TABLE DATA")), "В TOC отсутствует одна из обязательных таблиц или её данные.")
    return "\n".join(plan) + "\n", extensions


def verify_aggregates(counts, expected):
    for table, count in zip(("tasks", "study_preferences"), expected):
        item = counts[table]
        require(item["total"] == count,
                f"Число строк отличается от согласованных агрегатов снимка: "
                f"{table}, ожидалось {count}, получено {item['total']}.")
        require(all(value == 0 for key, value in item.items() if key != "total"),
                "Найдены несовместимые исходные записи.")
    require(counts["duplicate_task_ids"] == counts["duplicate_preferences_owners"] == 0,
            "Найдены дубликаты в восстановленных данных.")


def role_bootstrap():
    return "\n".join(f"""DO $$ BEGIN IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname='{role}')
        THEN CREATE ROLE {role} NOLOGIN NOINHERIT NOBYPASSRLS; END IF; END $$;""" for role in ROLES)


def rehearsal_sql(expected):
    migrations = {
        "-- APPLY ACL": "security/0001_tasks_client_privileges.sql",
        "-- APPLY SYNC": "0001_sync_protocol_v1.sql",
        "-- APPLY PILOT": "0002_sync_pilot_access.sql",
    }
    tasks, preferences = expected
    sql = SQL.read_text().replace("-- VERIFY SOURCE", SOURCE_CHECK.read_text()).replace(
        "-- VERIFY COUNTS",
        f"""DO $$ BEGIN
            IF (SELECT count(*) FROM public.tasks) <> {tasks}
               OR (SELECT count(*) FROM public.study_preferences) <> {preferences} THEN
                RAISE EXCEPTION 'Snapshot counts changed after read-only preflight';
            END IF;
        END $$;""",
    )
    for marker, file in migrations.items():
        require(sql.count(marker) == 1, "В локальном SQL отсутствует единственная точка вставки миграции.")
        sql = sql.replace(marker, statements(SUPABASE / file))
    return sql


class LocalRun:
    def __init__(self, path, container_id):
        self.path = path
        self.container_id = container_id
        self.log = path / "local-only.log"

    def run(self, args, phase, *, data=None, source=None, output=sp.PIPE, terminal=False):
        with self.log.open("ab") as log:
            log.write(f"\n--- {phase} ---\n".encode())
            log.flush()
            command = sp.run(args, input=data, stdin=source if data is None else None,
                             stdout=output, stderr=None if terminal else log, timeout=180, check=False)
        require(command.returncode == 0,
                f"Остановка на этапе «{phase}». Подробности только в закрытом логе vault.")
        return command.stdout.decode().strip() if output == sp.PIPE else None

    def psql(self, sql, phase, *, file=None, atomic=False):
        flags = ["--single-transaction"] if atomic else []
        args = [*DOCKER, "exec", "-i", "--user", "postgres", self.container_id,
                "psql", "-XAtqw", "-h", "/var/run/postgresql", "-U", "postgres", "-d", DATABASE,
                "-v", "ON_ERROR_STOP=1", *flags, "-f", "-"]
        return self.run(args, phase, data=None if file else sql.encode(), source=file)

    def execute(self, pgdata, expected, *, archive=None):
        self.verify_database(pgdata, empty=archive is not None)
        if archive is not None:
            self.restore(archive)
        return self.rehearse(expected)

    def verify_database(self, pgdata, *, empty):
        require(self.psql(ISOLATED_DATABASE, "проверка изоляции базы") == "t"
                and self.psql("SHOW data_directory;", "проверка каталога сервера") == pgdata,
                "Требуется локальная PostgreSQL 17.12 с Unix-сокетом и PGDATA на утверждённом bind mount.")
        if empty:
            require(self.psql(EMPTY_DATABASE, "проверка пустой базы") == "t",
                    "Для восстановления требуется пустая база. Используйте --resume для восстановленного снимка.")

    def rehearse(self, expected):
        self.psql("BEGIN READ ONLY; SET LOCAL statement_timeout = '10s';\n"
                  + SOURCE_CHECK.read_text() + "\nCOMMIT;",
                  "проверка исходной схемы, ACL, RLS и отсутствия миграций")
        audit = (SUPABASE / "audit/production_aggregates.sql").read_text()
        counts = json.loads(self.psql(audit, "сверка обезличенных агрегатов"))
        verify_aggregates(counts, expected)
        result = self.psql(rehearsal_sql(expected), "миграции, синтетические проверки и откат")
        require(result.splitlines()[-1:] == ["FLOW39_SQL_REHEARSAL_OK"], "Итоговый SQL-маркер отсутствует.")
        return counts

    def restore(self, archive):
        dump, toc, rendered = (self.path / name for name in ("archive.dump", "restore.list", "restore.sql"))
        home = self.path / "gnupg"
        home.mkdir(mode=0o700)
        # GPG uses the owner's terminal, never a secret argument or a passphrase file.
        require(sys.stdin.isatty() and sys.stderr.isatty(), "Запустите сценарий в локальном терминале.")
        os.environ["GPG_TTY"] = os.ttyname(sys.stdin.fileno())
        try:
            self.run(["gpg", "--no-options", "--homedir", home, "--no-symkey-cache", "--pinentry-mode",
                      "loopback", "--output", dump, "--decrypt", archive], "расшифровка", terminal=True)
            contents = self.run([PG_RESTORE, "--list", dump], "чтение TOC")
            plan, extensions = restore_plan(contents)
            toc.write_text(plan)
            available = set(self.psql("SELECT name FROM pg_available_extensions;", "проверка расширений").splitlines())
            require(extensions <= available, "В локальном образе не хватает расширений из TOC. Проверьте restore.list в vault.")
            self.psql(role_bootstrap(), "подготовка локальных ролей", atomic=True)
            self.run([PG_RESTORE, "--use-list", toc, "--file", rendered, dump], "подготовка SQL")
            with rendered.open("rb") as file:
                self.psql("", "атомарное восстановление", file=file, atomic=True)
        finally:
            dump.unlink(missing_ok=True)
            rendered.unlink(missing_ok=True)


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", nargs="?", type=Path, help="Локальный проверенный .dump.gpg")
    parser.add_argument("--resume", action="store_true", help="Проверить восстановленный снимок без GPG и pg_restore")
    parser.add_argument("--tasks", type=int)
    parser.add_argument("--preferences", type=int)
    options = parser.parse_args(argv)
    if options.resume == (options.archive is not None):
        parser.error("Укажите либо архив, либо --resume.")
    if options.resume and (options.tasks is None or options.preferences is None):
        parser.error("Для --resume укажите оба согласованных счётчика: --tasks и --preferences.")
    options.tasks = 21 if options.tasks is None else options.tasks
    options.preferences = 5 if options.preferences is None else options.preferences
    if options.tasks < 0 or options.preferences < 0:
        parser.error("Ожидаемые счётчики должны быть неотрицательными.")
    return options


def main():
    options = parse_args()
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    os.umask(0o077)
    try:
        verify_vault()
        container_id, pgdata = verify_container()
        archive = None
        if not options.resume:
            require(" 17." in probe(PG_RESTORE, "--version"), "Требуется установленный pg_restore 17.")
            require(options.archive.is_file() and options.archive.name.endswith(".dump.gpg"),
                    "Укажите проверенный локальный архив .dump.gpg.")
            archive = options.archive.resolve()
        work = Path(tempfile.mkdtemp(prefix="flow39-", dir=VAULT))
        os.environ["TMPDIR"] = str(work)
        os.chdir(work)
        print(f"Закрытый каталог репетиции: {work}", flush=True)
        run = LocalRun(work, container_id)
        counts = run.execute(pgdata, (options.tasks, options.preferences), archive=archive)
        print(json.dumps({"result": "FLOW39_SQL_REHEARSAL_OK", "aggregates": counts,
                          "rollback_verified": True, "auth_postgrest_verified": False}, ensure_ascii=False))
    except RehearsalError as err:
        print(str(err), file=sys.stderr)
        return 1
    except (OSError, ValueError, TypeError, KeyError, sp.TimeoutExpired):
        print("Репетиция остановлена. Проверьте локальный закрытый журнал, если он создан.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
