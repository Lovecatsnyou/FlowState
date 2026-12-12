"""Select PostgreSQL 17 archive tools without replacing the system client."""

from pathlib import Path
import re
import shutil
import subprocess as sp


def archive_tool(command, directory=None):
    executable = Path(directory).resolve() / command if directory is not None else shutil.which(command)
    if executable is None:
        raise ValueError(f"{command} 17 is required; use --pg-bin to select it")
    result = sp.run([executable, "--version"], capture_output=True, text=True, timeout=10, check=False)
    version = re.match(rf"^{command} \(PostgreSQL\) (17\.\d+)(?:\s|$)", result.stdout)
    if result.returncode != 0 or not version:
        raise ValueError(f"{command} must be PostgreSQL 17; use --pg-bin to select it")
    return str(executable), version[1]
