"""Test the release decision and artifact gates with synthetic, non-executable payloads."""

import json
from pathlib import Path
import stat
import tempfile
import unittest
from unittest.mock import patch
import zipfile

from day_build import PLATFORMS, archive, artifact_names, manifest, sha256
from day_publish import collect, latest_state, release_history

SHA = "a" * 40
DATE = "2026-12-17"
VERSION = "2.0.0"


def fake_header(platform):
    if platform == "windows":
        return b"MZ" + bytes(58) + (64).to_bytes(4, "little") + b"PE\0\0\x64\x86"
    if platform == "linux":
        return b"\x7fELF\x02\x01" + bytes(12) + b"\x3e\x00"
    return b"\xcf\xfa\xed\xfe\x0c\x00\x00\x01"


def fixture_archive(path, source, entries):
    # Mark executable permissions explicitly so the fixture behaves the same on each test OS.
    archive(path, source, entries)
    with zipfile.ZipFile(path) as original:
        items = [(member, original.read(member)) for member in original.infolist()]
    with zipfile.ZipFile(path, "w") as output:
        for member, data in items:
            if member.filename == "tg":
                member.create_system = 3
                member.external_attr = (stat.S_IFREG | 0o755) << 16
            output.writestr(member, data)


class DayReleaseTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix="tg-day-gates-")
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.artifacts = self.root / "inputs"
        for platform, arch in PLATFORMS.items():
            artifact = self.artifacts / f"day-{platform}"
            artifact.mkdir(parents=True)
            source = self.root / platform
            directories = ("assets", "scripts", "scripts/game", "scripts/screensaver", "system")
            for folder in (*directories, "assets/fonts", "assets/language"):
                (source / folder).mkdir(parents=True, exist_ok=True)
            executable = "tg.exe" if platform == "windows" else "tg"
            files = {
                executable: fake_header(platform),
                "assets/fonts/mmo.ttf": b"font fixture",
                "assets/language/language_registry.json": b"language fixture",
                "scripts/game/sample.txt": b"script fixture",
            }
            for name, payload in files.items():
                (source / name).write_bytes(payload)
            archive_name, exe_name = artifact_names(platform)
            (artifact / exe_name).write_bytes(files[executable])
            fixture_archive(artifact / archive_name, source,
                manifest(source, files, directories, platform, SHA, VERSION))
            if platform == "linux":
                for kind in ("assets", "scripts"):
                    fixture_archive(artifact / f"tg-{kind}.zip", source, manifest(
                        source, [path for path in files if path.startswith(kind + "/")],
                        [path for path in directories if path == kind or path.startswith(kind + "/")],
                        "all", SHA, VERSION))
            metadata = {
                "sha": SHA, "version": VERSION, "platform": platform, "arch": arch,
                "verified_cli": [{"command": ["tg", "check", "--strict", "--json"]}],
                "validation": {"checks": [{"command": ["cargo", "test", "--ignored"]}]},
                "local_only": False,
                "artifacts": {path.name: sha256(path) for path in artifact.iterdir()},
            }
            (artifact / "verification.json").write_text(json.dumps(metadata), encoding="utf-8")

    def verify(self, name):
        return collect(self.artifacts, self.root / name, SHA, DATE, 80)

    def test_eight_assets_and_checksums(self):
        names = self.verify("complete")
        self.assertEqual(len(names), 8)
        output = self.root / "complete"
        lines = (output / "SHA256SUMS").read_text(encoding="utf-8").splitlines()
        self.assertEqual(len(lines), 9)
        for line in lines:
            digest, name = line.split("  ", 1)
            self.assertEqual(digest, sha256(output / name))

    def test_missing_and_mutated_assets_are_rejected(self):
        executable = self.artifacts / "day-macos" / artifact_names("macos")[1]
        executable.unlink()
        with self.assertRaises(FileNotFoundError):
            self.verify("missing")
        executable.write_bytes(b"macoS")
        with self.assertRaisesRegex(ValueError, "digest mismatch"):
            self.verify("changed")

    def test_verified_artifact_cannot_be_local_only_or_mixed_commit(self):
        path = self.artifacts / "day-macos" / "verification.json"
        proof = json.loads(path.read_text(encoding="utf-8"))
        for changes in ({"local_only": True}, {"sha": "b" * 40}):
            path.write_text(json.dumps({**proof, **changes}), encoding="utf-8")
            with self.assertRaises(ValueError):
                self.verify("invalid")

    @patch("day_publish.subprocess.check_output")
    def test_release_history_includes_older_pages(self, request):
        request.return_value = '[[{"id": 2}], [{"id": 1}]]'
        self.assertEqual(release_history("owner/repo"), [{"id": 2}, {"id": 1}])
        self.assertIn("--paginate", request.call_args.args[0])
        self.assertIn("--slurp", request.call_args.args[0])

    def test_stale_run_and_republished_tag_cannot_replace_a_release(self):
        previous = {
            "tag_name": f"day-{DATE}-{SHA[:12]}", "prerelease": True, "draft": False,
            "target_commitish": SHA, "body": "Workflow run: 80",
        }
        self.assertEqual(latest_state([previous], DATE, SHA, 81)[0], "published")
        self.assertEqual(latest_state([previous], DATE, "b" * 40, 79)[0], "superseded")
        self.assertEqual(latest_state([previous], "2026-12-16", SHA, 81)[0], "superseded")
        self.assertEqual(latest_state([{**previous, "draft": True}], DATE, SHA, 80)[0], "draft")


if __name__ == "__main__":
    unittest.main()
