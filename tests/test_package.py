import hashlib
import json
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from scripts import package

REPOSITORY = "zaoangod/winc-plugin-oime-script"
TAG = "v" + package.VERSION


class RegistryTest(unittest.TestCase):
    def test_release_notes_match_only_the_exact_tag(self):
        log = "# 更新日志\n\n## 未发布\n开发中\n## v1.0.10\n其他版本\n## v1.0.1\n### 修复\n修复列号\n## v1.0.0\n首版"
        with patch.object(Path, "read_text", return_value=log):
            notes = package.release_notes("v1.0.1")
        self.assertTrue(notes.startswith("### 修复\n修复列号\n"))
        self.assertNotIn("开发中", notes)
        self.assertNotIn("其他版本", notes)
        self.assertNotIn("首版", notes)
        self.assertIn("SHA256SUMS", notes)

    def test_reject_missing_empty_or_duplicate_release_notes(self):
        for entry in ("## 未发布\n新功能", "## v1.0.1\n ", "## v1.0.1\n甲\n## v1.0.1\n乙"):
            with self.subTest(entry=entry), patch.object(Path, "read_text", return_value="# 更新日志\n" + entry):
                with self.assertRaisesRegex(ValueError, "CHANGELOG"):
                    package.release_notes("v1.0.1")

    def test_manual_packages_do_not_download_market_program(self):
        for system, command in [(None, "oime-script"), ("macos", "${plugin:dir}/bin/oime-script")]:
            content = package.plugin_file_map(system)
            plugin = json.loads(content["plugin.json"])
            self.assertNotIn("binaries", plugin["main"])
            self.assertEqual(plugin["main"]["command"], command + " winc")
            self.assertEqual("requires" in plugin, system is None)
            for item in package.process_commands(plugin):
                self.assertEqual(item["command"], command)
            self.assertEqual(content["CHANGELOG.md"], Path("CHANGELOG.md").read_bytes())
            self.assertIn("icons/ime.svg", content)
            self.assertIn("examples/format.ime", content)
            self.assertFalse(any(name.startswith(".winc-bin/") for name in content))

    def archives(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(package, "DIST", folder))
        package.write_archive(folder / f"{package.PREFIX}.zip", package.plugin_file_map())
        for target in package.TARGET_LIST:
            program = target.encode()
            package.write_archive(folder / f"oime-script-{target}.zip", {"oime-script": program}, "oime-script")
            content = package.plugin_file_map(target.split("-")[0])
            content["bin/oime-script"] = program
            package.write_archive(folder / f"{package.PREFIX}-{target}.zip", content, "bin/oime-script")
        return folder

    def test_release_uses_each_native_zip_for_its_download_record(self):
        folder = self.archives()
        package.release(TAG, REPOSITORY)
        self.assertEqual((folder / "RELEASE_NOTES.md").read_text(), package.release_notes(TAG))
        plugin = json.loads((folder / "registry/plugin.json").read_bytes())
        with patch.object(package, "MANIFEST", plugin):
            for system in (None, "macos", "linux"):
                manual = json.loads(package.plugin_file_map(system)["plugin.json"])
                self.assertNotIn("binaries", manual["main"])
        binaries = plugin["main"]["binaries"]
        self.assertEqual(set(binaries), set(package.TARGET_LIST))
        self.assertEqual(plugin["main"]["command"], "${plugin:dir}/.winc-bin/oime-script winc")
        for target, record in binaries.items():
            path = folder / f"oime-script-{target}.zip"
            url = f"https://github.com/{REPOSITORY}/releases/download/{TAG}/{path.name}"
            self.assertEqual(record["url"], url)
            self.assertEqual(record["size"], path.stat().st_size)
            self.assertEqual(record["sha256"], hashlib.sha256(path.read_bytes()).hexdigest())
        self.assertEqual(len((folder / "SHA256SUMS").read_text().splitlines()), 9)

    def test_mismatched_offline_program_blocks_registry_output(self):
        folder = self.archives()
        package.write_archive(folder / "oime-script-linux-x64.zip", {"oime-script": b"other"}, "oime-script")
        with self.assertRaisesRegex(ValueError, "Content mismatch"):
            package.release(TAG, REPOSITORY)
        self.assertFalse((folder / "registry/plugin.json").exists())


class InstallTest(unittest.TestCase):
    def setUp(self):
        folder = Path(self.enterContext(tempfile.TemporaryDirectory(prefix="Winc 安装测试 ")))
        self.root = folder / "plugins"
        self.archive = folder / "plugin.zip"
        content = {"plugin.json": b'{"id":"oime.script"}', package.BUNDLE: b"new"}
        package.write_archive(self.archive, content, package.BUNDLE)

    def test_replace_only_plugin_and_leave_no_backup(self):
        for name in ("config.json", "state.json"):
            (self.root.parent / name).write_bytes(b"unchanged")
        dest = package.install(self.archive, self.root)
        other = self.root / "oime.imc"
        other.mkdir()
        (dest / package.BUNDLE).write_bytes(b"old")
        (dest / "obsolete").touch()
        package.install(self.archive, self.root)
        self.assertEqual((dest / package.BUNDLE).read_bytes(), b"new")
        self.assertTrue((dest / package.BUNDLE).stat().st_mode & 0o100)
        self.assertFalse((dest / "obsolete").exists())
        self.assertCountEqual(self.root.iterdir(), [dest, other, self.root / ".winc-plugin-lock"])
        for name in ("config.json", "state.json"):
            self.assertEqual((self.root.parent / name).read_bytes(), b"unchanged")

    def test_restore_plugin_if_replacement_fails(self):
        dest = package.install(self.archive, self.root)
        (dest / package.BUNDLE).write_bytes(b"old")
        rename = Path.rename

        def fail_once(path, target):
            if target == dest and path.name == "new":
                raise OSError("cannot install")
            return rename(path, target)

        with patch.object(Path, "rename", fail_once), self.assertRaisesRegex(OSError, "cannot install"):
            package.install(self.archive, self.root)
        self.assertEqual((dest / package.BUNDLE).read_bytes(), b"old")

    def test_reject_link_and_unrelated_plugin(self):
        dest = package.install(self.archive, self.root)
        other = dest.rename(self.root / "other")
        dest.symlink_to(other)
        with self.assertRaises(ValueError):
            package.install(self.archive, self.root)
        self.assertTrue(dest.is_symlink())
        dest.unlink()
        other.rename(dest)
        (dest / "plugin.json").write_bytes(b'{"id":"other"}')
        with self.assertRaises(ValueError):
            package.install(self.archive, self.root)
        self.assertEqual((dest / "plugin.json").read_bytes(), b'{"id":"other"}')
