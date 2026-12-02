# AIXM for RustGIS

AIXM, the Aeronautical Information Exchange Model, is the format aviation authorities publish
airports, navaids, routes, airspace and obstacles in. These two [RustGIS](https://github.com/opengeos/RustGIS)
plugins read an AIXM 5.1, 5.1.1 or 5.2 `AIXMBasicMessage`, or one of the FAA's 28-day NASR
subscriber files of AIXM 5.1, as it is on the date you choose: a layer or table per kind of
feature, with every value the features hold.

I first wrote this reader for RustGIS itself (opengeos/RustGIS#2819). It fits better as a
plugin, so here it is, in two forms built from the same reader.

## Which plugin to choose

| | AIXM (Web) | AIXM (Desktop) |
|---|---|---|
| Plugin id | `aixm-web` | `aixm-desktop` |
| Runs in | the desktop app, `rustgis-cli`, Python and the [web app](https://web.rustgis.app) | the desktop app, `rustgis-cli` and Python (Linux, macOS, Windows) |
| Sandboxed | yes: a WebAssembly module that can only read the file you pick | **no**: a native program that runs as you |
| Largest file | 64 MB in principle, about 10 MB in practice (see [Limits](#limits)) | 512 MB |
| Speed | a 10 MB message takes several seconds | a 60 MB message takes one to two seconds |
| Needs RustGIS | 0.3.0 or later | 0.7.0 or later |

Use **AIXM (Web)** for a regional extract or a test file, and whenever you're in the browser.
Use **AIXM (Desktop)** for national files, such as the FAA's NASR files. You can install both:
they give the same layers for the same file and date, unless AIXM (Web) reaches one of its
limits, which it says.

## Add a plugin

The plugins aren't in the RustGIS plugin registry yet. Once they are, open
**Plugins › Plugin Manager**, go to **Browse**, find *AIXM (Web)* or *AIXM (Desktop)* and click
**Install**. On the command line, `rustgis-cli plugins get aixm-web` (or `aixm-desktop`) does the
same.

Until then, or to install a particular version, download the package from the
[releases](https://github.com/flight1973/rustgis-aixm-plugin/releases):

- AIXM (Web): `aixm-web-<version>.rgplugin`.
- AIXM (Desktop): the package for your computer,
  `aixm-desktop-<version>-linux.rgplugin`, `-macos.rgplugin` or `-windows.rgplugin`.

Then, in RustGIS, open **Plugins › Plugin Manager › Settings › Install From File…** and pick it,
or drop the file on the RustGIS window. On the command line:

```sh
rustgis-cli plugins install aixm-web-0.1.0.rgplugin
rustgis-cli plugins install aixm-desktop-0.1.0-macos.rgplugin
```

Before it loads a plugin, RustGIS shows what it may do. Both ask for the **files** permission.
For AIXM (Web), that is all it can do: the sandbox lets the tool read the AIXM file you pick,
and nothing else. AIXM (Desktop) is a native program that runs with your own access to your
computer: the permission describes what it asks RustGIS for (the path of the file you pick), not
a limit on what it can do.

AIXM (Desktop) is a program on your computer, not a sandboxed module, so RustGIS marks it
**Not sandboxed** in the Plugin Manager and says so when you install it. Its source is this
repository, and the release workflow builds its programs from it. It isn't available in the web
app (the Browse list there shows it as *Desktop and command line only*) or on phones. The iOS
app installs no plugins at all.

AIXM (Desktop)'s programs run on Linux on x86-64 with glibc 2.35 or later (they are built on
Ubuntu 22.04), on macOS 11 or later (Apple silicon and Intel), and on Windows on x86-64. The
Windows program carries its own C runtime, so it doesn't need the Visual C++ Redistributable.

## Use it

### In the app

1. Open the **Tools** pane and find **Plugins › AIXM › Read AIXM (Web)** (or
   **Read AIXM (Desktop)**). The **Plugins** tab of the ribbon has it too.
2. **AIXM message**: pick the file with **Browse** (in the web app, choose the file from your
   computer). It's an `.xml` or `.aixm` file; unzip the FAA's NASR downloads first.
3. **Effective date**: the date to read the features at, as `YYYY-MM-DD` (`2026-01-15`) or a
   full date and time (`2026-01-15T12:00Z`). It's UTC unless you give a zone. There is no
   default: the date decides which version of each feature you get.
4. Click **Run**.

You get a layer for each kind of feature that has a shape, named after the file and the kind
(`donlon-aixm Airspace`, `donlon-aixm Navaid`, `donlon-aixm VerticalStructure`), and one for each
geometry of a kind that has several (`donlon-aixm AirportHeliport ARP` and
`donlon-aixm AirportHeliport aviationBoundary`). Kinds without a shape of their own (runways,
routes, units, services, radio channels, organizations) come in as tables, such as
`donlon-aixm Runway`. Every value a feature holds is a column; see [What it reads](#what-it-reads).

Anything the read leaves out or approximates is reported in the run's messages (in the
Geoprocessing history, and on the command line), one message per kind of issue with a count.
A clean file gives none. For example:

- `… Airspace: 2 features have arcs or circles, drawn as points along them within a meter`:
  arcs are drawn as lines of points.
- `… GeoBorder: 1 feature is a SNAPSHOT: its state at its own instant…`: the file only says what
  the feature was at one moment, which may not be its state on your date.
- `… rows are left out: the result would pass the 60 MB this plugin's result may come to`: the
  result was too large; read a smaller extract.
- An error such as `… isn't a date`, `… nothing to add …: not in force` (nothing in the file is
  in force on that date) or `… takes about 177 MiB beside the file, more than the plugin can set
  aside` (the file is too large for AIXM (Web); use AIXM (Desktop)).

While AIXM (Desktop) runs, the Tools pane shows what it is doing (loading the file, reading the
members' time slices and then the features at the date, with a count every 100,000 of each,
making each layer's columns, with a count every 100,000 rows of a large layer, and writing the
layers), and **Cancel** stops it at the next of these. AIXM (Web) can't report progress, and Cancel lets it finish and drops its result.

### On the command line

The tool ids are `plugin:aixm-web/read-aixm` and `plugin:aixm-desktop/read-aixm`. With a plugin
installed:

```sh
rustgis-cli run --sample \
  --cmd 'gp.run={"tool": "plugin:aixm-web/read-aixm", "params": {"file": "donlon.xml", "at": "2026-01-15"}}' \
  --cmd 'share.exportMap={"path": "donlon.png"}'

rustgis-cli run --sample \
  --cmd 'gp.run={"tool": "plugin:aixm-desktop/read-aixm", "params": {"file": "/data/AIXM_5.1/APT_AIXM.xml", "at": "2026-01-15"}}' \
  --save nasr.rgis
```

`file` is a path, relative to where you run the command or full. The run's messages are printed
to standard error.

### In Python

The [`rustgis` Python package](https://pypi.org/project/rustgis/) loads the plugins installed
for the desktop app with `plugins=True`:

```python
import rustgis

s = rustgis.Session(sample=True, plugins=True)
s.run("gp.run", tool="plugin:aixm-desktop/read-aixm", params={"file": "donlon.xml", "at": "2026-01-15"})
# {'layers': [5, 6, 7, 8, 9, 10, 11], 'tables': ['donlon Runway']}
```

## What it reads

Each feature is read as it is on the effective date you give, from its time slices: the latest
correction of each (a slice with no sequence number stands on its own), the BASELINE in force,
the PERMDELTAs since, and the TEMPDELTAs in force that day. When no BASELINE is in force but a
PERMDELTA was made at the instant the last one ended (where the Temporality Concept starts the
next BASELINE), that PERMDELTA changes it (a withdrawal is said as one); one made after a gap
doesn't, and the feature is not in force. A feature with no BASELINE is shown as its nearest
SNAPSHOT, and that is said.

- A layer per feature kind, and one per geometry property for a kind with several (an airport's
  reference point and its boundary). Kinds with no geometry of their own are tables.
- Every value a feature holds, as columns. Nested records become columns named by their path
  (`authority_1_type`), with units, `nilReason`, references (the identifier and title they name;
  a local `#gml-id` reference gives the identifier of the feature with that `gml:id`) and other
  attributes.
- Arcs and circles are drawn on the WGS 84 ellipsoid to within a meter: an `ArcByCenterPoint` from
  its center, and an arc or circle through three positions about the point equally far from all
  three. Geodesic edges follow the geodesic. Airspace is drawn from its BASE volume, or its BASE
  and UNION volumes as parts.
- Coordinates in `urn:ogc:def:crs:EPSG::4326` (latitude first), CRS84, a list of other geographic
  datums (NAD83 and its realizations, ETRS89 and others), their 3-D forms (EPSG::4979, ::4937)
  and compound systems (read by their horizontal part). The short `EPSG:4326`, which states no
  axis order, is read latitude first as the AIXM profile's EPSG::4326 is, and that is said.
- Borders given by reference to a GeoBorder in the same file are followed, between the points on
  the border nearest those either side.
- Route segments with no curve are drawn between the points they name, as their `pathType` says.

## Limits

### AIXM (Web)

- **Size.** RustGIS hands a plugin files of up to 64 MB, but a WebAssembly tool also has a fixed
  budget of work (its fuel, 30 billion instructions) and 512 MB of memory. In practice about
  10 MB is the ceiling: a 9.8 MB message of many values (the Donlon sample repeated) took 76% of
  the fuel and a 10 MB one of dense coordinates 40%, peaking at 59 and 61 MiB of the plugin's
  memory. Much larger ones stop with "it ran too long and was stopped". Read a smaller extract
  (one kind of feature, or one region), or use AIXM (Desktop).
- **Memory.** A read is planned at up to three times the file's size beside it, within 128 MB; a
  file past that is refused before it is read. The 128 MB is one pool that everything the read
  keeps takes from as it goes (rows, tables, the paths of nested values, namespace declarations,
  coordinates and the points arcs add) and gives back what it lets go, so no kind of data runs
  out while room is left. A member or time slice being parsed is counted at its text, not at the
  tree the parser makes of it, so while one is parsed the read can briefly go past the plan by
  that tree's size. Coordinates written with four decimals or more (`52.3612 13.4912`) are
  read whole at any size admitted. When the pool runs out, the read keeps what it has and says
  what ran out and how much was left out. When the coordinates themselves pass it, the feature
  they ran out in is kept without the shapes past that point, and the features after it are
  counted. When other data fills it for a while (a row of many values), a shape it has no room
  for is left out, its row kept without it, and the result says what held the pool; the features
  after it are read as room is given back. Arcs and geodesics
  add at most one point for each byte of the file (at least 1,000,000) while the pool has room:
  past that they are drawn with fewer points, and the result says so. Reading copies the
  namespace declarations in force for each member and time slice; a file where that copying would
  come to more than 64 times its size (a root declaring far more than its members hold) is
  refused before it is read.
- **Result.** The GeoJSON returned is kept within 60 MB, counted at the most each position and
  value could take when written, and each row with its share of the memory its JSON values take
  (1,896 bytes for a row's maps, which is most of a small row's). Rows past that are left out, and
  each layer that loses some says how many.

### AIXM (Desktop)

- **Size.** Files up to 512 MB. A larger one is refused before it is read, with the advice to
  read a smaller extract. There is no fuel budget.
- **Memory.** A run is planned at up to 2.75 GiB, counted as if all of it were held at once: the
  file (up to 512 MiB), up to three times its size beside it while it is read (one pool, as in
  AIXM (Web)), and the JSON values of the reply (up to three times the 240 MiB result, each row
  counted with its maps). The size limit and the result's limit keep a run within that plan, so a
  file past it is refused, or rows past it left out and counted, instead of running out of memory
  partway, for the kinds of message measured. On an Apple Silicon Mac, the program peaked at
  318 MiB reading a 60 MB message of dense airspace coordinates (0.8 seconds) and 853 MiB for a
  250 MB one (2.1 seconds), 324 MiB for a 60 MB message of many values (1.4 seconds), 1.5 GiB for
  a 503 MB one (11 seconds), and 2.1 GiB for 503 MB messages of 599,204 designated points and of
  689,343 bare designated points (12 seconds each).
- **Result.** RustGIS reads at most 256 MiB from a process plugin, so the GeoJSON returned is
  kept within 240 MB, counted at the most each position and value could take when written (the
  text itself is often half that), and each row with its maps' share of the memory its JSON
  values take, as in AIXM (Web). Past about 250 MB of AIXM, some layers usually lose rows, and
  sooner for dense coordinates (a 250 MB message of dense airspace kept 2,397 of its 4,877
  airspaces) or many small features (a 503 MB message of 599,204 designated points kept 277,279,
  and one of 689,343 bare ones 288,930: a small row's JSON values take several times its text);
  each says how many. Read a smaller extract, or one kind of feature, for the rest.
  Arcs and geodesics add at most 2,419,790 points, what half the result holds: past that they are
  drawn with fewer points, and the result says so, so a message of many arcs keeps its rows.

### Both

- RustGIS takes 200 messages from a tool: past that, other notices are cut first, never one
  saying rows were left out (more than 199 layers losing rows are said in one message), and at
  most 5,000,000 rows in a layer or table.
- Text from the file that a message quotes (a system name, an airspace operation) is cut at 80
  characters, with control, text-direction, line-separator and invisible characters replaced.
  Layer and field names made from the file are cut at 200 characters; field names cut alike are
  told apart by a number after the cut, and the cut is said.

## What it leaves out

- Zip archives: unzip the file and pick the XML inside.
- Digital NOTAM events, and members that only point elsewhere (`xlink:href`).
- Airspace built by subtraction or intersection, from other airspace, or from a volume given by
  reference: kept as a row without a shape (said).
- Arc positions given by reference (a `pointProperty` with an `xlink:href`), which are read as no
  positions. A point written inside the `pointProperty` or `pointRep` (GML's or AIXM's `Point` or
  `ElevatedPoint`) is read.
- An arc by its center whose radius has no unit, or a unit it doesn't know: its ring isn't drawn
  (said). One whose start and end angles are the same is drawn as its one point (said).
- Z and M values: the layers keep x and y.
- Geometry in a coordinate system other than WGS 84 longitude/latitude and the listed geographic
  datums (in [crs.rs](crates/aixm-reader/src/crs.rs)): read as WGS 84 and said. Projected systems
  aren't read; RustGIS's full EPSG database isn't available to a plugin.
- A SNAPSHOT's end, and changes between a SNAPSHOT's instant and the date asked (said).
- A ring that names a border by the curve of another time slice (said).
- Progress and Cancel in AIXM (Web), as above.

## The format

AIXM is defined by EUROCONTROL and the FAA at [aixm.aero](https://aixm.aero): the
[AIXM 5.1/5.1.1](https://aixm.aero/page/aixm-51-specification) and
[AIXM 5.2](https://aixm.aero/page/aixm-52) specifications and schemas, the AIXM Temporality
Concept (version 1.1) for time slices, and the coding guidance on the AIXM wiki ("Arc by Centre
Point", "Arc by center example", "Mapping for ArcByCenterPoint", "Geoborder for Airspace Border",
"Vertical Limits", "Multiple volumes"), with the Digital NOTAM rule that an arc is clockwise when
its start angle is the lower ("Item E - Geometrical and geographical data"). Geometry is GML 3.2.1
(OGC 07-036) as the AIXM GML profile allows it (OGC 12-028r1). I followed those, not any other
project's code.

## Credentials

Never put credentials in this repository, a project file or a plugin parameter: no FAA client
ids or secrets, passwords, tokens, keys or certificates. Keep them in your operating system's
secret store (Keychain on macOS, Credential Manager on Windows, Secret Service on Linux).
`.gitignore` leaves out the usual credential files, and CI scans every commit with
[gitleaks](https://github.com/gitleaks/gitleaks) and fails if it finds one.

## License

Apache-2.0. The reader and the helpers it uses come from RustGIS (Apache-2.0), and the packaging
and AIXM (Desktop)'s protocol code from the RustGIS plugin templates (MIT); see [NOTICE](NOTICE).
Each plugin's program is built from crates under the MIT license, whose notices are in its
`THIRD-PARTY-LICENSES` ([web](plugins/aixm-web/THIRD-PARTY-LICENSES),
[desktop](plugins/aixm-desktop/THIRD-PARTY-LICENSES)); every package carries `LICENSE`, `NOTICE`
and its plugin's `THIRD-PARTY-LICENSES`. Update them when the dependencies change.

The test messages in [crates/aixm-reader/tests/data](crates/aixm-reader/tests/data) are
third-party data under their own licenses (BSD-3-Clause for the Donlon sample, CC BY 4.0 for the
DFS sample); see [their attribution](crates/aixm-reader/tests/data/ATTRIBUTION.md).

## Build and test

One Cargo workspace, one reader, two plugins:

| Folder | What |
|---|---|
| `crates/aixm-reader` | the reader and its tests; no plugin interface, builds for WebAssembly and natively |
| `plugins/aixm-web` | AIXM (Web): the WebAssembly plugin, its `plugin.json` and scripts |
| `plugins/aixm-desktop` | AIXM (Desktop): the process plugin (the Rust process plugin template's layout), its `plugin.json`, scripts and tests |

You need [Rust](https://rustup.rs) and Python 3.11 or later.

```sh
rustup target add wasm32-unknown-unknown
cargo fmt --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo clippy --locked --target wasm32-unknown-unknown -p aixm-reader -p aixm-web -- -D warnings
cargo test --locked --workspace
python -m unittest discover -s plugins/aixm-desktop/tests -p 'test_*.py'

python plugins/aixm-web/scripts/package.py       # build, check as the registry does, package into dist/
python plugins/aixm-web/scripts/smoke.py         # run it in rustgis-cli on the Donlon sample
python plugins/aixm-desktop/scripts/package.py   # the same for this computer's platform
python plugins/aixm-desktop/scripts/smoke.py --strict
cargo run --release -p aixm-reader --example read -- message.xml 2026-01-15   # read natively, with timings
```

The package scripts download the registry's checks (its `scripts/build.py`, pinned by commit and
SHA-256) and stop when they can't; `--offline` skips them on your own computer. To load a plugin
while you work, add `dist/aixm-web` or `dist/aixm-desktop` with
**Plugin Manager › Settings › Add Plugin Folder…**, or pass `--no-plugins --plugin dist/<id>` to
`rustgis-cli run`.

CI builds and tests both plugins, builds AIXM (Desktop) on Linux, macOS (universal) and Windows
and runs each platform's program on the Donlon sample, and runs both plugins on it in the latest
RustGIS (or the release the `RUSTGIS_VERSION` repository variable names). The registry's own smoke test skips `read-aixm`, since its
parameters have no defaults; ours gives them the sample file and a date.

The release packages, AIXM (Desktop)'s executables among them, are built by this repository's CI
from this source, at the tagged commit, never on someone's computer; each tag's release lists
every package's SHA-256 beside it. Packaging AIXM (Desktop) on your own computer writes no
registry entry: one is made only with all three platforms' packages.

To release, set the same `version` in both `plugin.json` files and their `Cargo.toml`, commit,
and push a matching tag (`v0.1.0`). The Release workflow runs CI with the tag and publishes both
plugins' packages and their registry entries (`aixm-web.json`, `aixm-desktop.json`). To list
them, add each as `registry/<id>.json` to
[opengeos/rustgis-plugins](https://github.com/opengeos/rustgis-plugins).
