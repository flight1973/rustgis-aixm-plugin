#!/usr/bin/env python3
"""Builds AIXM (Desktop), or packs CI binaries into one reproducible .rgplugin per platform.

    python plugins/aixm-desktop/scripts/package.py                    # build and package for this computer
    python plugins/aixm-desktop/scripts/package.py --binaries artifacts --tag v0.1.0
                                                                       # package the three CI executables

It writes into the repository's dist/ folder:

    dist/<id>/                              this platform's plugin folder, to load while you work
    dist/<id>-<version>-<platform>.rgplugin  a package per platform (linux, macos, windows): plugin.json
                                            naming that platform's program, the program in
                                            bin/<platform>/ (executable), LICENSE, NOTICE and
                                            THIRD-PARTY-LICENSES
    dist/<id>.json                          the registry entry to submit (registry/<id>.json), with each
                                            package's release URL and SHA-256, in CATEGORIES: only
                                            when all three platforms are packaged (a release); a
                                            package for this computer alone writes none, and removes
                                            an earlier one, so it can't be submitted by mistake

From opengeos/rustgis-rust-process-plugin-template's scripts/package.py (MIT), with the notices
packaged beside LICENSE, the workspace's paths, and the registry's own checks run on each package,
as plugins/aixm-web/scripts/package.py runs them: its scripts/build.py, downloaded from
opengeos/rustgis-plugins at a fixed commit and run only when its SHA-256 is the one expected.
When they can't be downloaded the build stops; --offline skips them, on your own machine only
(never in CI, where CI or GITHUB_ACTIONS is set).
"""

from __future__ import annotations

import argparse
import hashlib
import importlib.util
import io
import json
import os
import re
import shutil
import struct
import subprocess
import sys
import tomllib
import types
import urllib.request
import zipfile
from pathlib import Path

# The plugin's folder (plugin.json, Cargo.toml, THIRD-PARTY-LICENSES) and the repository around it
# (the workspace: LICENSE, NOTICE, target/ and dist/).
ROOT = Path(__file__).resolve().parent.parent
PLATFORMS = {"linux": "plugin", "macos": "plugin", "windows": "plugin.exe"}
ZIP_TIME = (2024, 1, 1, 0, 0, 0)
# The registry entry's categories: one to four of the registry's (its build.py CATEGORIES).
CATEGORIES = ["Data"]
# The registry's checks: the same pinned build.py as plugins/aixm-web/scripts/package.py.
BUILD_PY_COMMIT = "3e3d936d36661fbd4bf5bdf67bb40b25dbfca214"
BUILD_PY_SHA256 = "f368495e2f270503b929977b0f590171f86eaf9f809e4d52ea7f8899ebb19028"
BUILD_PY = f"https://raw.githubusercontent.com/opengeos/rustgis-plugins/{BUILD_PY_COMMIT}/scripts/build.py"


def registry_checks(repo: Path):
    """The registry's scripts/build.py at BUILD_PY_COMMIT, as a module, once its hash is checked.

    The bytes checked are the bytes run: the file isn't read again after its hash is.

    Args:
        repo: The repository, whose target/ keeps the download.

    Returns:
        The module.

    Raises:
        SystemExit: When it can't be downloaded, or its SHA-256 isn't BUILD_PY_SHA256: it isn't run.
    """
    path = repo / "target" / f"registry-build-{BUILD_PY_COMMIT[:12]}.py"
    data = path.read_bytes() if path.is_file() else b""
    if hashlib.sha256(data).hexdigest() != BUILD_PY_SHA256:
        try:
            with urllib.request.urlopen(BUILD_PY, timeout=30) as r:  # noqa: S310 - a fixed https address
                data = r.read()
        except OSError as e:
            raise SystemExit(
                f"error: can't download the registry's checks ({e}): connect and run again, or, on your own machine, "
                "pass --offline to package without them"
            ) from e
        got = hashlib.sha256(data).hexdigest()
        if got != BUILD_PY_SHA256:
            raise SystemExit(f"error: the registry's build.py at {BUILD_PY_COMMIT} has SHA-256 {got}, not {BUILD_PY_SHA256}: not running it")
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    module = types.ModuleType("registry_build")
    module.__file__ = str(path)
    exec(compile(data, str(path), "exec"), module.__dict__)  # noqa: S102 - the bytes whose SHA-256 was checked
    return module


