#!/usr/bin/env python3
"""Builds the AIXM (Web) plugin, checks it as the registry will, and packages it.

    python plugins/aixm-web/scripts/package.py                 # build, check, package into dist/
    python plugins/aixm-web/scripts/package.py --tag v0.1.0    # also check the tag matches plugin.json's version
    python plugins/aixm-web/scripts/package.py --no-build      # package the module cargo already built

It writes into the repository's dist/ folder:


    dist/<id>/                    plugin.json, plugin.wasm and the license notices: a plugin folder
                                  to load while you work (Plugin Manager > Settings > Add Plugin Folder...)
    dist/<id>-<version>.rgplugin  the package to attach to a release, with LICENSE, NOTICE and
                                  THIRD-PARTY-LICENSES beside the module
    dist/<id>.json                the registry entry to submit (registry/<id>.json), in CATEGORIES

The checks are those of the registry's own scripts/build.py, downloaded from
opengeos/rustgis-plugins at a fixed commit and run only when its SHA-256 is the one expected:
the bytes whose hash is checked are the ones run. When they can't be downloaded the build stops;
--offline skips them, on your own machine only (never in CI, where CI or GITHUB_ACTIONS is set).
To follow a newer build.py, set BUILD_PY_COMMIT and BUILD_PY_SHA256 to its commit and hash after
reading it.
"""

from __future__ import annotations

import argparse
import hashlib
import io
import json
import os
import re
import shutil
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
REPO = ROOT.parent.parent
DIST = REPO / "dist"
# Where cargo builds: CARGO_TARGET_DIR when it is set (relative to the repository, as cargo run
# there takes it), else the repository's target/, so the module packaged is the one just built.
CARGO_TARGET = Path(os.environ.get("CARGO_TARGET_DIR") or REPO / "target")
TARGET = (CARGO_TARGET if CARGO_TARGET.is_absolute() else REPO / CARGO_TARGET) / "wasm32-unknown-unknown" / "release"
BUILD_PY_COMMIT = "3e3d936d36661fbd4bf5bdf67bb40b25dbfca214"
BUILD_PY_SHA256 = "f368495e2f270503b929977b0f590171f86eaf9f809e4d52ea7f8899ebb19028"
BUILD_PY = f"https://raw.githubusercontent.com/opengeos/rustgis-plugins/{BUILD_PY_COMMIT}/scripts/build.py"
# Files shipped beside the module: the plugin's license and notices (the repository's), and those of
# what this module is built from (the plugin's own).
NOTICES = ((REPO, "LICENSE"), (REPO, "NOTICE"), (ROOT, "THIRD-PARTY-LICENSES"))
# The registry entry's categories: one to four of the registry's (its build.py CATEGORIES).
CATEGORIES = ["Data"]
# A fixed timestamp, so the same plugin.json and module make the same package (and SHA-256).
ZIP_TIME = (2024, 1, 1, 0, 0, 0)


def registry_checks():
    """The registry's scripts/build.py at BUILD_PY_COMMIT, as a module, once its hash is checked.

    The bytes checked are the bytes run: the file isn't read again after its hash is.

    Returns:
        The module.

    Raises:
        SystemExit: When it can't be downloaded, or its SHA-256 isn't BUILD_PY_SHA256: it isn't run.
    """
    path = REPO / "target" / f"registry-build-{BUILD_PY_COMMIT[:12]}.py"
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


def package(manifest: bytes, wasm: bytes, entry: str, notices: list[tuple[str, bytes]]) -> bytes:
    """A reproducible .rgplugin: plugin.json, the module and the notices at the root of a zip archive.

    Args:
        manifest: plugin.json's bytes.
        wasm: The module's bytes.
        entry: The module's file name in the package (plugin.json's `entry`).
        notices: The license and notice files, by name.

    Returns:
        The package's bytes.
    """
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for name, data in [("plugin.json", manifest), (entry, wasm), *notices]:
            info = zipfile.ZipInfo(name, ZIP_TIME)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o644 << 16
            z.writestr(info, data)
    return buf.getvalue()


