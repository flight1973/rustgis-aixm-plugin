//! A read's layers as what a plugin tool returns: a GeoJSON FeatureCollection for each layer with
//! shapes, the same for each table (rows without shapes), and the read's messages.
//!
//! RustGIS takes at most [`MAX_MESSAGES`] messages from a tool. The GeoJSON is kept within a
//! budget: rows past it are left out, and each layer that loses some says how many.
//! [`tool_output`] uses the WebAssembly plugin's, [`MAX_REPLY_BYTES`]: RustGIS takes replies of
//! at most 128 MiB from a WebAssembly plugin, and the module has 512 MB for the file, the read and
//! the reply together. [`tool_output_within`] takes the caller's: AIXM (Desktop) gives 240 MiB,
//! under the 256 MiB line RustGIS reads from a process plugin. The JSON is built here, each value moved into place once, rather than with the SDK's
//! `ToolOutput` and `geojson` helpers, which copy what they are given (the `json!` macro
//! serializes a value it holds): that would double the reply's memory and the fuel it takes.

use serde_json::{Map, Value as Json};

use crate::model::{Coord, Dataset, Geometry, GeometryType, ReadReport, Value};

/// Most messages RustGIS takes from a tool.
pub const MAX_MESSAGES: usize = 200;

/// Most rows RustGIS takes in one layer or table.
pub const MAX_ROWS: usize = 5_000_000;

/// The GeoJSON a result may come to, as written: well under the 128 MiB a reply may be, and small
/// enough that the JSON values built for it and their text fit beside each other in the module's
/// memory.
pub const MAX_REPLY_BYTES: usize = 60 << 20;

/// What the reply's JSON values hold for each byte of GeoJSON they are written as, at most,
/// beside the maps each row's are kept in ([`MAP_BYTES`]): `serde_json`'s tree of the text (a value
/// for each number, a string for each name and text) takes two to three times it.
pub const REPLY_HELD_PER_BYTE: usize = 3;

/// What one map of the reply's JSON values holds however few entries it has: a node of the B-tree
/// `serde_json` keeps an object in (eleven names and values, and its links). A row is kept in two
/// (the feature and its properties) and a third for its shape: 1,896 bytes beside its values,
/// which for a row of few values (a designated point with its identifier and date, 2,240 bytes held
/// as measured) is several times its text. Each row is counted with its maps' share of
/// [`REPLY_HELD_PER_BYTE`] times the budget, so a result of many small rows keeps the rows its
/// values' memory holds, and says the rest are left out.
const MAP_BYTES: usize = 11 * (std::mem::size_of::<String>() + std::mem::size_of::<Json>()) + 16;

/// What a written position takes, at most: two numbers of up to 24 characters each (as
/// `-1.2345678901234567e-300` is written), the brackets and the commas.
const POSITION_BYTES: usize = 2 * 24 + 4;
/// The most points arcs and geodesics may add for a result of `budget` bytes
/// ([`crate::aixm::Limits::max_added_points`]): what half of it holds as written positions, so the
/// other half is left for the positions the file writes and the rows' values, and a file of many
/// arcs draws them with fewer points rather than losing rows.
pub const fn added_points_within(budget: usize) -> usize {
    budget / 2 / POSITION_BYTES
}
/// What each part of a shape (a line, a ring, a polygon) adds: its brackets and comma.
const PART_BYTES: usize = 4;
/// What a row takes besides its positions and values
/// (`{"geometry":{"coordinates":,"type":"MultiLineString"},"properties":{},"type":"Feature"},`, 88).
const ROW_BYTES: usize = 96;
/// What a FeatureCollection takes besides its rows (`{"features":[],"type":"FeatureCollection"}`).
#[cfg(test)]
const COLLECTION_BYTES: usize = 42;

/// The tool's result: the layers and tables of `read`, within [`MAX_REPLY_BYTES`] written.
pub fn tool_output(read: Vec<(Dataset, ReadReport)>) -> Json {
    tool_output_within(read, MAX_REPLY_BYTES)
}

