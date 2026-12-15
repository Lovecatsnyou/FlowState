"""Write the reviewed pilot migrations as one transaction, without connecting to a database."""

from pathlib import Path


def statements(migration: Path) -> str:
    lines = migration.read_text(encoding="utf-8").splitlines()
    markers = [(i, line) for i, line in enumerate(lines) if line in {"BEGIN;", "COMMIT;"}]
    if len(markers) != 2 or [line for _, line in markers] != ["BEGIN;", "COMMIT;"]:
        raise ValueError(f"{migration.name} needs exactly one transaction")
    (start, _), (end, _) = markers
    if end != len(lines) - 1 or any(line and not line.startswith("--") for line in lines[:start]):
        raise ValueError(f"Unexpected statements outside the transaction in {migration.name}")
    return "\n".join(lines[start + 1 : end]).strip()


def render_pilot() -> str:
    directory = Path(__file__).resolve().parent
    migrations = ["0001_sync_protocol_v1.sql", "0002_sync_pilot_access.sql"]
    bodies = [f"-- {name}\n{statements(directory / name)}" for name in migrations]
    return "\n\n".join(["BEGIN;", *bodies, "COMMIT;"]) + "\n"


if __name__ == "__main__":
    print(render_pilot(), end="")
