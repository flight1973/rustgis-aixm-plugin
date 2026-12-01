# AIXM for RustGIS

A [RustGIS](https://github.com/opengeos/RustGIS) plugin that reads AIXM, the Aeronautical
Information Exchange Model: airports, runways, navaids, designated points, routes, airspace,
obstacles and the other features of an AIXM 5.1, 5.1.1 or 5.2 `AIXMBasicMessage`, and the FAA's
28-day NASR subscriber files of AIXM 5.1. It runs sandboxed in the desktop app, in
`rustgis-cli` and in the [web app](https://web.rustgis.app).

I first wrote this reader for RustGIS itself (opengeos/RustGIS#2819). It fits better as a plugin,
so here it is.

## What it gives

Each feature is read as it is on the effective date you give, from its time slices: the latest
correction of each (a slice with no sequence number stands on its own), the BASELINE in force,
the PERMDELTAs since, and the TEMPDELTAs in force that day. When no BASELINE is in force but a
PERMDELTA was made at the instant the last one ended (where the Temporality Concept starts the
next BASELINE), that PERMDELTA changes it (a withdrawal is said as one); one made after a gap
doesn't, and the feature is not in force. A feature with no BASELINE is shown as its nearest
SNAPSHOT, and that is said.

- A layer per feature kind, and one per geometry property for a kind with several (an airport's
  reference point and its boundary). Kinds with no geometry of their own (runways, routes, units,
  services, radio channels, organisations) are tables.
- Every value a feature holds, as columns. Nested records become columns named by their path
  (`authority_1_type`), with units, `nilReason`, references (the identifier and title they name;
  a local `#gml-id` reference gives the identifier of the feature with that `gml:id`) and other
  attributes.
- Arcs and circles are drawn on the WGS 84 ellipsoid to within a meter: an `ArcByCenterPoint` from
  its center, and an arc or circle through three positions about the point equally far from all
  three. Geodesic edges follow the geodesic. Airspace is drawn from its BASE volume, or its BASE
  and UNION volumes as parts.
- Coordinates in `urn:ogc:def:crs:EPSG::4326` (latitude first), CRS84, a list of other geographic
  datums, their 3-D forms (EPSG::4979, ::4937) and compound systems (read by their horizontal
  part). The short `EPSG:4326`, which states no axis order, is read latitude first as the AIXM
  profile's EPSG::4326 is, and that is said.
- Borders given by reference to a GeoBorder in the same file are followed, between the points on
  the border nearest those either side.
- Route segments with no curve are drawn between the points they name, as their `pathType` says.

Anything the read leaves out or approximates is in the tool's messages, one per kind with a
count. A clean file gives none.

## Install

Download `aixm-<version>.rgplugin` from the
[releases](https://github.com/flight1973/rustgis-aixm-plugin/releases), then in RustGIS open
**Plugins › Plugin Manager › Settings › Install From File…** and pick it. On the command line:

```sh
rustgis-cli plugins install aixm-0.1.0.rgplugin
```

The plugin asks for the `files` permission, so it can read the file you pick.

## Use

Open **Read AIXM** in the **Tools** pane, under **Plugins › AIXM**. It has two parameters:

| Parameter | What |
|---|---|
| `file` | The AIXM message (`.xml` or `.aixm`), at most 64 MB: what RustGIS hands a plugin. |
| `at` | The effective date as text, a whole date, UTC unless it says its zone: `2026-01-15` or `2026-01-15T12:00Z`. Required: a plugin can't read the computer's clock, so it can't default to today. |

```sh
rustgis-cli run --sample \
  --cmd 'gp.run={"tool": "plugin:aixm/read-aixm", "params": {"file": "Donlon.xml", "at": "2026-01-15"}}' \
  --cmd 'share.exportMap={"path": "donlon.png"}'
```

## Limits

- **Size.** RustGIS hands a plugin files of up to 64 MB, but a tool also has a fixed budget of
  work (its fuel, 30 billion instructions) and 512 MB of memory. In practice about 10 MB is the
  ceiling: a 9.8 MB message of many values (the Donlon sample repeated) took 75% of the fuel and a
  10 MB one of dense coordinates 41%, peaking at 58 and 65 MiB of the plugin's memory. Much
  larger ones stop with "it ran too long and was stopped". Read a smaller extract (one kind of
  feature, or one region) when that happens.
- **Memory.** A read is planned at up to three times the file's size beside it, within 128 MB
  split among its rows, tables, nested values and coordinates; a file past that is refused before
  it is read. Coordinates written with a few decimals or more are read whole at any size admitted
  (a position for every 8 bytes of the file, or 1,048,576 positions, whichever is more). A file of
  shorter positions can run out: the read keeps what it has, the feature it ran out in is kept
  without the shapes past that point, and the message names it and counts the features after it,
  which are left out. Rows and values past their share are left out and counted.
- **Result.** The GeoJSON returned is kept within 60 MB. Rows past that are left out, and each
  layer that loses some says how many (more than 199 such layers are said in one message). RustGIS
  takes 200 messages from a tool: past that, other notices are cut first, never one saying rows
  were left out.
- **Messages.** Text from the file that a message quotes (a system name, an airspace operation)
  is cut at 80 characters, with control, text-direction, line-separator and invisible characters
  replaced. Layer and field names made from the file are cut at 200 characters; field names cut
  alike are told apart by a number after the cut, and the cut is said.

## What it leaves out

- Digital NOTAM events, and members that only point elsewhere (`xlink:href`).
- Airspace built by subtraction or intersection, from other airspace, or from a volume given by
  reference: kept as a row without a shape.
- Arc positions given by reference (a `pointProperty` with an `xlink:href`), which are read as no
  positions. A point written inside the `pointProperty` or `pointRep` (GML's or AIXM's `Point` or
  `ElevatedPoint`) is read.
- An arc by its center whose radius has no unit, or a unit it doesn't know: its ring isn't drawn
  (said). One whose start and end angles are the same is drawn as its one point (said).
- Z and M values: the layers keep x and y.
- Geometry in a coordinate system other than WGS 84 longitude/latitude and a list of geographic
  datums (NAD83, ETRS89 and others), which is read as WGS 84 and said. Projected systems aren't
  read.
- A SNAPSHOT's end, and changes between a SNAPSHOT's instant and the date asked (said).
- A ring that names a border by the curve of another time slice (said).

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

## Develop

You need [Rust](https://rustup.rs) and Python 3.11 or later.

```sh
rustup target add wasm32-unknown-unknown
cargo test                                          # the reader's tests, on your computer
cargo fmt && cargo clippy --target wasm32-unknown-unknown -- -D warnings
python scripts/package.py                           # build, check as the registry does, package into dist/
python scripts/smoke.py                             # load the package in rustgis-cli and read tests/data/donlon-aixm.xml
cargo run --release --example read -- message.xml 2026-01-15   # read a file natively, with timings
```

`tests/data` holds two small AIXM messages the tests read; see
[its attribution](tests/data/ATTRIBUTION.md).

To release, bump `version` in `plugin.json` and `Cargo.toml`, commit, and push a matching tag
(`v0.1.0`). The release workflow builds, checks and publishes the package.

## License

Apache-2.0. The reader and the helpers it uses come from RustGIS (Apache-2.0); see
[NOTICE](NOTICE). The module is built from crates under the MIT license (quick-xml, roxmltree,
geographiclib-rs, libm, memchr, serde, serde_json, itoa, zmij and the rustgis-plugin SDK): their
notices are in [THIRD-PARTY-LICENSES](THIRD-PARTY-LICENSES), which the `.rgplugin` package carries
beside `LICENSE` and `NOTICE`. Update it when the dependencies change.