def platform_name() -> str:
    """Return the RustGIS platform key for this computer.

    Raises:
        ValueError: If this operating system is unsupported.
    """
    names = {"linux": "linux", "darwin": "macos", "win32": "windows"}
    if sys.platform not in names:
        raise ValueError(f"unsupported operating system: {sys.platform}")
    return names[sys.platform]


def build_environment(platform: str, environ: dict[str, str]) -> dict[str, str]:
    """The environment cargo builds the program in: on Windows, the static C runtime added to
    RUSTFLAGS (which, when set, replaces .cargo/config.toml's flags), as CI builds it."""
    env = dict(environ)
    if platform == "windows":
        flags = env.get("RUSTFLAGS", "").strip()
        env["RUSTFLAGS"] = f"{flags} -C target-feature=+crt-static".strip()
    return env


def check_static_runtime(executable: Path) -> None:
    """Fails when a Windows executable imports the Visual C++ runtime (vcruntime*.dll,
    msvcp*.dll), as CI's check (static_runtime.py) does.

    Raises:
        ValueError: If it imports one, or isn't a Windows executable.
    """
    spec = importlib.util.spec_from_file_location("static_runtime", Path(__file__).resolve().parent / "static_runtime.py")
    if spec is None or spec.loader is None:
        raise ValueError("can't load static_runtime.py")
    static_runtime = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(static_runtime)
    try:
        dlls = static_runtime.imported_dlls(executable.read_bytes())
    except struct.error as error:
        raise ValueError(f"{executable}: {error}") from error
    runtime = [d for d in dlls if static_runtime.RUNTIME.match(d)]
    if runtime:
        raise ValueError(
            f"{executable} needs the Visual C++ Redistributable ({', '.join(runtime)}): build it with -C target-feature=+crt-static"
        )


def cargo_target(repo: Path) -> Path:
    """Where cargo builds: CARGO_TARGET_DIR when it is set and not empty (relative to the
    repository, as cargo run there takes it), else the repository's target/, as the web script
    finds it."""
    target = Path(os.environ.get("CARGO_TARGET_DIR") or repo / "target")
    return target if target.is_absolute() else repo / target


def archive(files: dict[str, bytes]) -> bytes:
    """Zip a package's files reproducibly, with Unix modes.

    Args:
        files: The package's files by name.

    Returns:
        The .rgplugin's bytes.

    Raises:
        ValueError: If the package is larger than the registry takes.
    """
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as zipped:
        for name, data in sorted(files.items()):
            info = zipfile.ZipInfo(name, ZIP_TIME)
            info.create_system = 3
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = (0o100755 if name.startswith("bin/") else 0o100644) << 16
            zipped.writestr(info, data)
    data = buffer.getvalue()
    if len(data) > 64 * 1024 * 1024:
        raise ValueError("package exceeds the registry's 64 MiB limit")
    return data


def check(checks, data: bytes, plugin_id: str, platform: str) -> list[str]:
    """The registry's checks of one package, as its build.py runs them on a downloaded one.

    Args:
        checks: The registry's build.py, as a module (registry_checks()).
        data: The package's bytes.
        plugin_id: The id its registry file is named by.
        platform: The platform it is listed for in the entry's `source`.

    Returns:
        The problems found.
    """
    where = f"{plugin_id} ({platform})"
    read = checks.read_package(data, where)
    if read:
        manifest = read[0]
        checks.check_manifest(manifest, where)
        checks.check_tab(manifest, where)
        checks.check_panel(manifest, where)
        checks.check_process(data, manifest, where)
        if manifest.get("id") != plugin_id:
            checks.problem(f"{where}: the package's id is '{manifest.get('id')}'")
        if not checks.runs_on(manifest, platform):
            checks.problem(f"{where}: the package's 'run' has no program for {platform}")
    problems = list(checks.problems)
    checks.problems.clear()
    return problems


