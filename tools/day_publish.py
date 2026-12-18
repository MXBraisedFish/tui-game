"""Verify three native artifacts and optionally finalize a day draft from trusted workflow code."""

import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import zipfile

from day_build import PLATFORMS, artifact_names, canonical_relative, sha256

DAY_TAG = re.compile(r"day-(\d{4}-\d\d-\d\d)-[0-9a-f]{12}$")
MAX_INVENTORY = 8 * 1024 * 1024


def zip_digest(source, member):
    with source.open(member) as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def verify_binary_platform(path, platform):
    with path.open("rb") as binary:
        header = binary.read(64)
        if platform == "windows":
            offset = int.from_bytes(header[60:64], "little")
            valid = header[:2] == b"MZ" and 64 <= offset <= 1024 * 1024
            if valid:
                binary.seek(offset)
                valid = binary.read(6) == b"PE\0\0\x64\x86"
        elif platform == "linux":
            valid = (header[:6] == b"\x7fELF\x02\x01" and header[18:20] == b"\x3e\x00")
        else:
            valid = header[:8] == b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01"
    if not valid:
        raise ValueError(f"Executable architecture does not match {platform}: {path.name}")


def verify_archive(path, platform, sha, version, expected_binary=None, category=None):
    with zipfile.ZipFile(path) as archive:
        members = archive.infolist()
        if len(members) > 25_001:
            raise ValueError(f"Too many archive members: {path}")
        seen = set()
        for member in members:
            name = member.filename.rstrip("/")
            canonical_relative(name)
            mode = member.external_attr >> 16
            if (name.casefold() in seen or stat.S_ISLNK(mode)
                    or not (name == "resources.manifest.json" or name.split("/", 1)[0] in (
                        (category,) if category else ("tg", "tg.exe", "assets", "scripts", "system")
                    ))):
                raise ValueError(f"Unexpected archive member: {member.filename}")
            seen.add(name.casefold())
        info = archive.getinfo("resources.manifest.json")
        if info.file_size > MAX_INVENTORY:
            raise ValueError("Inventory exceeds its size limit")
        manifest = json.loads(archive.read(info))
        if (manifest["schema_version"], manifest["platform"], manifest["arch"],
                manifest["commit"], manifest["channel"], manifest["host_version"]) != (
                1, platform, PLATFORMS.get(platform, "all"), sha, "day", version):
            raise ValueError(f"Incorrect artifact metadata: {path}")
        files = manifest["files"]
        if len(files) != len(members) - 1:
            raise ValueError(f"Archive and manifest disagree: {path}")
        match = {"resources.manifest.json"}
        for entry in files:
            is_directory = entry["length"] is None
            name = canonical_relative(entry["path"]).as_posix() + ("/" if is_directory else "")
            member = archive.getinfo(name)
            if name in match:
                raise ValueError(f"Manifest entry repeated: {name}")
            match.add(name)
            if member.is_dir() != is_directory:
                raise ValueError(f"Expected directory/file differs: {name}")
            if not is_directory and (
                entry["length"] != member.file_size or not 0 <= member.file_size <= 4 * (1024 ** 3)
                or zip_digest(archive, member) != entry["sha256"]
            ):
                raise ValueError(f"File digest mismatch: {name}")
        if not category:
            exe = "tg.exe" if platform == "windows" else "tg"
            required = {"assets/", "assets/fonts/mmo.ttf", "assets/language/language_registry.json",
                        "scripts/", "scripts/game/", "scripts/screensaver/", "system/", exe}
            if not required <= match or expected_binary is None or zip_digest(archive, exe) != sha256(expected_binary):
                raise ValueError(f"Incomplete deployment: {platform}")
            if platform != "windows" and not ((archive.getinfo(exe).external_attr >> 16) & 0o111):
                raise ValueError(f"Executable permission missing: {platform}")
        elif category + "/" not in match or match == {category + "/", "resources.manifest.json"}:
            raise ValueError(f"Resource subset is empty: {category}")


