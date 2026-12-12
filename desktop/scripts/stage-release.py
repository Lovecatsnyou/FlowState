"""Stage versioned, checksummed GitHub Release assets from Desktop Build."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import shutil
import zipfile


PLATFORMS = {
    "x86_64-unknown-linux-gnu": ("linux", "x86_64", "Linux-x64", (".deb", ".rpm", ".AppImage")),
    "x86_64-pc-windows-msvc": ("windows", "x86_64", "Windows-x64", (".msi", "-setup.exe")),
    "x86_64-apple-darwin": ("macos", "x86_64", "macOS-Intel", (".app.zip", ".dmg")),
    "aarch64-apple-darwin": ("macos", "aarch64", "macOS-Apple-Silicon", (".app.zip", ".dmg")),
}


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def write_checksums(directory, filenames):
    checksums = [f"{sha256(directory / name)}  {name}\n" for name in sorted(filenames)]
    (directory / "SHA256SUMS").write_text("".join(checksums), encoding="utf-8")


def verify_packages(directory, info, suffixes):
    names = info["packages"]
    if len(names) != len(suffixes) or not all(
        isinstance(name, str) and re.fullmatch(r"[A-Za-z0-9._+~-]+", name) for name in names
    ):
        raise ValueError(f"Bad package list in {directory.name}")
    if any(sum(name.endswith(suffix) for name in names) != 1 for suffix in suffixes):
        raise ValueError(f"Missing or duplicate format in {directory.name}")
    if {path.name for path in directory.iterdir()} != {*names, "BUILD_INFO.json", "SHA256SUMS"}:
        raise ValueError(f"Unexpected files in {directory.name}")
    entries = (directory / "SHA256SUMS").read_text(encoding="utf-8").splitlines()
    expected = [f"{sha256(directory / name)}  {name}" for name in names]
    if sorted(entries) != sorted(expected):
        raise ValueError(f"Checksum mismatch in {directory.name}")
    return names


def stage_release(artifacts, output, commit, version, cloud_mode):
    bundles = {}
    for directory in sorted(artifacts.iterdir()):
        info = json.loads((directory / "BUILD_INFO.json").read_text(encoding="utf-8"))
        target = info["target"]
        if target not in PLATFORMS or target in bundles:
            raise ValueError(f"Unexpected or duplicate target in {directory.name}")
        os_name, arch, _, suffixes = PLATFORMS[target]
        identity = (info["product"], info["version"], info["commit"], info["cloudMode"], info["os"], info["arch"])
        if identity != ("FlowState", version, commit, cloud_mode, os_name, arch):
            raise ValueError(f"Incorrect build identity in {directory.name}")
        bundles[target] = directory, verify_packages(directory, info, suffixes)

    missing = PLATFORMS.keys() - bundles.keys()
    if cloud_mode == "production" and missing:
        raise ValueError(f"Missing production targets: {', '.join(sorted(missing))}")
    linux_target = "x86_64-unknown-linux-gnu"
    if linux_target not in bundles:
        raise ValueError("The Fedora-tested Linux artifact is required")

    output.mkdir()
    platforms = {}
    for target, (directory, names) in bundles.items():
        _, _, label, _ = PLATFORMS[target]
        archive = f"FlowState-{version}-{label}.zip"
        with zipfile.ZipFile(output / archive, "w", compression=zipfile.ZIP_DEFLATED) as bundle:
            for name in [*names, "BUILD_INFO.json", "SHA256SUMS"]:
                bundle.write(directory / name, name)
        platforms[target] = {"asset": archive, "packages": names}
    linux_directory, linux_packages = bundles[linux_target]
    rpm_name = next(name for name in linux_packages if name.endswith(".rpm"))
    shutil.copyfile(linux_directory / rpm_name, output / rpm_name)
    metadata = {
        "product": "FlowState", "version": version, "commit": commit, "cloudMode": cloud_mode,
        "platforms": platforms, "fedoraRpm": rpm_name,
    }
    (output / "BUILD_INFO.json").write_text(json.dumps(metadata, indent=2) + "\n", encoding="utf-8")
    write_checksums(output, [path.name for path in output.iterdir()])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("artifacts", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("commit")
    parser.add_argument("version")
    parser.add_argument("--cloud-mode", required=True, choices=["offline", "production"])
    args = parser.parse_args()
    if not re.fullmatch(r"[0-9a-f]{40}", args.commit) or not re.fullmatch(r"1\.0\.0-rc\.[1-9][0-9]*", args.version):
        parser.error("Expected a complete commit SHA and a 1.0.0 release candidate version")
    if args.version == "1.0.0-rc.3" and args.cloud_mode != "production":
        parser.error("RC.3 requires production packages")
    stage_release(args.artifacts, args.output, args.commit, args.version, args.cloud_mode)