def package(
    root: Path, binaries: Path, platforms: list[str], tag: str | None = None, stage: str | None = None, checks=None
) -> tuple[list[Path], Path]:
    """Validate metadata and pack each supplied executable into its platform's package.

    Each package holds the same plugin.json, but for `run`, which names that platform's
    program: RustGIS downloads the one for the platform it runs on.

    Args:
        root: The plugin's folder, holding plugin.json, Cargo.toml and THIRD-PARTY-LICENSES, two
            levels inside the repository, which holds LICENSE and NOTICE and gets dist/.
        binaries: Folder with one subfolder per platform and its executable.
        platforms: Platform keys to package, normally all three for a release.
        tag: Optional release tag that must match the manifest version.
        stage: The platform whose files go to dist/<id>/ for development; the first of
            `platforms` when it isn't one of them.
        checks: The registry's build.py as a module, to check each package with; None skips them.

    Returns:
        Paths to the packages, in the order of `platforms`, and to the registry entry: None when
        `platforms` isn't all of PLATFORMS, as no entry is written then (and an earlier one is
        removed): the registry lists every platform's package.

    Raises:
        ValueError: If the metadata, a required executable or a package is invalid.
    """
    repo = root.parent.parent
    manifest = json.loads((root / "plugin.json").read_text(encoding="utf-8"))
    cargo = tomllib.loads((root / "Cargo.toml").read_text(encoding="utf-8"))
    plugin_id, version = manifest.get("id", ""), manifest.get("version", "")
    if not isinstance(plugin_id, str) or not re.fullmatch(r"[a-z][a-z0-9-]{0,63}", plugin_id):
        raise ValueError("plugin id must be 1-64 lowercase letters, digits or hyphens, starting with a letter")
    if not isinstance(version, str) or not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("version must look like 1.0.0")
    if version != cargo["package"]["version"]:
        raise ValueError("plugin.json and Cargo.toml versions must match")
    if tag and tag != f"v{version}":
        raise ValueError(f"release tag must be v{version}")
    if manifest.get("runtime") != "process" or "entry" in manifest or "python" in manifest:
        raise ValueError("a native template needs runtime process, without entry or python")
    expected = {key: [f"bin/{key}/{name}"] for key, name in PLATFORMS.items()}
    if manifest.get("run") != expected:
        raise ValueError("run must name bin/<platform>/plugin (plugin.exe on Windows)")
    if not CATEGORIES or len(CATEGORIES) > 4:
        raise ValueError("a registry entry takes one to four categories")
    if checks is not None and (unknown := [c for c in CATEGORIES if c not in checks.CATEGORIES]):
        raise ValueError(f"unknown categories {unknown}: one of {', '.join(sorted(checks.CATEGORIES))}")
    if not platforms:
        raise ValueError("no platform to package")
    # Every executable is checked before anything is written: a release is all its platforms.
    for key in platforms:
        binary = binaries / key / PLATFORMS[key]
        if not binary.is_file() or not binary.stat().st_size:
            raise ValueError(f"missing or empty {key} executable: {binary}")
    repo_name = os.environ.get("GITHUB_REPOSITORY", "")
    if not repo_name:
        match = re.fullmatch(r"https://github\.com/([^/]+/[^/]+)/?", manifest.get("homepage", ""))
        if not match:
            raise ValueError("set plugin.json homepage to your GitHub repository")
        repo_name = match[1]
    stage = stage if stage in platforms else platforms[0]
    # Every archive is made, and checked as the registry will, before anything is written: one over
    # the size limit or failing a check changes nothing.
    notices = {
        "LICENSE": (repo / "LICENSE").read_bytes(),
        "NOTICE": (repo / "NOTICE").read_bytes(),
        "THIRD-PARTY-LICENSES": (root / "THIRD-PARTY-LICENSES").read_bytes(),
    }
    built = {}
    problems = []
    for key in platforms:
        files = {
            "plugin.json": (json.dumps(manifest | {"run": {key: expected[key]}}, indent=2) + "\n").encode(),
            **notices,
            expected[key][0]: (binaries / key / PLATFORMS[key]).read_bytes(),
        }
        built[key] = (files, archive(files))
        if checks is not None:
            problems += check(checks, built[key][1], plugin_id, key)
    if problems:
        raise ValueError("the registry's checks failed:\n" + "\n".join(problems))
    dist = repo / "dist"
    dist.mkdir(exist_ok=True)
    package_paths, sources = [], {}
    for key, (files, data) in built.items():
        package_path = dist / f"{plugin_id}-{version}-{key}.rgplugin"
        package_path.write_bytes(data)
        package_paths.append(package_path)
        sources[key] = {
            "url": f"https://github.com/{repo_name}/releases/download/v{version}/{package_path.name}",
            "sha256": hashlib.sha256(data).hexdigest(),
        }
        if key == stage:
            folder = dist / plugin_id
            # Only generated files are staged here, and only bin/ is replaced (it may hold an
            # earlier platform's executable): files the plugin keeps in its folder stay, and
            # are never packaged.
            if (folder / "bin").exists():
                shutil.rmtree(folder / "bin")
            for name, content in files.items():
                target = folder / name
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(content)
                if name.startswith("bin/"):
                    target.chmod(0o755)
    # A package per platform: the registry lists each, and RustGIS downloads its own. An entry for
    # fewer would name release URLs that don't exist, so none is written (nor one left from before).
    entry_path = dist / f"{plugin_id}.json"
    if set(platforms) != set(PLATFORMS):
        entry_path.unlink(missing_ok=True)
        return package_paths, None
    entry = {"id": plugin_id, "source": sources, "categories": CATEGORIES}
    entry_path.write_text(json.dumps(entry, indent=2) + "\n", encoding="utf-8")
    return package_paths, entry_path


