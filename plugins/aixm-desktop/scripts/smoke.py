#!/usr/bin/env python3
"""Runs the packaged AIXM (Desktop) plugin in rustgis-cli, on RustGIS's World Atlas sample.

    python plugins/aixm-desktop/scripts/smoke.py [--cli path/to/rustgis-cli] [--strict]

Run plugins/aixm-desktop/scripts/package.py first (it stages this platform's
program in dist/<id>/). RustGIS must load the plugin and list its
commands. Each tool runs with its defaults (layer parameters get a sample layer of the right kind,
field parameters one of its fields, and the parameters in FIXTURES the values given there) and
must succeed; a tool with a fixture must also return at least one layer or table. Each command
that needs no parameters runs too; a failure there is reported but only fails the run with
--strict, since a command may need a selection or a layer the sample doesn't have. The registry's
CI runs the same, without FIXTURES: it skips read-aixm, whose parameters have no defaults.
"""

from __future__ import annotations

import argparse
import json
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REPO = ROOT.parent.parent
DATA = REPO / "crates" / "aixm-reader" / "tests" / "data"
# A sample layer for each layer kind, and a field of it.
SAMPLE = {"polygonLayer": "Countries", "pointLayer": "Cities", "vectorLayer": "Countries", "layer": "Countries"}
FIELDS = {"field": "name", "numericField": "pop_est"}
# Values for tools' parameters that have no default: a file from the reader's tests/data, an
# effective date. (The registry's smoke test has none, so it skips read-aixm: this one runs it.)
FIXTURES = {"read-aixm": {"file": str(DATA / "donlon-aixm.xml"), "at": "2026-01-15"}}


def run(cli: str, folder: Path, cmds: list[str], plugins_dir: str) -> subprocess.CompletedProcess:
    """Runs `cmds` in rustgis-cli with only this plugin loaded, on the sample project.

    Args:
        cli: The rustgis-cli executable.
        folder: The plugin folder (dist/<id>).
        cmds: Commands to run, as `--cmd` takes them.
        plugins_dir: An empty plugins folder, so installed plugins stay out of it.

    Returns:
        The finished process.
    """
    args = [cli, "run", "--no-plugins", "--plugin", str(folder), "--sample"]
    for c in cmds:
        args += ["--cmd", c]
    env = dict(os.environ, RUSTGIS_PLUGINS_DIR=plugins_dir)
    return subprocess.run(args, capture_output=True, text=True, timeout=600, env=env)


def main() -> int:
    """Loads the plugin and runs its tools and commands.

    Returns:
        The exit status: 1 when anything failed.
    """
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--cli", default=os.environ.get("RUSTGIS_CLI") or shutil.which("rustgis-cli") or "rustgis-cli")
    ap.add_argument("--strict", action="store_true", help="fail when a command fails too")
    args = ap.parse_args()
    manifest = json.loads((ROOT / "plugin.json").read_text(encoding="utf-8"))
    plugin_id = manifest["id"]
    folder = REPO / "dist" / plugin_id
    if not (folder / "plugin.json").is_file():
        print(f"error: no dist/{plugin_id}/: run python plugins/aixm-desktop/scripts/package.py first", file=sys.stderr)
        return 1
    failures = 0
    with tempfile.TemporaryDirectory() as plugins_dir:
        listed = run(args.cli, folder, ["info.commands"], plugins_dir)
        if listed.returncode != 0:
            print(f"error: RustGIS couldn't load the plugin:\n{listed.stderr}")
            return 1
        ids = {c["id"] for c in json.loads(listed.stdout)}
        for c in manifest.get("commands", []):
            cid = f"plugin:{plugin_id}/{c['id']}"
            if cid not in ids:
                print(f"error: {cid} isn't listed")
                failures += 1
                continue
            params = c.get("params", "{}")
            if params not in ("{}", "") and ":" in params and "?" not in params:
                print(f"   command {c['id']}: skipped (it needs parameters)")
                continue
            r = run(args.cli, folder, [cid], plugins_dir)
            if r.returncode == 0:
                print(f"   command {c['id']}: ok")
            else:
                print(f"{'error' if args.strict else 'warning'}: command {c['id']} failed: {r.stderr.strip()}")
                failures += args.strict
        for t in manifest.get("tools", []):
            params, skip = {}, False
            fixture = FIXTURES.get(t["id"], {})
            for p in t.get("params", []):
                if p["name"] in fixture:
                    params[p["name"]] = fixture[p["name"]]
                elif p["kind"] in SAMPLE:
                    params[p["name"]] = SAMPLE[p["kind"]]
                elif p["kind"] in FIELDS:
                    params[p["name"]] = FIELDS[p["kind"]]
                elif p.get("required") and "default" not in p:
                    skip = True
            if skip:
                print(f"   tool {t['id']}: skipped (a required parameter has no default)")
                continue
            r = run(args.cli, folder, ["gp.run=" + json.dumps({"tool": f"plugin:{plugin_id}/{t['id']}", "params": params})], plugins_dir)
            if r.returncode == 0 and fixture:
                try:
                    out = json.loads(r.stdout)
                except json.JSONDecodeError:
                    out = {}
                added = len(out.get("layers", [])) + len(out.get("tables", []))
                if added:
                    print(f"   tool {t['id']}: ok ({len(out.get('layers', []))} layers, {len(out.get('tables', []))} tables)")
                else:
                    print(f"error: tool {t['id']} returned no layers or tables: {r.stdout.strip()[:500]}")
                    failures += 1
            elif r.returncode == 0:
                print(f"   tool {t['id']}: ok")
            else:
                print(f"error: tool {t['id']} failed: {r.stderr.strip()}")
                failures += 1
    print(f"{failures} failures")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