/// [`tool_output`], the GeoJSON kept within `budget` bytes written (and its messages saying so).
pub fn tool_output_within(read: Vec<(Dataset, ReadReport)>, mut budget: usize) -> Json {
    // What the messages say the result may come to.
    let limit_mb = (budget >> 20).max(1);
    let (mut layers, mut tables) = (Vec::new(), Vec::new());
    // Each message, and whether it says rows were left out: those are never dropped to keep within
    // what RustGIS takes.
    let mut messages: Vec<(String, bool)> = Vec::new();
    // The layers that lose rows, and how many each.
    let mut losses: Vec<(String, usize)> = Vec::new();
    for (ds, report) in read {
        messages.extend(report.messages.iter().map(|m| (m.text.clone(), false)));
        let name = ds.name.clone();
        let table = ds.geometry_type == GeometryType::None;
        let (collection, left_out) = collection(ds, &mut budget);
        if left_out > 0 {
            losses.push((name.clone(), left_out));
            let rows = if left_out == 1 { "1 row is" } else { "rows are" };
            let n = if left_out == 1 { String::new() } else { format!("{left_out} ") };
            messages.push((
                format!(
                    "{name}: {n}{rows} left out: the result would pass the {} MB this plugin's result may come to, counting the memory each row's values take (read a smaller extract of the message)",
                    limit_mb
                ),
                true,
            ));
        }
        let mut entry = Map::new();
        entry.insert("name".into(), Json::String(name));
        entry.insert("geojson".into(), collection);
        if table { tables.push(Json::Object(entry)) } else { layers.push(Json::Object(entry)) }
    }
    // More layers losing rows than messages may be said: one message says them all, so neither they
    // nor the count of messages not shown are cut.
    if losses.len() > MAX_MESSAGES - 1 {
        messages.retain(|(_, loss)| !*loss);
        let rows: usize = losses.iter().map(|(_, n)| n).sum();
        let first: Vec<String> = losses.iter().take(3).map(|(name, n)| format!("{name} ({n})")).collect();
        messages.push((
            format!(
                "rows left out of {} layers ({rows} rows: {}, …): the result would pass the {} MB this plugin's result may come to (read a smaller extract of the message)",
                losses.len(),
                first.join(", "),
                limit_mb
            ),
            true,
        ));
    }
    let mut messages = if messages.len() > MAX_MESSAGES {
        // The last of the others go first, so the rows left out are always said.
        let kept = MAX_MESSAGES - 1;
        let mut others = kept.saturating_sub(messages.iter().filter(|(_, loss)| *loss).count());
        let more = messages.len() - kept;
        let mut out: Vec<String> = messages
            .into_iter()
            .filter(|(_, loss)| {
                *loss || {
                    let keep = others > 0;
                    others = others.saturating_sub(1);
                    keep
                }
            })
            .map(|(m, _)| m)
            .collect();
        out.push(format!("{more} more messages aren't shown: RustGIS takes at most {MAX_MESSAGES} from a tool"));
        out
    } else {
        messages.into_iter().map(|(m, _)| m).collect()
    };
    messages.truncate(MAX_MESSAGES);
    // As the SDK's `ToolOutput` writes it.
    let mut out = Map::new();
    out.insert("layers".into(), Json::Array(layers));
    out.insert("tables".into(), Json::Array(tables));
    out.insert("messages".into(), Json::Array(messages.into_iter().map(Json::String).collect()));
    Json::Object(out)
}

/// A dataset's rows as a FeatureCollection, as many as `budget` holds (each counted at the most it
/// is written as, and its maps' share of the memory its values take), and how many were left out.
/// The first row carries every column, null where it has no value, so RustGIS makes every field;
/// the others carry their values only.
fn collection(ds: Dataset, budget: &mut usize) -> (Json, usize) {
    let total = ds.features.len();
    let mut features = Vec::with_capacity(total.min(MAX_ROWS));
    let mut left_out = 0;
    for (i, f) in ds.features.into_iter().enumerate() {
        let maps = 2 + usize::from(f.geometry.is_some());
        let cost = ROW_BYTES
            + (maps * MAP_BYTES).div_ceil(REPLY_HELD_PER_BYTE)
            + f.geometry.as_ref().map_or(0, |g| g.positions() * POSITION_BYTES + parts(g) * PART_BYTES)
            + ds.fields.iter().zip(&f.attrs).map(|(field, v)| value_bytes(&field.name, v, i == 0)).sum::<usize>();
        if i >= MAX_ROWS || cost > *budget {
            left_out = total - i;
            break;
        }
        *budget -= cost;
        let mut props = Map::new();
        for (field, v) in ds.fields.iter().zip(f.attrs) {
            let json = match v {
                Value::Null if i > 0 => continue,
                Value::Null => Json::Null,
                Value::Int(n) => Json::from(n),
                Value::Float(x) => Json::from(x),
                Value::Text(t) => Json::String(t),
            };
            props.insert(field.name.clone(), json);
        }
        let mut feature = Map::new();
        feature.insert("type".into(), Json::from("Feature"));
        feature.insert("geometry".into(), f.geometry.as_ref().map_or(Json::Null, geometry));
        feature.insert("properties".into(), Json::Object(props));
        features.push(Json::Object(feature));
    }
    let mut fc = Map::new();
    fc.insert("type".into(), Json::from("FeatureCollection"));
    fc.insert("features".into(), Json::Array(features));
    (Json::Object(fc), left_out)
}

