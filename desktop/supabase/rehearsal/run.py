"""Owner-operated SQL rehearsal. The Docker and GPG path is for the local encrypted vault."""
import argparse
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import re
import resource
import stat
import subprocess as sp
import sys
import tempfile
import time

SUPABASE = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(SUPABASE))
sys.dont_write_bytecode = True
from prepare_pilot import statements
from pg_archive_client import archive_tool
from rehearsal.vault import VAULT, RehearsalError, probe, require, verify_encrypted_vault, verify_vault_directory

CONTAINER = "flowstate-rehearsal-db"
DATABASE = "flowstate_rehearsal"
IMAGE_DIGEST = "sha256:97fb53376be3e4fb1a8a61421daa69dcc3bf2fa39bda3259f5245f9a455af1a9"
IMAGE = "docker.io/library/postgres@" + IMAGE_DIGEST
PGDATA = "/var/lib/postgresql/data"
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


def container_pgdata(info, digests, name=CONTAINER, directory=None):
    fresh = directory is not None
    directory = VAULT / "pgdata" if directory is None else directory
    host, state = info["HostConfig"], info["State"]
    mounts = info["Mounts"]
    require(info["Name"] == f"/{name}" and state["Running"] and not state["Paused"],
            "Требуется работающий выделенный контейнер.")
    require(any(digest.rsplit("@", 1) == [name, IMAGE_DIGEST] for digest in digests
                for name in ("postgres", "docker.io/library/postgres")),
            "Digest образа PostgreSQL не совпадает с утверждённым.")
    require(host["NetworkMode"] == "none" and not host.get("PortBindings")
            and host["LogConfig"]["Type"] == "none" and host["RestartPolicy"]["Name"] == "no"
            and not host.get("Privileged") and not state.get("Restarting")
            and host.get("PidMode") != "host" and host.get("IpcMode") != "host"
            and set(info["NetworkSettings"]["Networks"]) <= {"none"},
            "Изоляция сети, логов или перезапуска контейнера не соответствует заданию.")
    require(len(mounts) == 1 and mounts[0]["Type"] == "bind"
            and mounts[0]["Source"] == str(directory) and mounts[0]["RW"],
            "Разрешён только bind mount выделенного каталога PGDATA.")
    if fresh:
        require("Z" in mounts[0].get("Mode", "").split(",")
                and "label=disable" not in (host.get("SecurityOpt") or []),
                "Новый PGDATA должен использовать приватную метку SELinux.")
    return mounts[0]["Destination"]


def verify_container(name=CONTAINER, directory=None):
    info, = json.loads(probe(*DOCKER, "container", "inspect", name))
    digests = json.loads(probe(*DOCKER, "image", "inspect", "--format", "{{json .RepoDigests}}", info["Image"]))
    return info["Id"], container_pgdata(info, digests or [], name, directory)


@contextmanager
def fresh_container(work):
    directory = work / "pgdata"
    directory.mkdir(mode=0o700)
    verify_vault_directory(directory)
    name = f"flowstate-rehearsal-{work.name}"
    probe(*DOCKER, "image", "inspect", IMAGE)
    container_id = probe(
        *DOCKER, "create", "--name", name, "--network", "none", "--log-driver", "none",
        "--restart", "no", "--pull", "never", "--platform", "linux/amd64",
        "--volume", f"{directory}:{PGDATA}:Z", "--env", f"POSTGRES_DB={DATABASE}",
        "--env", "POSTGRES_HOST_AUTH_METHOD=trust", IMAGE,
        "-c", "listen_addresses=", "-c", "logging_collector=off", "-c", "log_destination=stderr",
    )
    (work / "container-id").write_text(container_id + "\n", encoding="utf-8")
    try:
        probe(*DOCKER, "start", container_id)
        deadline = time.monotonic() + 60
        while time.monotonic() < deadline:
            ready = sp.run([
                *DOCKER, "exec", "--user", "postgres", container_id, "sh", "-ec",
                'test "$(cat /proc/1/comm)" = postgres && pg_isready -q -h /var/run/postgresql -U postgres',
            ], stdout=sp.DEVNULL, stderr=sp.DEVNULL, timeout=5, check=False)
            if ready.returncode == 0:
                break
            time.sleep(1)
        else:
            raise RehearsalError("Новый PostgreSQL не открыл Unix-сокет за 60 секунд.")
        inspected_id, pgdata = verify_container(name, directory)
        require(inspected_id == container_id and pgdata == PGDATA, "Изменилась цель новой репетиции.")
        yield container_id, pgdata
    finally:
        stopped = sp.run([*DOCKER, "stop", "--time", "10", container_id],
                         stdout=sp.DEVNULL, stderr=sp.DEVNULL, timeout=20, check=False)
        if stopped.returncode:
            print(f"Проверьте остановку нового контейнера {name}.", file=sys.stderr)


