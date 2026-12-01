//! A read's layers as what a plugin tool returns: a GeoJSON FeatureCollection for each layer with
//! shapes, the same for each table (rows without shapes), and the read's messages.
//!
//! RustGIS takes at most [`MAX_MESSAGES`] messages and replies of at most 128 MiB from a plugin,
//! and the module has 512 MB for the file, the read and the reply together. The GeoJSON is kept
//! within [`MAX_REPLY_BYTES`]: rows past it are left out, and each layer that loses some says how
//! many. The JSON is built here, each value moved into place once, rather than with the SDK's
//! `ToolOutput` and `geojson` helpers, which copy what they are given (the `json!` macro
//! serializes a value it holds): that would double the reply's memory and the fuel it takes.

use rustgis_plugin::{Map, Value as Json};

use crate::model::{Coord, Dataset, Geometry, GeometryType, ReadReport, Value};

/// Most messages RustGIS takes from a tool.
pub const MAX_MESSAGES: usize = 200;

/// Most rows RustGIS takes in one layer or table.
pub const MAX_ROWS: usize = 5_000_000;

/// The GeoJSON a result may come to, as written: well under the 128 MiB a reply may be, and small
/// enough that the JSON values built for it and their text fit beside each other in the module's
/// memory.
pub const MAX_REPLY_BYTES: usize = 60 << 20;

/// What a written position takes, at most: `[-179.12345678901234,-89.12345678901234],`.
const POSITION_BYTES: usize = 44;
/// What a row takes besides its positions and values (`{"type":"Feature",…}`).
const ROW_BYTES: usize = 64;

/// The tool's result: the layers and tables of `read`, within [`MAX_REPLY_BYTES`] written.
pub fn tool_output(read: Vec<(Dataset, ReadReport)>) -> Json {
    tool_output_within(read, MAX_REPLY_BYTES)
}

/// [`tool_output`], the GeoJSON kept within `budget` bytes written.
pub fn tool_output_within(read: Vec<(Dataset, ReadReport)>, mut budget: usize) -> Json {
    let (mut layers, mut tables) = (Vec::new(), Vec::new());
    let mut messages: Vec<String> = Vec::new();
    for (ds, report) in read {
        messages.extend(report.messages.iter().map(|m| m.text.clone()));
        let name = ds.name.clone();
        let table = ds.geometry_type == GeometryType::None;
        let (collection, left_out) = collection(ds, &mut budget);
        if left_out > 0 {
            let rows = if left_out == 1 { "1 row is" } else { "rows are" };
            let n = if left_out == 1 { String::new() } else { format!("{left_out} ") };
            messages.push(format!(
                "{name}: {n}{rows} left out: the result would pass the {} MB a plugin's result may come to (read a smaller extract of the message)",
                MAX_REPLY_BYTES >> 20
            ));
        }
        let mut entry = Map::new();
        entry.insert("name".into(), Json::String(name));
        entry.insert("geojson".into(), collection);
        if table { tables.push(Json::Object(entry)) } else { layers.push(Json::Object(entry)) }
    }
    if messages.len() > MAX_MESSAGES {
        let more = messages.len() - (MAX_MESSAGES - 1);
        messages.truncate(MAX_MESSAGES - 1);
        messages.push(format!("{more} more messages aren't shown: RustGIS takes at most {MAX_MESSAGES} from a tool"));
    }
    // As the SDK's `ToolOutput` writes it.
    let mut out = Map::new();
    out.insert("layers".into(), Json::Array(layers));
    out.insert("tables".into(), Json::Array(tables));
    out.insert("messages".into(), Json::Array(messages.into_iter().map(Json::String).collect()));
    Json::Object(out)
}

/// A dataset's rows as a FeatureCollection, as many as `budget` holds, and how many were left out.
/// The first row carries every column, null where it has no value, so RustGIS makes every field;
/// the others carry their values only.
fn collection(ds: Dataset, budget: &mut usize) -> (Json, usize) {
    let total = ds.features.len();
    let mut features = Vec::with_capacity(total.min(MAX_ROWS));
    let mut left_out = 0;
    for (i, f) in ds.features.into_iter().enumerate() {
        let cost = ROW_BYTES
            + f.geometry.as_ref().map_or(0, Geometry::positions) * POSITION_BYTES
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
    use rustgis_plugin::json;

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