def main() -> int:
    """Builds, checks and packages the plugin.

    Returns:
        The exit status: 1 when a check failed.
    """
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--no-build", action="store_true", help="don't run cargo; use the module already built")
    ap.add_argument("--tag", help="a release tag (v1.2.3) that must match plugin.json's version")
    ap.add_argument("--url", help="where the package will be downloaded from (default: the GitHub release's asset)")
    ap.add_argument("--offline", action="store_true", help="skip the registry's checks (not allowed in CI)")
    args = ap.parse_args()
    # A build in CI (a release among them) always runs the registry's checks.
    if args.offline and (os.environ.get("CI") or os.environ.get("GITHUB_ACTIONS")):
        print("error: --offline isn't allowed in CI (CI or GITHUB_ACTIONS is set): the registry's checks must run", file=sys.stderr)
        return 1

    manifest_bytes = (ROOT / "plugin.json").read_bytes()
    manifest = json.loads(manifest_bytes)
    plugin_id, version = manifest.get("id", ""), manifest.get("version", "")
    problems: list[str] = []
    if args.tag and args.tag.removeprefix("v") != version:
        problems.append(f"the tag {args.tag} doesn't match plugin.json's version {version} (tag v{version})")
    cargo = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    if cargo["package"]["version"] != version:
        problems.append(f"Cargo.toml's version {cargo['package']['version']} isn't plugin.json's {version}: set both")

    if not args.no_build:
        subprocess.run(["cargo", "build", "--locked", "--release", "--target", "wasm32-unknown-unknown", "-p", cargo["package"]["name"]], cwd=REPO, check=True)
    module = TARGET / (cargo["package"]["name"].replace("-", "_") + ".wasm")
    if not module.is_file():
        print(f"error: no module at {module}; build it with cargo build --release --target wasm32-unknown-unknown -p {cargo['package']['name']}", file=sys.stderr)
        return 1
    wasm = module.read_bytes()
    entry = manifest.get("entry", "plugin.wasm")
    notices = [(name, (base / name).read_bytes()) for base, name in NOTICES]
    data = package(manifest_bytes, wasm, entry, notices)

    checks = None if args.offline else registry_checks()
    if checks is None:
        print("warning: --offline: the registry's checks weren't run", file=sys.stderr)
    else:
        where = f"{plugin_id} {version}"
        read = checks.read_package(data, where)
        if read:
            checks.check_manifest(read[0], where)
            for name in ("check_tab", "check_panel"):
                if hasattr(checks, name):
                    getattr(checks, name)(read[0], where)
            checks.check_module(read[1], where)
        # The registry checks an entry's categories as it builds; this one's are checked here.
        problems += [f"unknown category '{c}'" for c in CATEGORIES if c not in getattr(checks, "CATEGORIES", CATEGORIES)]
        if not 1 <= len(CATEGORIES) <= 4:
            problems.append("a registry entry takes one to four categories")
        problems += checks.problems
        checks.problems.clear()
    if problems:
        for p in problems:
            print(f"error: {p}", file=sys.stderr)
        return 1

    DIST.mkdir(exist_ok=True)
    folder = DIST / plugin_id
    shutil.rmtree(folder, ignore_errors=True)
    folder.mkdir()
    (folder / "plugin.json").write_bytes(manifest_bytes)
    (folder / entry).write_bytes(wasm)
    for name, text in notices:
        (folder / name).write_bytes(text)
    name = f"{plugin_id}-{version}.rgplugin"
    (DIST / name).write_bytes(data)
    sha = hashlib.sha256(data).hexdigest()

    repo = os.environ.get("GITHUB_REPOSITORY")
    if not repo and re.match(r"^https://github\.com/[^/]+/[^/]+$", manifest.get("homepage", "")):
        repo = manifest["homepage"].removeprefix("https://github.com/")
    url = args.url or (f"https://github.com/{repo}/releases/download/v{version}/{name}" if repo else f"https://<where you publish it>/{name}")
    registry_entry = {"id": plugin_id, "source": {"url": url, "sha256": sha}, "categories": CATEGORIES}
    (DIST / f"{plugin_id}.json").write_text(json.dumps(registry_entry, indent=2) + "\n", encoding="utf-8")

    print(f"dist/{name}  {len(data):,} bytes  sha256 {sha}")
    print(f"dist/{plugin_id}/  the plugin folder, to load while you work")
    print(f"dist/{plugin_id}.json  the registry entry, in {', '.join(CATEGORIES)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