def collect(artifact_root, output, sha, date, trusted_run):
    parse_day(date)
    expected_set = {}
    for platform in PLATFORMS:
        source = artifact_root / f"day-{platform}"
        summary_path = source / "verification.json"
        if summary_path.stat().st_size > MAX_INVENTORY:
            raise ValueError(f"Verification summary is too large: {platform}")
        summary = json.loads(summary_path.read_text(encoding="utf-8"))
        if (summary["sha"], summary["platform"], summary["arch"]) != (sha, platform, PLATFORMS[platform]):
            raise ValueError("Platform manifest does not match the pinned run")
        if not summary["verified_cli"] or not summary["validation"] or summary["local_only"]:
            raise ValueError(f"Native validation incomplete: {platform}")
        if platform == "linux" and not any(
            "--ignored" in command["command"] for command in summary["validation"]["checks"]
        ):
            raise ValueError("The controlled FFmpeg audio/cancel verification is missing")
        expected_set[platform] = summary

    versions = {summary["version"] for summary in expected_set.values()}
    if len(versions) != 1:
        raise ValueError("Platform version mismatch")
    version = versions.pop()
    output.mkdir(parents=True, exist_ok=False)
    results = {}
    for platform, summary in expected_set.items():
        source = artifact_root / f"day-{platform}"
        archive_name, exe_name = artifact_names(platform)
        required = [archive_name, exe_name]
        if platform == "linux":
            required.extend(["tg-assets.zip", "tg-scripts.zip"])
        if set(required) != set(summary["artifacts"]):
            raise ValueError(f"Unexpected set of release artifacts for {platform}")
        for name in required:
            artifact = source / name
            if artifact.is_symlink() or sha256(artifact) != summary["artifacts"][name]:
                raise ValueError(f"Artifact digest mismatch: {name}")
        verify_binary_platform(source / exe_name, platform)
        verify_archive(source / archive_name, platform, sha, version, source / exe_name)
        if platform == "linux":
            for category in ("assets", "scripts"):
                verify_archive(source / f"tg-{category}.zip", "all", sha, version, category=category)
        for name in required:
            shutil.copyfile(source / name, output / name)
            results[name] = summary["artifacts"][name]
    if len(results) != 8:
        raise ValueError("Expected exactly eight primary release artifacts")
    (output / "BUILD-INFO.json").write_text(json.dumps({
        "channel": "day", "date": date, "sha": sha, "version": version, "run": trusted_run,
        "platforms": expected_set,
    }, indent=2) + "\n", encoding="utf-8")
    with (output / "SHA256SUMS").open("w", encoding="utf-8", newline="\n") as checksum:
        for name in sorted([*results, "BUILD-INFO.json"]):
            checksum.write(f"{sha256(output / name)}  {name}\n")
    return results


def parse_day(day):
    return datetime.date.fromisoformat(day)


def gh(repo, arguments):
    return subprocess.check_output(["gh", *arguments, "--repo", repo], text=True)


def latest_state(releases, date, sha, run):
    tag = f"day-{date}-{sha[:12]}"
    current = None
    for release in releases:
        match = DAY_TAG.fullmatch(release["tag_name"])
        if not match or not release["prerelease"]:
            continue
        if release["tag_name"] == tag:
            if release["target_commitish"] != sha:
                raise ValueError("The existing day tag points at a different commit")
            current = release
        if release["draft"]:
            continue
        previous = re.search(r"Workflow run: (\d+)", release["body"] or "")
        if match[1] > date or match[1] == date and (
            not previous or int(previous[1]) > run
        ):
            return "superseded", current
    if current and not current["draft"]:
        return "published", current
    return "draft", current


def release_history(repo):
    pages = json.loads(subprocess.check_output([
        "gh", "api", "--paginate", "--slurp", f"repos/{repo}/releases?per_page=100",
    ], text=True))
    return [release for page in pages for release in page]


def publish(repo, output, sha, date, run):
    if os.environ.get("GITHUB_EVENT_NAME") != "schedule":
        raise RuntimeError("Only an authorized scheduled workflow can publish")
    releases = release_history(repo)
    status, current = latest_state(releases, date, sha, run)
    if status != "draft":
        print(f"Day release is {status}; no remote changes.")
        return
    tag = f"day-{date}-{sha[:12]}"
    notes = f"每日开发版，稳定性最低。\n\nDaily development build. Lowest stability.\n\nCommit: {sha}\nWorkflow run: {run}"
    if current is None:
        gh(repo, [
            "release", "create", tag, "--target", sha, "--draft", "--prerelease",
            "--latest=false", "--title", f"TUI Game day {date} ({sha[:12]})", "--notes", notes,
        ])
    assets = sorted(output.iterdir())
    # A retry may replace assets of this unpublished draft, never a published release.
    releases = release_history(repo)
    draft = next(item for item in releases if item["tag_name"] == tag and item["draft"])
    uploaded = {asset["name"]: asset for asset in draft["assets"]}
    if not uploaded.keys() <= {asset.name for asset in assets}:
        raise ValueError("The draft contains an unrelated asset")
    for path in assets:
        previous = uploaded.get(path.name)
        if previous:
            if previous["digest"] != f"sha256:{sha256(path)}" or previous["state"] != "uploaded":
                gh(repo, ["release", "upload", tag, str(path), "--clobber"])
        else:
            gh(repo, ["release", "upload", tag, str(path)])
    current = json.loads(subprocess.check_output(["gh", "api", f"repos/{repo}/releases/{draft['id']}"], text=True))
    remote = {item["name"]: item["digest"] for item in current["assets"] if item["state"] == "uploaded"}
    expected = {path.name: f"sha256:{sha256(path)}" for path in assets}
    if remote != expected:
        raise ValueError("Draft assets do not match the verified output")
    gh(repo, ["release", "edit", tag, "--draft=false", "--prerelease", "--latest=false"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--artifacts", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--sha", required=True)
    parser.add_argument("--date", required=True)
    parser.add_argument("--run", type=int, required=True)
    parser.add_argument("--publish-repo")
    args = parser.parse_args()
    if not re.fullmatch("[0-9a-f]{40}", args.sha):
        raise ValueError("Invalid pinned commit")
    collect(args.artifacts, args.output, args.sha, args.date, args.run)
    if args.publish_repo:
        publish(args.publish_repo, args.output, args.sha, args.date, args.run)


if __name__ == "__main__":
    main()