def main() -> int:
    """Build and package for local use, or package three CI artifacts for a release.

    Returns:
        Zero on success, one when validation or compilation fails.
    """
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--binaries", type=Path, help="package the linux/, macos/ and windows/ artifact folders without building")
    parser.add_argument("--tag", help="release tag, for example v0.1.0")
    parser.add_argument("--offline", action="store_true", help="skip the registry's checks (not allowed in CI)")
    args = parser.parse_args()
    # A build in CI (a release among them) always runs the registry's checks.
    if args.offline and (os.environ.get("CI") or os.environ.get("GITHUB_ACTIONS")):
        print("error: --offline isn't allowed in CI (CI or GITHUB_ACTIONS is set): the registry's checks must run", file=sys.stderr)
        return 1
    # Release packaging packs CI's three executables: said before anything is built.
    if args.tag and not args.binaries:
        print("error: release packaging requires --binaries with all three platforms", file=sys.stderr)
        return 1
    repo = ROOT.parent.parent
    try:
        cargo = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        if args.binaries:
            binaries = args.binaries
            platforms = list(PLATFORMS)
            # CI's Windows executable is checked as a local build is, before anything is packaged;
            # one that is missing is said as packaging says it.
            windows = binaries / "windows" / PLATFORMS["windows"]
            if not windows.is_file() or not windows.stat().st_size:
                raise ValueError(f"missing or empty windows executable: {windows}")
            check_static_runtime(windows)
        else:
            platform = platform_name()
            subprocess.run(
                ["cargo", "build", "--release", "--locked", "-p", cargo["package"]["name"]],
                cwd=repo,
                check=True,
                env=build_environment(platform, dict(os.environ)),
            )
            platforms = [platform]
            binaries = repo / "dist" / ".binaries"
            built = cargo_target(repo) / "release" / PLATFORMS[platform]
            # Checked where cargo built it, so one that fails never reaches dist/.
            if platform == "windows":
                check_static_runtime(built)
            destination = binaries / platform / PLATFORMS[platform]
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(built, destination)
        checks = None if args.offline else registry_checks(repo)
        if checks is None:
            print("warning: --offline: the registry's checks weren't run", file=sys.stderr)
        # The development folder is this computer's platform, so it can be run here.
        here = platform_name() if sys.platform in ("linux", "darwin", "win32") else None
        package_paths, entry_path = package(ROOT, binaries, platforms, args.tag, here, checks)
        for package_path in package_paths:
            print(f"{package_path}  {package_path.stat().st_size:,} bytes")
        if entry_path:
            print(entry_path)
        else:
            print(
                "note: no registry entry written: it is made only with all three platforms' packages (--binaries), "
                "as CI's release makes it",
                file=sys.stderr,
            )
        return 0
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
