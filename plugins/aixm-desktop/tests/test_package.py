"""Verify the per-platform release archives, permissions, completeness and version checks.

From opengeos/rustgis-rust-process-plugin-template's tests/test_package.py (MIT), for this
plugin's folder in the workspace and the notices its packages carry.
"""

import contextlib
import importlib.util
import io
import json
import os
import tempfile
import types
import unittest
import zipfile
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parent.parent
REPO = ROOT.parent.parent
SPEC = importlib.util.spec_from_file_location("package", ROOT / "scripts/package.py")
PACKAGE = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(PACKAGE)
NOTICES = ["LICENSE", "NOTICE", "THIRD-PARTY-LICENSES"]
# The fake Windows executables of the static runtime check's tests.
FIXTURES_SPEC = importlib.util.spec_from_file_location("test_static_runtime", ROOT / "tests/test_static_runtime.py")
FIXTURES = importlib.util.module_from_spec(FIXTURES_SPEC)
FIXTURES_SPEC.loader.exec_module(FIXTURES)


@contextlib.contextmanager
def outside_ci(**env):
    """The environment with `env` set and CI's variables taken out, for a test that runs
    package.py with --offline: package.py refuses --offline when CI or GITHUB_ACTIONS is set, so
    without this the test would stop at that refusal on CI's runners and pass only on a laptop."""
    with patch.dict(os.environ, env):
        for name in ("CI", "GITHUB_ACTIONS"):
            os.environ.pop(name, None)
        yield


