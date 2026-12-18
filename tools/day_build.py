"""Validate a pinned source snapshot and prepare day distributions without publishing."""

import argparse
import hashlib
import json
import os
from pathlib import Path, PurePosixPath
import re
import shutil
import stat
import subprocess
import tempfile
import time
import zipfile

PLATFORMS = {"windows": "x86_64", "linux": "x86_64", "macos": "aarch64"}
FOLDERS = ("assets", "scripts", "scripts/game", "scripts/screensaver", "system")
REPORTS = {
    "clipboard_smoke": "system clipboard",
}
SMOKE_ARGS = {"ffmpeg_smoke", "dependency_smoke", "lua_official_tetris_smoke", "video_smoke"}


def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def command(arguments, cwd, log=None, expected=0, env=None):
    start = time.monotonic()
    if log is None:
        completed = subprocess.run(arguments, cwd=cwd, env=env, check=False)
    else:
        log.parent.mkdir(parents=True, exist_ok=True)
        with log.open("wb") as stream:
            completed = subprocess.run(
                arguments, cwd=cwd, env=env, stdout=stream, stderr=subprocess.STDOUT, check=False,
            )
    if completed.returncode != expected:
        raise RuntimeError(f"{arguments!r} returned {completed.returncode}; expected {expected}; log={log}")
    return {"command": [str(arg) for arg in arguments], "seconds": round(time.monotonic() - start, 3)}


def read_command(arguments, cwd):
    return subprocess.check_output(arguments, cwd=cwd).decode("utf-8")


def canonical_relative(name):
    parts = name.split("/")
    if any(
        not part or part in {".", ".."} or any(ch in part for ch in "\\:\0")
        or part.endswith((".", " ")) or any(ord(ch) < 32 for ch in part)
        for part in parts
    ):
        raise ValueError(f"Invalid distribution path {name!r}")
    return PurePosixPath(name)


def tracked_resources(repo, sha, platform):
    system_source = "system/" + platform
    raw = subprocess.check_output(
        ["git", "ls-tree", "-r", "-z", sha, "--", "assets", "scripts", system_source], cwd=repo,
    )
    names = set()
    for entry in raw.decode("utf-8").split("\0"):
        if not entry:
            continue
        record, source = entry.split("\t", 1)
        mode, entry_type, _ = record.split()
        original = canonical_relative(source)
        if mode not in {"100644", "100755"} or entry_type != "blob":
            raise ValueError(f"Unexpected tracked resource type: {source}")
        if any(part.startswith(".") or part in {"data", "target", "temp", "tg-test"} for part in original.parts):
            continue
        if source.startswith(system_source + "/"):
            relative = "system/" + source.removeprefix(system_source + "/")
        else:
            relative = source
        if relative.lower() in names:
            raise ValueError(f"Case-conflicting resource: {relative}")
        names.add(relative.lower())
        path = repo / original
        if path.is_symlink() or not path.is_file() or not path.resolve().is_relative_to(repo):
            raise ValueError(f"Resource is absent or escapes the snapshot: {source}")
        yield path, relative


def artifact_names(platform):
    suffix = f"{platform}-{PLATFORMS[platform]}"
    return f"tg-day-{suffix}.zip", f"tg-{suffix}" + (".exe" if platform == "windows" else "")


def manifest(root, files, directories, platform, sha, version):
    return {
        "schema_version": 1, "host_version": version, "platform": platform,
        "arch": PLATFORMS.get(platform, "all"), "channel": "day", "commit": sha,
        "components": {"ffmpeg": any(name in {"system/ffmpeg.exe", "system/ffmpeg"} for name in files)},
        "files": [{"path": name, "required": True, "length": None, "sha256": None}
                  for name in sorted(directories)] + [
            {"path": name, "required": True, "length": (root / name).stat().st_size, "sha256": sha256(root / name)}
            for name in sorted(files)
        ],
    }