/// What a value takes written with its name (`"name":"value",`), a null only on the first row; a
/// text's quotes and backslashes counted as escaped, and other characters below a space as `\u00XX`.
fn value_bytes(name: &str, v: &Value, first: bool) -> usize {
    let text = |s: &str| {
        s.len()
            + s.bytes()
                .map(|b| {
                    if b == b'"' || b == b'\\' {
                        1
                    } else if b < 0x20 {
                        5
                    } else {
                        0
                    }
                })
                .sum::<usize>()
    };
    let value = match v {
        Value::Null if !first => return 0,
        Value::Null => 4,
        Value::Int(_) | Value::Float(_) => 24,
        Value::Text(t) => text(t) + 2,
    };
    text(name) + 4 + value
}

/// How many lines, rings and polygons a shape is written with.
fn parts(g: &Geometry) -> usize {
    match g {
        Geometry::Point(_) | Geometry::MultiPoint(_) => 1,
        Geometry::Line(parts) => parts.len() + 1,
        Geometry::Polygon(polys) => polys.iter().map(|p| p.len() + 1).sum::<usize>() + 1,
    }
}

fn position(c: &Coord) -> Json {
    Json::Array(vec![Json::from(c.x), Json::from(c.y)])
}

fn positions(cs: &[Coord]) -> Json {
    Json::Array(cs.iter().map(position).collect())
}

fn rings(rs: &[Vec<Coord>]) -> Json {
    Json::Array(rs.iter().map(|r| positions(r)).collect())
}

