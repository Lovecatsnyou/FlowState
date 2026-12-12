"""Shared encrypted-volume and swap checks for owner-operated tools."""

import json
from pathlib import Path
import subprocess as sp

VAULT = Path("/mnt/flowstate-rehearsal")


class RehearsalError(Exception):
    pass


def require(condition, message):
    if not condition:
        raise RehearsalError(message)


def probe(*cmd):
    result = sp.run(cmd, check=False, capture_output=True, text=True, timeout=30)
    require(result.returncode == 0, f"Не удалось проверить {cmd[0]}.")
    return result.stdout.strip()


def verify_encrypted_vault(vault=VAULT):
    mount = json.loads(probe("findmnt", "--json", "--mountpoint", str(vault),
                            "--output", "TARGET,SOURCE,FSTYPE"))["filesystems"]
    require(len(mount) == 1 and mount[0]["target"] == str(vault)
            and mount[0]["fstype"] == "ext4", "Нужна точная точка монтирования vault ext4.")
    source = mount[0]["source"]
    require(source.startswith("/dev/") and probe("lsblk", "-dn", "-o", "TYPE", source) == "crypt",
            "Точка монтирования должна находиться на устройстве dm-crypt.")
    require(len(Path("/proc/swaps").read_text().splitlines()) == 1,
            "Требуется отсутствие swap, включая zram. Сценарий не меняет swap.")


def verify_vault_directory(path, vault=VAULT):
    require(path.is_dir() and path.resolve() == path and path.is_relative_to(vault)
            and probe("findmnt", "-rn", "--target", str(path), "-o", "TARGET") == str(vault),
            "Каталог должен находиться на том же зашифрованном томе без симлинков.")