def archive(destination, root, inventory):
    with zipfile.ZipFile(destination, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as output:
        for entry in inventory["files"]:
            if entry["length"] is None:
                output.write(root / entry["path"], entry["path"] + "/")
            else:
                output.write(root / entry["path"], entry["path"])
        content = json.dumps(inventory, ensure_ascii=False, sort_keys=True, indent=2)
        output.writestr("resources.manifest.json", content + "\n")


def verify_deployment(root, cwd, logs, platform):
    exe = root / ("tg.exe" if platform == "windows" else "tg")
    commands = [
        (["help"], "help", 0),
        (["-v"], "version", 0),
        (["path", "assets"], "path", 0),
        (["check", "--strict", "--json"], "integrity", 0),
        (["game", "list", "--json"], "games", 0),
        (["screensaver", "list", "--json"], "screensavers", 0),
        (["check", "data", "--deep", "--json"], "data", 0),
        (["build", "game"], "noninteractive-build", 2),
    ]
    checks = [command([exe, *args], cwd, logs / (name + ".txt"), expected)
              for args, name, expected in commands]
    for kind, name in [("game", "games"), ("screensaver", "screensavers")]:
        listing = json.loads((logs / (name + ".txt")).read_text(encoding="utf-8"))
        for number, package in enumerate(listing["packages"]):
            checks.append(command([exe, kind, "check", "--id", package["id"], "--json"],
                                  cwd, logs / f"{kind}-{number}-check.txt"))
    if (root / "data").exists():
        raise RuntimeError("Read-only CLI commands created a data directory")
    reported_assets = Path((logs / "path.txt").read_text(encoding="utf-8").strip())
    if reported_assets.resolve() != (root / "assets").resolve():
        raise RuntimeError("Deployment path incorrectly depends on the current working directory")
    if platform == "windows":
        checks.append(command(
            ["pwsh", "-NoProfile", "-File", Path(__file__).resolve().with_name("check_windows_runtime.ps1"), exe],
            cwd, logs / "windows-imports.txt",
        ))
    return checks


def bundle(args):
    repo = args.repo.resolve()
    if not re.fullmatch("[0-9a-f]{40}", args.sha):
        raise ValueError("Invalid pinned commit")
    if not args.local and read_command(["git", "rev-parse", "HEAD"], repo).strip() != args.sha:
        raise ValueError("Repository does not match the pinned commit")
    directory = args.output.resolve()
    directory.mkdir(parents=True, exist_ok=True)
    output_zip, output_exe = artifact_names(args.platform)
    exe_name = "tg.exe" if args.platform == "windows" else "tg"
    with tempfile.TemporaryDirectory(prefix="tg-day-", dir=directory) as temp:
        root = Path(temp) / "deployment"
        for name in FOLDERS:
            (root / name).mkdir(parents=True, exist_ok=True)
        resources = []
        for source, relative in tracked_resources(repo, args.sha, args.platform):
            target = root / relative
            target.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source, target)
            resources.append(relative)
        shutil.copyfile(args.binary, root / exe_name)
        if args.platform != "windows":
            (root / exe_name).chmod(0o755)
        shutil.copyfile(root / exe_name, directory / output_exe)
        files = [*resources, exe_name]
        inventory = manifest(root, files, FOLDERS, args.platform, args.sha, args.version)
        archive(directory / output_zip, root, inventory)
        if args.resources:
            for category in ("assets", "scripts"):
                archive(directory / f"tg-{category}.zip", root, manifest(
                    root, [path for path in resources if path.startswith(category + "/")],
                    [path for path in FOLDERS if path == category or path.startswith(category + "/")],
                    "all", args.sha, args.version,
                ))
        unpacked = Path(temp) / "部署 校验"
        with zipfile.ZipFile(directory / output_zip) as archive_file:
            archive_file.extractall(unpacked)
            if args.platform != "windows":
                permissions = (archive_file.getinfo(exe_name).external_attr >> 16) & 0o777
                if permissions != 0o755:
                    raise RuntimeError("The archive lost executable permissions")
                (unpacked / exe_name).chmod(permissions)
        cli = verify_deployment(unpacked, repo, directory / "checks", args.platform)

    test_report = args.validation.read_text(encoding="utf-8") if args.validation else None
    summary = {
        "sha": args.sha, "platform": args.platform, "arch": PLATFORMS[args.platform],
        "version": args.version, "python": os.sys.version, "verified_cli": cli,
        "validation": json.loads(test_report) if test_report else None,
        "local_only": args.local,
        "artifacts": {file.name: sha256(file) for file in sorted(directory.iterdir()) if file.is_file()},
    }
    (directory / "verification.json").write_text(json.dumps(summary, indent=2), encoding="utf-8")


