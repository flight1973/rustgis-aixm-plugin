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
correction of each, the BASELINE in force, the PERMDELTAs since, and the TEMPDELTAs in force that
day. A feature with no BASELINE is shown as its nearest SNAPSHOT, and that is said.

- A layer per feature kind, and one per geometry property for a kind with several (an airport's
  reference point and its boundary). Runways, runway directions and routes are tables.
- Every value a feature holds, as columns. Nested records become columns named by their path
  (`authority_1_type`), with units, `nilReason`, references (the identifier and title they name)
  and other attributes.
- Arcs and circles are drawn on the WGS 84 ellipsoid to within a meter, geodesic edges along the
  geodesic. Airspace is drawn from its BASE volume, or its BASE and UNION volumes as parts.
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
| `at` | The effective date, UTC unless it says its zone: `2026-01-15` or `2026-01-15T12:00Z`. Required: a plugin can't read the computer's clock, so it can't default to today. |

```sh
rustgis-cli run --sample \
  --cmd 'gp.run={"tool": "plugin:aixm/read-aixm", "params": {"file": "Donlon.xml", "at": "2026-01-15"}}' \
  --cmd 'share.exportMap={"path": "donlon.png"}'
```

## Limits

- **Size.** RustGIS hands a plugin files of up to 64 MB, but a tool also has a budget of work
  (its fuel) and 512 MB of memory. A dense message of about 10 MB reads within the budget; much
  larger ones stop with "it ran too long and was stopped". Read a smaller extract (one kind of
  feature, or one region) when that happens.
- **Result.** The GeoJSON returned is kept within 60 MB. Rows past that are left out, and each
  layer that loses some says how many.

## What it leaves out

- Digital NOTAM events, and members that only point elsewhere (`xlink:href`).
- Airspace built by subtraction or intersection, from other airspace, or from a volume given by
  reference: kept as a row without a shape.
- Arc positions given by reference (`pointProperty`), which are read as no positions.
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
Point", "Geoborder for Airspace Border", "Vertical Limits", "Multiple volumes"). Geometry is GML 3.2.1
(OGC 07-036) as the AIXM GML profile allows it (OGC 12-028r1). I followed those, not any other
project's code.

## Develop

You need [Rust](https://rustup.rs) and Python 3.11 or later.

```sh
rustup target add wasm32-unknown-unknown
cargo test                                          # the reader's tests, on your computer
cargo fmt && cargo clippy --target wasm32-unknown-unknown -- -D warnings
python scripts/package.py                           # build, check as the registry does, package into dist/
python scripts/smoke.py                             # load the package in rustgis-cli
cargo run --release --example read -- message.xml 2026-01-15   # read a file natively, with timings
```

`tests/data` holds two small AIXM messages the tests read; see
[its attribution](tests/data/ATTRIBUTION.md).

To release, bump `version` in `plugin.json` and `Cargo.toml`, commit, and push a matching tag
(`v0.1.0`). The release workflow builds, checks and publishes the package.

## License

Apache-2.0. The reader and the helpers it uses come from RustGIS (Apache-2.0); see
[NOTICE](NOTICE).