/// A shape as a GeoJSON geometry: a line or surface of one part as a LineString or Polygon, of
/// more as a MultiLineString or MultiPolygon.
fn geometry(g: &Geometry) -> Json {
    let (kind, coordinates) = match g {
        Geometry::Point(c) => ("Point", position(c)),
        Geometry::MultiPoint(cs) => ("MultiPoint", positions(cs)),
        Geometry::Line(parts) => match parts.as_slice() {
            [one] => ("LineString", positions(one)),
            _ => ("MultiLineString", rings(parts)),
        },
        Geometry::Polygon(polys) => match polys.as_slice() {
            [one] => ("Polygon", rings(one)),
            _ => ("MultiPolygon", Json::Array(polys.iter().map(|p| rings(p)).collect())),
        },
    };
    let mut m = Map::new();
    m.insert("type".into(), Json::from(kind));
    m.insert("coordinates".into(), coordinates);
    Json::Object(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Field, FieldType};
    use serde_json::json;

    fn dataset(name: &str, rows: usize) -> Dataset {
        let mut ds = Dataset::new(
            name,
            GeometryType::Point,
            vec![Field::new("identifier", FieldType::Text), Field::new("n", FieldType::Integer), Field::new("note", FieldType::Text)],
        );
        for i in 0..rows {
            ds.push_next(Some(Geometry::Point(Coord::new(1.5, 2.0))), vec![Value::Text(format!("p{i}")), Value::Int(i as i64)]);
        }
        ds
    }

    #[test]
    fn layers_tables_and_messages_are_returned() {
        let mut report = ReadReport::default();
        report.messages.push("a notice");
        let mut table = Dataset::new("t Runway", GeometryType::None, vec![Field::new("length", FieldType::Double)]);
        table.push_next(None, vec![Value::Float(3200.5)]);
        let out = tool_output(vec![(dataset("t DesignatedPoint", 2), report), (table, ReadReport::default())]);
        assert_eq!(out["messages"], json!(["a notice"]));
        let layer = &out["layers"][0];
        assert_eq!(layer["name"], "t DesignatedPoint");
        let features = &layer["geojson"]["features"];
        assert_eq!(features[0]["geometry"], json!({"type": "Point", "coordinates": [1.5, 2.0]}));
        // Every column on the first row, nulls too; only values on the rest.
        let keys: Vec<&String> = features[0]["properties"].as_object().map(|p| p.keys().collect()).unwrap_or_default();
        assert_eq!(keys, ["identifier", "n", "note"]);
        assert_eq!(features[0]["properties"]["note"], Json::Null);
        assert_eq!(features[1]["properties"], json!({"identifier": "p1", "n": 1}));
        assert_eq!(out["tables"][0]["name"], "t Runway");
        assert_eq!(out["tables"][0]["geojson"]["features"][0]["geometry"], Json::Null);
        assert_eq!(out["tables"][0]["geojson"]["features"][0]["properties"]["length"], 3200.5);
    }

    #[test]
    fn rows_past_the_reply_size_are_left_out_and_said() {
        let out = tool_output_within(vec![(dataset("t DesignatedPoint", 100), ReadReport::default())], 2000);
        let kept = out["layers"][0]["geojson"]["features"].as_array().map_or(0, Vec::len);
        assert!(kept > 0 && kept < 100, "{kept}");
        let said = out["messages"][0].as_str().unwrap_or_default();
        assert!(said.starts_with(&format!("t DesignatedPoint: {} rows are left out", 100 - kept)), "{said}");
        // Within it, nothing is said.
        let out = tool_output(vec![(dataset("t DesignatedPoint", 100), ReadReport::default())]);
        assert_eq!(out["messages"], json!([]));
    }

    #[test]
    fn small_rows_are_counted_with_the_maps_their_values_are_kept_in() {
        // Three maps a row with a shape (the feature, its geometry, its properties): 1,896 bytes as
        // the docs say with serde_json's values as built now, counted from the sizes of a key and a
        // value whatever they are. Rows of a point and two values each are kept only as many as the
        // memory set aside for the values (REPLY_HELD_PER_BYTE times the budget) holds their maps,
        // and the rest are said.
        assert_eq!(3 * MAP_BYTES, 3 * (11 * (std::mem::size_of::<String>() + std::mem::size_of::<Json>()) + 16));
        let budget = 1 << 20;
        let out = tool_output_within(vec![(dataset("t DesignatedPoint", 10_000), ReadReport::default())], budget);
        let kept = out["layers"][0]["geojson"]["features"].as_array().map_or(0, Vec::len);
        let written = out["layers"][0]["geojson"].to_string().len();
        assert!(kept > 0 && kept * 3 * MAP_BYTES <= REPLY_HELD_PER_BYTE * budget, "{kept}");
        assert!(written * 3 < budget, "their text is under a third of the budget: the maps limit them, not the text ({written})");
        let said = out["messages"][0].as_str().unwrap_or_default();
        assert!(said.ends_with("counting the memory each row's values take (read a smaller extract of the message)"), "{said}");
    }

    #[test]
    fn rows_left_out_say_the_budget_they_were_kept_within() {
        let read = || vec![(dataset("t DesignatedPoint", 300_000), ReadReport::default())];
        let said = |out: &Json| out["messages"][0].as_str().unwrap_or_default().to_string();
        let out = tool_output_within(read(), 3 << 20);
        assert!(said(&out).contains("would pass the 3 MB this plugin's result may come to"), "{}", said(&out));
        let out = tool_output_within(read(), 5 << 20);
        assert!(said(&out).contains("would pass the 5 MB this plugin's result may come to"), "{}", said(&out));
    }

    #[test]
    fn messages_past_what_rustgis_takes_are_counted() {
        let mut report = ReadReport::default();
        for i in 0..250 {
            report.messages.push(format!("notice {i}"));
        }
        let out = tool_output(vec![(dataset("t DesignatedPoint", 1), report)]);
        let said = out["messages"].as_array().cloned().unwrap_or_default();
        assert_eq!(said.len(), MAX_MESSAGES);
        assert_eq!(said[MAX_MESSAGES - 1], "51 more messages aren't shown: RustGIS takes at most 200 from a tool");
    }

    #[test]
    fn rows_left_out_are_said_however_many_other_messages_there_are() {
        let mut report = ReadReport::default();
        for i in 0..250 {
            report.messages.push(format!("notice {i}"));
        }
        let out = tool_output_within(vec![(dataset("t DesignatedPoint", 100), report)], 2000);
        let said: Vec<String> =
            out["messages"].as_array().cloned().unwrap_or_default().into_iter().filter_map(|m| m.as_str().map(str::to_string)).collect();
        assert_eq!(said.len(), MAX_MESSAGES);
        assert!(said.iter().any(|m| m.starts_with("t DesignatedPoint: ") && m.contains("left out")), "{:?}", &said[190..]);
        assert_eq!(said[MAX_MESSAGES - 1], "52 more messages aren't shown: RustGIS takes at most 200 from a tool");
        assert_eq!(said[0], "notice 0");
    }

    #[test]
    fn rows_left_out_of_more_layers_than_messages_are_said_in_one() {
        let read: Vec<(Dataset, ReadReport)> = (0..250)
            .map(|i| {
                let mut report = ReadReport::default();
                report.messages.push(format!("notice {i}"));
                (dataset(&format!("t L{i}"), 10), report)
            })
            .collect();
        let out = tool_output_within(read, 2000);
        let said: Vec<String> =
            out["messages"].as_array().cloned().unwrap_or_default().into_iter().filter_map(|m| m.as_str().map(str::to_string)).collect();
        assert_eq!(said.len(), MAX_MESSAGES);
        let merged: Vec<&String> = said.iter().filter(|m| m.starts_with("rows left out of ")).collect();
        assert_eq!(merged.len(), 1, "{merged:?}");
        let lost =
            250 * 10 - out["layers"].as_array().unwrap().iter().map(|l| l["geojson"]["features"].as_array().unwrap().len()).sum::<usize>();
        let losing = out["layers"].as_array().unwrap().iter().filter(|l| l["geojson"]["features"].as_array().unwrap().len() < 10).count();
        assert!(merged[0].starts_with(&format!("rows left out of {losing} layers ({lost} rows: t L")), "{}", merged[0]);
        assert!(!said.iter().any(|m| m.contains(": 10 rows are left out")), "{said:?}");
        assert_eq!(said[MAX_MESSAGES - 1], "52 more messages aren't shown: RustGIS takes at most 200 from a tool");
        // Fewer layers losing rows are said each in its own.
        let read: Vec<(Dataset, ReadReport)> = (0..5).map(|i| (dataset(&format!("t L{i}"), 10), ReadReport::default())).collect();
        let out = tool_output_within(read, 2000);
        let said = out["messages"].as_array().cloned().unwrap_or_default();
        assert!(!said.iter().any(|m| m.as_str().unwrap_or_default().starts_with("rows left out of")), "{said:?}");
        assert!(said.iter().all(|m| m.as_str().unwrap_or_default().contains("left out")) && !said.is_empty(), "{said:?}");
    }

    #[test]
    fn the_size_counted_for_a_shape_is_at_least_what_is_written() {
        let worst = Coord::new(-1.234_567_890_123_456_7e-300, -2.234_567_890_123_456_7e-300);
        let mut ds = Dataset::new("t", GeometryType::Polygon, vec![]);
        let ring = vec![worst; 5];
        ds.push_next(Some(Geometry::Polygon(vec![vec![ring.clone(), ring.clone()], vec![ring]])), vec![]);
        let mut budget = usize::MAX;
        let (fc, _) = collection(ds, &mut budget);
        let written = fc.to_string().len() - COLLECTION_BYTES;
        assert!(usize::MAX - budget >= written, "{} < {written}", usize::MAX - budget);
    }

    #[test]
    fn lines_and_surfaces_of_several_parts_are_multi() {
        let (a, b) = (Coord::new(0.0, 0.0), Coord::new(1.0, 1.0));
        assert_eq!(geometry(&Geometry::Line(vec![vec![a, b]]))["type"], "LineString");
        assert_eq!(geometry(&Geometry::Line(vec![vec![a, b], vec![b, a]]))["type"], "MultiLineString");
        let ring = vec![a, b, Coord::new(1.0, 0.0), a];
        assert_eq!(geometry(&Geometry::Polygon(vec![vec![ring.clone()]]))["type"], "Polygon");
        let multi = geometry(&Geometry::Polygon(vec![vec![ring.clone()], vec![ring]]));
        assert_eq!(multi["type"], "MultiPolygon");
        assert_eq!(multi["coordinates"][1][0][1], json!([1.0, 1.0]));
        assert_eq!(geometry(&Geometry::MultiPoint(vec![a, b]))["coordinates"], json!([[0.0, 0.0], [1.0, 1.0]]));
    }
}