def validate(args):
    repo = args.repo.resolve()
    out = args.output.resolve()
    out.mkdir(parents=True, exist_ok=True)
    rustc = read_command(["rustc", "-Vv"], repo)
    cargo = ["cargo"]
    checks = []
    for name, invocation in [
        ("fmt", ["fmt", "--all", "--check"]),
        ("clippy", ["clippy", "--workspace", "--all-targets", "--locked", "--", "-D", "warnings"]),
        ("test", ["test", "--workspace", "--locked", "--no-fail-fast", "--", "--test-threads=1"]),
        ("release", ["build", "--release", "--locked", "--bin", "tg"]),
    ]:
        checks.append(command(cargo + invocation, repo, out / f"{name}.txt"))
    metadata = json.loads(read_command(cargo + ["metadata", "--no-deps", "--locked", "--format-version", "1"], repo))
    excluded = {"desktop_capabilities": "interactive terminal, physical input and focus, IME, audio playback, GPU"}
    for package in metadata["packages"]:
        for target in package["targets"]:
            name = target["name"]
            if "example" not in target["kind"] or not name.endswith("_smoke"):
                continue
            if name in REPORTS:
                excluded[name] = REPORTS[name]
                continue
            invocation = cargo + ["run", "--locked", "-p", package["name"], "--example", name]
            features = target.get("required-features", [])
            if features:
                invocation.extend(["--features", ",".join(features)])
            if name in SMOKE_ARGS:
                invocation.extend(["--", str(repo)])
            checks.append(command(invocation, repo, out / f"{package['name']}-{name}.txt"))
    if args.ffmpeg is not None:
        if not args.ffmpeg.is_file():
            raise FileNotFoundError(args.ffmpeg)
        env = dict(os.environ, TG_TEST_FFMPEG_PATH=str(args.ffmpeg.resolve()))
        checks.append(command(
            cargo + ["test", "--locked", "-p", "tg-service-video", "--", "--ignored", "--test-threads=1"],
            repo, out / "ffmpeg-audio-cancel.txt", env=env,
        ))
    (out / "validation.json").write_text(
        json.dumps({"rustc": rustc, "checks": checks, "uncovered": excluded}, indent=2), encoding="utf-8",
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    subparsers = parser.add_subparsers(dest="mode", required=True)
    validate_parser = subparsers.add_parser("validate")
    validate_parser.add_argument("--repo", type=Path, required=True)
    validate_parser.add_argument("--output", type=Path, required=True)
    validate_parser.add_argument("--ffmpeg", type=Path)
    bundle_parser = subparsers.add_parser("bundle")
    for name in ("repo", "binary", "output"):
        bundle_parser.add_argument(f"--{name}", type=Path, required=True)
    bundle_parser.add_argument("--validation", type=Path)
    bundle_parser.add_argument("--platform", choices=PLATFORMS, required=True)
    bundle_parser.add_argument("--sha", required=True)
    bundle_parser.add_argument("--version", required=True)
    bundle_parser.add_argument("--resources", action="store_true")
    bundle_parser.add_argument("--local", action="store_true")
    arguments = parser.parse_args()
    {"validate": validate, "bundle": bundle}[arguments.mode](arguments)


if __name__ == "__main__":
    main()