class PackageTests(unittest.TestCase):
    """Exercise packaging independently of native compiler availability."""

    def setUp(self):
        """Create a disposable workspace and one executable per release platform."""
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.repo = Path(self.temp.name)
        self.root = self.repo / "plugins" / "aixm-desktop"
        self.root.mkdir(parents=True)
        for name in ("plugin.json", "Cargo.toml", "THIRD-PARTY-LICENSES"):
            (self.root / name).write_bytes((ROOT / name).read_bytes())
        for name in ("LICENSE", "NOTICE"):
            (self.repo / name).write_bytes((REPO / name).read_bytes())
        self.binaries = self.repo / "binaries"
        for platform, name in PACKAGE.PLATFORMS.items():
            target = self.binaries / platform / name
            target.parent.mkdir(parents=True)
            target.write_bytes(f"example {platform} binary".encode())

    def test_release_is_reproducible_with_a_package_per_platform(self):
        """A release has one package per platform, each with only its own executable and the notices."""
        platforms = list(PACKAGE.PLATFORMS)
        with patch.dict(os.environ, {"GITHUB_REPOSITORY": "owner/example"}):
            archives, entry = PACKAGE.package(self.root, self.binaries, platforms, "v0.1.0")
            first = [a.read_bytes() for a in archives]
            PACKAGE.package(self.root, self.binaries, platforms, "v0.1.0")
            self.assertEqual(first, [a.read_bytes() for a in archives])
            registry = json.loads(entry.read_text())
        self.assertEqual(entry, self.repo / "dist" / "aixm-desktop.json")
        self.assertEqual(set(registry["source"]), set(platforms))
        self.assertEqual(registry["categories"], ["Data"])
        shared = []
        for platform, archive in zip(platforms, archives):
            self.assertEqual(archive.name, f"aixm-desktop-0.1.0-{platform}.rgplugin")
            source = registry["source"][platform]
            self.assertEqual(source["url"], f"https://github.com/owner/example/releases/download/v0.1.0/{archive.name}")
            self.assertEqual(source["sha256"], PACKAGE.hashlib.sha256(archive.read_bytes()).hexdigest())
            with zipfile.ZipFile(archive) as zipped:
                manifest = json.loads(zipped.read("plugin.json"))
                program = f"bin/{platform}/{PACKAGE.PLATFORMS[platform]}"
                self.assertEqual(manifest.pop("run"), {platform: [program]})
                self.assertEqual(sorted(zipped.namelist()), sorted(["plugin.json", program, *NOTICES]))
                self.assertEqual(zipped.getinfo(program).external_attr >> 16, 0o100755)
                self.assertEqual(zipped.getinfo(program).create_system, 3)
                self.assertEqual(zipped.read(program), f"example {platform} binary".encode())
                self.assertEqual(zipped.read("NOTICE"), (REPO / "NOTICE").read_bytes())
                self.assertEqual(zipped.read("THIRD-PARTY-LICENSES"), (ROOT / "THIRD-PARTY-LICENSES").read_bytes())
                shared.append(manifest)
        # One plugin: the registry refuses packages whose plugin.json differs beyond `run`.
        self.assertTrue(all(m == shared[0] for m in shared))

    def test_development_folder_is_the_staged_platform(self):
        """dist/<id>/ holds one platform's files, the one asked for."""
        platforms = list(PACKAGE.PLATFORMS)
        with patch.dict(os.environ, {"GITHUB_REPOSITORY": "owner/example"}):
            PACKAGE.package(self.root, self.binaries, platforms, stage="windows")
            (self.repo / "dist/aixm-desktop/state.json").write_text("kept")
            PACKAGE.package(self.root, self.binaries, platforms, stage="macos")
        folder = self.repo / "dist/aixm-desktop"
        self.assertEqual(json.loads((folder / "plugin.json").read_text())["run"], {"macos": ["bin/macos/plugin"]})
        self.assertEqual(sorted(p.name for p in (folder / "bin").iterdir()), ["macos"])
        # A file the plugin keeps in its folder survives repackaging.
        self.assertEqual((folder / "state.json").read_text(), "kept")

    def test_an_oversized_package_writes_nothing(self):
        """A platform over the size limit fails the release before any file is written."""
        real = PACKAGE.archive

        def limited(files):
            if "bin/windows/plugin.exe" in files:
                raise ValueError("package exceeds the registry's 64 MiB limit")
            return real(files)

        with patch.object(PACKAGE, "archive", limited), self.assertRaisesRegex(ValueError, "64 MiB"):
            PACKAGE.package(self.root, self.binaries, list(PACKAGE.PLATFORMS))
        self.assertFalse((self.repo / "dist").exists())

    def test_a_package_failing_the_registrys_checks_writes_nothing(self):
        """The registry's checks run on every package before anything is written."""
        checked = []
        checks = types.SimpleNamespace(problems=[], CATEGORIES={"Data"})

        def problem(msg):
            checks.problems.append(msg)

        def read_package(data, where):
            with zipfile.ZipFile(PACKAGE.io.BytesIO(data)) as z:
                return json.loads(z.read("plugin.json")), b""

        def check_process(data, manifest, where):
            checked.append(where)
            if "windows" in where:
                problem(f"{where}: bad")

        checks.problem = problem
        checks.read_package = read_package
        checks.check_manifest = checks.check_tab = checks.check_panel = lambda m, where: None
        checks.check_process = check_process
        checks.runs_on = lambda m, platform: platform in m["run"]
        with self.assertRaisesRegex(ValueError, "registry's checks failed:\naixm-desktop \\(windows\\): bad"):
            PACKAGE.package(self.root, self.binaries, list(PACKAGE.PLATFORMS), checks=checks)
        self.assertEqual(checked, [f"aixm-desktop ({p})" for p in PACKAGE.PLATFORMS])
        self.assertFalse((self.repo / "dist").exists())
        self.assertEqual(checks.problems, [])

    def test_local_package_only_advertises_available_platform(self):
        """A development package does not claim binaries for other systems."""
        archives, entry = PACKAGE.package(self.root, self.binaries, ["linux"])
        self.assertEqual([a.name for a in archives], ["aixm-desktop-0.1.0-linux.rgplugin"])
        # No registry entry: one for a platform alone would name release URLs that don't exist.
        self.assertIsNone(entry)
        self.assertFalse((self.repo / "dist/aixm-desktop.json").exists())
        with zipfile.ZipFile(archives[0]) as zipped:
            self.assertEqual(json.loads(zipped.read("plugin.json"))["run"], {"linux": ["bin/linux/plugin"]})
            self.assertNotIn("bin/windows/plugin.exe", zipped.namelist())

    def test_a_local_package_removes_an_earlier_registry_entry(self):
        """An entry left from packaging every platform isn't kept beside packages it doesn't name."""
        with patch.dict(os.environ, {"GITHUB_REPOSITORY": "owner/example"}):
            _, entry = PACKAGE.package(self.root, self.binaries, list(PACKAGE.PLATFORMS))
            self.assertTrue(entry.is_file())
            _, again = PACKAGE.package(self.root, self.binaries, ["macos"])
        self.assertIsNone(again)
        self.assertFalse(entry.exists())

    def test_a_tag_without_binaries_is_refused_before_building(self):
        """--tag needs CI's executables: it says so before cargo runs."""
        with (
            patch.object(PACKAGE.sys, "argv", ["package.py", "--tag", "v0.1.0"]),
            patch.object(PACKAGE.subprocess, "run") as cargo,
        ):
            self.assertEqual(PACKAGE.main(), 1)
        cargo.assert_not_called()

    def test_cargo_target_is_cargo_target_dir_when_set_and_not_empty(self):
        """An empty CARGO_TARGET_DIR is unset; a relative one is the repository's."""
        for value, want in (("", self.repo / "target"), ("out", self.repo / "out"), (self.temp.name, self.repo)):
            with patch.dict(os.environ, {"CARGO_TARGET_DIR": value}):
                self.assertEqual(PACKAGE.cargo_target(self.repo), want, value)
        with patch.dict(os.environ):
            os.environ.pop("CARGO_TARGET_DIR", None)
            self.assertEqual(PACKAGE.cargo_target(self.repo), self.repo / "target")

    def test_missing_platform_binary_is_rejected(self):
        """An incomplete release fails instead of silently publishing one platform."""
        (self.binaries / "windows/plugin.exe").unlink()
        with self.assertRaisesRegex(ValueError, "missing or empty windows"):
            PACKAGE.package(self.root, self.binaries, list(PACKAGE.PLATFORMS))
        self.assertFalse((self.repo / "dist").exists())

    def test_tag_and_cargo_versions_must_match_manifest(self):
        """A release cannot publish a mismatched tag or Cargo package version."""
        with self.assertRaisesRegex(ValueError, "release tag"):
            PACKAGE.package(self.root, self.binaries, ["linux"], "v9.9.9")
        cargo = self.root / "Cargo.toml"
        cargo.write_text(cargo.read_text().replace('version = "0.1.0"', 'version = "0.2.0"'))
        with self.assertRaisesRegex(ValueError, "versions must match"):
            PACKAGE.package(self.root, self.binaries, ["linux"])


    def test_a_windows_build_adds_the_static_c_runtime_to_rustflags(self):
        """RUSTFLAGS, when set, replaces .cargo/config.toml's flags: the Windows build adds the static
        C runtime to them, as CI does, and other platforms' builds are left as they are."""
        self.assertEqual(PACKAGE.build_environment("windows", {})["RUSTFLAGS"], "-C target-feature=+crt-static")
        self.assertEqual(
            PACKAGE.build_environment("windows", {"RUSTFLAGS": "-D warnings"})["RUSTFLAGS"], "-D warnings -C target-feature=+crt-static"
        )
        self.assertEqual(PACKAGE.build_environment("linux", {"PATH": "p"}), {"PATH": "p"})

    def test_an_executable_importing_the_visual_cpp_runtime_is_refused(self):
        """The check CI runs on plugin.exe, run on the one packaged: a Visual C++ runtime import,
        plain or delay-loaded, fails it."""
        exe = self.repo / "plugin.exe"
        exe.write_bytes(FIXTURES.executable(["KERNEL32.dll"], []))
        PACKAGE.check_static_runtime(exe)
        for imports, delayed in ((["KERNEL32.dll", "VCRUNTIME140.dll"], []), (["KERNEL32.dll"], ["msvcp140.dll"])):
            exe.write_bytes(FIXTURES.executable(imports, delayed))
            with self.assertRaisesRegex(ValueError, "Visual C\\+\\+ Redistributable"):
                PACKAGE.check_static_runtime(exe)
        exe.write_bytes(b"\x7fELF")
        with self.assertRaisesRegex(ValueError, "no MZ header"):
            PACKAGE.check_static_runtime(exe)

    def test_a_windows_build_needing_the_visual_cpp_runtime_isnt_packaged(self):
        """Built on Windows with the static runtime asked for, a plugin.exe that still imports
        vcruntime stops the packaging before anything is packaged."""
        built = self.repo / "target" / "release" / "plugin.exe"

        def cargo(args, cwd, check, env):
            self.assertIn("-C target-feature=+crt-static", env["RUSTFLAGS"])
            built.parent.mkdir(parents=True, exist_ok=True)
            built.write_bytes(FIXTURES.executable(["KERNEL32.dll", "VCRUNTIME140.dll"], []))

        with (
            patch.object(PACKAGE, "ROOT", self.root),
            patch.object(PACKAGE, "platform_name", return_value="windows"),
            patch.object(PACKAGE.subprocess, "run", side_effect=cargo) as run,
            patch.object(PACKAGE, "registry_checks") as checks,
            patch.object(PACKAGE.sys, "argv", ["package.py"]),
            patch.dict(os.environ, {"CARGO_TARGET_DIR": ""}),
            contextlib.redirect_stderr(io.StringIO()) as said,
        ):
            self.assertEqual(PACKAGE.main(), 1)
        run.assert_called_once()
        checks.assert_not_called()
        self.assertIn("Visual C++ Redistributable", said.getvalue())
        self.assertFalse(list((self.repo / "dist").glob("*.rgplugin")))
        # Checked where cargo built it: it is never copied into dist/.
        self.assertFalse((self.repo / "dist").exists())

    def test_ci_binaries_needing_the_visual_cpp_runtime_arent_packaged(self):
        """Packaging CI's executables (--binaries) checks the Windows one too: one that imports
        vcruntime stops the packaging before anything is written; a static one is packaged."""
        windows = self.binaries / "windows" / "plugin.exe"

        def run(argv):
            with (
                patch.object(PACKAGE, "ROOT", self.root),
                patch.object(PACKAGE.subprocess, "run") as cargo,
                patch.object(PACKAGE.sys, "argv", argv),
                outside_ci(GITHUB_REPOSITORY="owner/example"),
                contextlib.redirect_stderr(io.StringIO()) as said,
                contextlib.redirect_stdout(io.StringIO()),
            ):
                code = PACKAGE.main()
            cargo.assert_not_called()
            return code, said.getvalue()

        windows.write_bytes(FIXTURES.executable(["KERNEL32.dll", "VCRUNTIME140.dll"], []))
        code, said = run(["package.py", "--binaries", str(self.binaries), "--offline"])
        self.assertEqual(code, 1)
        self.assertIn("Visual C++ Redistributable", said)
        self.assertFalse((self.repo / "dist").exists())
        windows.write_bytes(FIXTURES.executable(["KERNEL32.dll"], []))
        code, said = run(["package.py", "--binaries", str(self.binaries), "--offline"])
        self.assertEqual(code, 0, said)
        self.assertEqual(len(list((self.repo / "dist").glob("*.rgplugin"))), 3)

    def test_ci_binaries_without_the_windows_one_say_which_is_missing(self):
        """Packaging CI's executables (--binaries) without windows/plugin.exe says that platform's
        executable is missing, as packaging does, not the file system's error."""
        (self.binaries / "windows" / "plugin.exe").unlink()
        with (
            patch.object(PACKAGE, "ROOT", self.root),
            patch.object(PACKAGE.subprocess, "run") as cargo,
            patch.object(PACKAGE, "registry_checks") as checks,
            patch.object(PACKAGE.sys, "argv", ["package.py", "--binaries", str(self.binaries), "--offline"]),
            outside_ci(),
            contextlib.redirect_stderr(io.StringIO()) as said,
            contextlib.redirect_stdout(io.StringIO()),
        ):
            self.assertEqual(PACKAGE.main(), 1)
        cargo.assert_not_called()
        checks.assert_not_called()
        self.assertIn(f"missing or empty windows executable: {self.binaries / 'windows' / 'plugin.exe'}", said.getvalue())
        self.assertNotIn("Errno", said.getvalue())
        self.assertFalse((self.repo / "dist").exists())


if __name__ == "__main__":
    unittest.main()
