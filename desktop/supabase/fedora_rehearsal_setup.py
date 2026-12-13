"""Prepare Fedora archive clients and owner-local libpq services without connecting."""

import argparse
import getpass
import os
from pathlib import Path
import platform
import re
import resource
import subprocess as sp
import sys
import tempfile
import warnings

from pg_archive_client import archive_tool
from rehearsal.run import IMAGE

PROJECT = "vmrraxukhbhqbhffjazz"
CLIENT_PACKAGES = ("postgresql17", "postgresql17-private-libs")


def pg_clients(destination):
    if platform.machine() != "x86_64" or "ID=fedora" not in Path("/etc/os-release").read_text().splitlines():
        raise ValueError("This installer is for Fedora x86_64")
    if not destination.exists():
        destination.parent.mkdir(parents=True, exist_ok=True)
        with tempfile.TemporaryDirectory(prefix=".pg17-", dir=destination.parent) as tmp:
            scratch = Path(tmp)
            sp.run(["dnf", f"--setopt=logdir={scratch}", "download", f"--destdir={scratch}",
                    *(f"{package}.x86_64" for package in CLIENT_PACKAGES)], check=True, timeout=240)
            root = scratch / "root"
            root.mkdir()
            for package in CLIENT_PACKAGES:
                candidates = [path for path in scratch.glob(f"{package}-*.rpm")
                              if re.fullmatch(rf"{package}-17\..*\.x86_64\.rpm", path.name)]
                if len(candidates) != 1:
                    raise ValueError(f"Expected one Fedora x86_64 RPM for {package}")
                rpm = candidates[0]
                signature = sp.check_output(["rpmkeys", "--checksig", rpm], text=True, timeout=10)
                if not re.search(r"\bsignatures OK\s*$", signature):
                    raise ValueError(f"RPM signature was not verified for {package}")
                with sp.Popen(["rpm2cpio", rpm], stdout=sp.PIPE) as extractor:
                    sp.run(["cpio", "-idm", "--quiet", "--no-absolute-filenames"],
                           cwd=root, stdin=extractor.stdout, check=True, timeout=45)
                    extractor.stdout.close()
                    if extractor.wait(timeout=10):
                        raise ValueError(f"Cannot extract {package}")
            wrappers = root / "bin"
            wrappers.mkdir()
            for command in ("pg_dump", "pg_restore"):
                wrapper = wrappers / command
                wrapper.write_text(
                    '#!/bin/sh\nset -eu\n'
                    'root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd -P)\n'
                    f'exec env LD_LIBRARY_PATH="$root/usr/lib64" "$root/usr/bin/{command}" "$@"\n',
                    encoding="utf-8")
                wrapper.chmod(0o700)
                archive_tool(command, wrappers)
            root.rename(destination)
    return {command: archive_tool(command, destination / "bin")[1] for command in ("pg_dump", "pg_restore")}


def service_text(host, ca, passfile):
    direct = host == f"db.{PROJECT}.supabase.co"
    if not direct and not re.fullmatch(r"[a-z0-9-]+\.pooler\.supabase\.com", host):
        raise ValueError("Use the Direct or Session pooler hostname shown for this Supabase project")
    if not ca.is_file() or any(c in str(ca) + str(passfile) for c in "\r\n"):
        raise ValueError("Provide the local CA file and paths without line breaks")
    user = "postgres" if direct else f"postgres.{PROJECT}"
    common = (f"host={host}\nport=5432\ndbname=postgres\nuser={user}\n"
              f"sslmode=verify-full\nsslrootcert={ca}\npassfile={passfile}\nconnect_timeout=10\n")
    return ("[flowstate-production-readonly]\n" + common + "options=-c default_transaction_read_only=on\n\n"
            "[flowstate-production-owner]\n" + common), user


def make_services(home, host, ca):
    service, passfile = home / ".pg_service.conf", home / ".pgpass"
    config, user = service_text(host, ca, passfile)
    if service.exists() or passfile.exists() or service.is_symlink() or passfile.is_symlink():
        raise ValueError("The standard libpq files already exist; review them locally before editing")
    if not sys.stdin.isatty() or not sys.stderr.isatty():
        raise ValueError("Enter the password in a local terminal")
    with warnings.catch_warnings():
        warnings.simplefilter("error", getpass.GetPassWarning)
        try:
            password = getpass.getpass("Пароль PostgreSQL для выбранного подключения: ")
        except getpass.GetPassWarning as error:
            raise ValueError("This terminal cannot hide password input") from error
    if not password or any(char in password for char in "\r\n\0"):
        raise ValueError("A nonempty password without line breaks is required")
    escaped = password.replace("\\", "\\\\").replace(":", "\\:")
    with passfile.open("x", encoding="utf-8") as file:
        file.write(f"{host}:5432:postgres:{user}:{escaped}\n")
    try:
        with service.open("x", encoding="utf-8") as file:
            file.write(config)
    except OSError:
        passfile.unlink()
        raise
    print("Два локальных libpq service созданы с TLS verify-full. Подключение не выполнялось.")


def main():
    os.umask(0o077)
    home = Path.home()
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    clients = commands.add_parser("clients")
    clients.add_argument("--directory", type=Path, default=home / ".local/share/flowstate/pg17")
    services = commands.add_parser("services")
    services.add_argument("--host", default=f"db.{PROJECT}.supabase.co",
                          help="Direct or Session pooler host; both services use port 5432")
    services.add_argument("--ca", type=Path, required=True)
    commands.add_parser("image", help="print the pinned rehearsal image for docker pull")
    options = parser.parse_args()
    try:
        if options.command == "clients":
            destination = options.directory.absolute()
            versions = pg_clients(destination)
            print(f"{destination / 'bin'} ({versions})")
        elif options.command == "services":
            resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
            make_services(home, options.host, options.ca.resolve())
        else:
            print(IMAGE)
    except (ValueError, OSError, sp.SubprocessError) as error:
        print(error, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