def private_file(path, vault):
    descriptor = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    stream = os.fdopen(descriptor, "rb")
    try:
        info = os.fstat(stream.fileno())
        require(stat.S_ISREG(info.st_mode) and not info.st_mode & 0o077
                and info.st_dev == vault.stat().st_dev,
                "Файлы снимка должны быть закрытыми обычными файлами на устройстве vault.")
    except BaseException:
        stream.close()
        raise
    return stream


@contextmanager
def verified_snapshot(directory, vault=VAULT):
    verify_vault_directory(directory, vault)
    with private_file(directory / "RECOVERY_POINT.json", vault) as file:
        manifest = json.load(file)
    with private_file(directory / "flowstate.dump.sha256", vault) as file:
        checksum = re.fullmatch(rb"([0-9a-f]{64})  flowstate\.dump\n?", file.read(129))
    require(checksum is not None and checksum[1].decode() == manifest["archiveSha256"],
            "SHA-256 архива в RECOVERY_POINT и файле проверки не совпадают.")
    require(re.fullmatch(r"17\.\d+", manifest["dumpClientVersion"]), "Нужен свежий снимок от pg_dump 17.")
    with private_file(directory / "production_aggregates.json", vault) as file:
        data = file.read()
    require(hashlib.sha256(data).hexdigest() == manifest["aggregatesSha256"],
            "SHA-256 агрегатов не совпадает с точкой восстановления.")
    counts = json.loads(data)
    expected = tuple(counts[table]["total"] for table in ("tasks", "study_preferences"))
    require(all(type(count) is int and count >= 0 for count in expected), "Некорректные счётчики снимка.")
    verify_aggregates(counts, expected)
    with private_file(directory / "flowstate.dump", vault) as archive:
        digest = hashlib.sha256()
        for chunk in iter(lambda: archive.read(1024 * 1024), b""):
            digest.update(chunk)
        require(digest.hexdigest() == manifest["archiveSha256"], "SHA-256 файла flowstate.dump не совпадает.")
        archive.seek(0)
        yield archive, expected, digest.hexdigest()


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
    def __init__(self, path, container_id, pg_restore=None):
        self.path = path
        self.container_id = container_id
        self.pg_restore = pg_restore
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
        if not isinstance(archive, Path):
            self.restore_dump(archive)
            return
        dump = self.path / "archive.dump"
        home = self.path / "gnupg"
        home.mkdir(mode=0o700)
        # GPG uses the owner's terminal, never a secret argument or a passphrase file.
        require(sys.stdin.isatty() and sys.stderr.isatty(), "Запустите сценарий в локальном терминале.")
        os.environ["GPG_TTY"] = os.ttyname(sys.stdin.fileno())
        try:
            self.run(["gpg", "--no-options", "--homedir", home, "--no-symkey-cache", "--pinentry-mode",
                      "loopback", "--output", dump, "--decrypt", archive], "расшифровка", terminal=True)
            with dump.open("rb") as file:
                self.restore_dump(file)
        finally:
            dump.unlink(missing_ok=True)

    def restore_dump(self, archive):
        toc, rendered = (self.path / name for name in ("restore.list", "restore.sql"))
        try:
            contents = self.run([self.pg_restore, "--list"], "чтение TOC", source=archive)
            plan, extensions = restore_plan(contents)
            toc.write_text(plan)
            available = set(self.psql("SELECT name FROM pg_available_extensions;", "проверка расширений").splitlines())
            require(extensions <= available, "В локальном образе не хватает расширений из TOC. Проверьте restore.list в vault.")
            self.psql(role_bootstrap(), "подготовка локальных ролей", atomic=True)
            archive.seek(0)
            self.run([self.pg_restore, "--use-list", toc, "--file", rendered],
                     "подготовка SQL", source=archive)
            with rendered.open("rb") as file:
                self.psql("", "атомарное восстановление", file=file, atomic=True)
        finally:
            rendered.unlink(missing_ok=True)


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", nargs="?", type=Path, help="Локальный проверенный .dump.gpg")
    parser.add_argument("--snapshot", type=Path, help="Каталог свежей точки восстановления на vault")
    parser.add_argument("--resume", action="store_true", help="Проверить восстановленный снимок без GPG и pg_restore")
    parser.add_argument("--pg-bin", type=Path, help="каталог с pg_restore 17")
    parser.add_argument("--tasks", type=int)
    parser.add_argument("--preferences", type=int)
    options = parser.parse_args(argv)
    if sum((options.resume, options.archive is not None, options.snapshot is not None)) != 1:
        parser.error("Укажите архив, --snapshot или --resume.")
    if options.snapshot is not None and (options.tasks is not None or options.preferences is not None):
        parser.error("Для --snapshot счётчики берутся из проверенного отчёта того же снимка.")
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
        verify_encrypted_vault()
        pg_restore = None if options.resume else archive_tool("pg_restore", options.pg_bin)[0]
        if options.snapshot is not None:
            with verified_snapshot(options.snapshot.absolute()) as (archive, expected, digest):
                work = Path(tempfile.mkdtemp(prefix="flow41-", dir=VAULT))
                os.environ["TMPDIR"] = str(work)
                os.chdir(work)
                print(f"Закрытый каталог репетиции: {work}", flush=True)
                with fresh_container(work) as (container_id, pgdata):
                    counts = LocalRun(work, container_id, pg_restore).execute(pgdata, expected, archive=archive)
            result = {"snapshot_sha256": digest}
        else:
            counts = run_legacy(options, pg_restore)
            result = {}
        print(json.dumps({"result": "FLOW39_SQL_REHEARSAL_OK", "aggregates": counts,
                          "rollback_verified": True, "auth_postgrest_verified": False, **result}, ensure_ascii=False))
    except (RehearsalError, ValueError) as err:
        print(str(err), file=sys.stderr)
        return 1
    except (OSError, TypeError, KeyError, sp.TimeoutExpired):
        print("Репетиция остановлена. Проверьте локальный закрытый журнал, если он создан.", file=sys.stderr)
        return 1
    return 0


def run_legacy(options, pg_restore):
    verify_vault_directory(VAULT / "pgdata")
    container_id, pgdata = verify_container()
    archive = None
    if not options.resume:
        require(options.archive.is_file() and options.archive.name.endswith(".dump.gpg"),
                "Укажите проверенный локальный архив .dump.gpg.")
        archive = options.archive.resolve()
    work = Path(tempfile.mkdtemp(prefix="flow39-", dir=VAULT))
    os.environ["TMPDIR"] = str(work)
    os.chdir(work)
    print(f"Закрытый каталог репетиции: {work}", flush=True)
    return LocalRun(work, container_id, pg_restore).execute(
        pgdata, (options.tasks, options.preferences), archive=archive)


if __name__ == "__main__":
    sys.exit(main())
