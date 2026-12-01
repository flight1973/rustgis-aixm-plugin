//! AIXM (Web): reads AIXM 5.1, 5.1.1 and 5.2 messages (and the FAA's NASR subscriber files of AIXM
//! 5.1) into RustGIS, a layer per feature kind, each feature as it is on an effective date. The
//! WebAssembly plugin, sandboxed: it runs in the desktop app, on the command line and in the web app.
//!
//! One tool, `read-aixm`, takes the message as a `file` parameter (RustGIS hands it over in the
//! request, at most 64 MB) and the effective date as text, and returns the layers and tables the
//! shared reader gives ([`aixm_reader::aixm::read`]) as GeoJSON, with everything the read left out
//! or approximated in its messages.
//!
//! ```text
//! rustgis-cli run --no-plugins --plugin dist/aixm-web --sample \
//!   --cmd 'gp.run={"tool": "plugin:aixm-web/read-aixm", "params": {"file": "donlon.xml", "at": "2026-01-15"}}'
//! ```

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use aixm_reader::{aixm, output};
use rustgis_plugin::{Kind, Request, Value};

fn handle(req: Request) -> Result<Value, String> {
    match (req.kind, req.id.as_str()) {
        (Kind::Tool, "read-aixm") => read_aixm(req),
        (_, other) => Err(format!("AIXM has no '{other}'")),
    }
}

rustgis_plugin::export!(handle);

/// The `read-aixm` tool: its file read at its date.
pub fn read_aixm(mut req: Request) -> Result<Value, String> {
    if req.params.get("at").is_some_and(|v| !v.is_null() && !v.is_string()) {
        return Err("'at' must be text: the effective date, written like 2026-01-15 or 2026-01-15T12:00Z".into());
    }
    let at = req.str("at").map(str::trim).filter(|t| !t.is_empty()).ok_or(
        "'at' is required: the effective date, written like 2026-01-15 or 2026-01-15T12:00Z (a plugin can't read the computer's clock, so it doesn't default to today)",
    )?;
    let opts = aixm::Options::at_text(at)?;
    let (name, bytes) = take_file(&mut req, "file")?;
    // The request's other parts aren't needed any more: room for the read.
    drop(req);
    let read = aixm::read(&name, &bytes, &opts).map_err(|e| e.to_string())?;
    // The layers hold their own values: the file's bytes aren't needed for the result.
    drop(bytes);
    Ok(output::tool_output(read))
}

/// The file a `file` parameter names, taken out of the request and decoded in its base64 text's
/// own memory, as the SDK's `Request::take_file` does, but with a table a character, which takes a
/// fraction of the fuel on a file of tens of megabytes.
fn take_file(req: &mut Request, param: &str) -> Result<(String, Vec<u8>), String> {
    let Some(mut f) = req.files.remove(param) else {
        return Err(match req.str(param).filter(|s| !s.is_empty()) {
            // A file named but not sent: a RustGIS older than file parameters.
            Some(_) => format!("'{param}': this RustGIS doesn't hand plugins files; update RustGIS"),
            None => format!("'{param}' is required"),
        });
    };
    let name = f.get("name").and_then(Value::as_str).unwrap_or("file").to_string();
    let data = match f.get_mut("data").map(Value::take) {
        Some(Value::String(data)) => data,
        _ => return Err(format!("'{param}': the file has no contents")),
    };
    let bytes = base64_decode_in_place(data.into_bytes()).ok_or_else(|| format!("'{param}': the file's contents aren't base64"))?;
    Ok((name, bytes))
}

/// Decodes standard, padded base64 in its own buffer (each 4 characters become at most 3 bytes,
/// written behind what is still to be read); `None` for anything else.
fn base64_decode_in_place(mut b: Vec<u8>) -> Option<Vec<u8>> {
    const BAD: u8 = 0xff;
    const TABLE: [u8; 256] = {
        let mut t = [BAD; 256];
        let abc = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut i = 0;
        while i < 64 {
            t[abc[i] as usize] = i as u8;
            i += 1;
        }
        t
    };
    if !b.len().is_multiple_of(4) {
        return None;
    }
    // Padding only at the very end: `xx==` or `xxx=`.
    let pad = match b.as_slice() {
        [.., b'=', b'='] => 2,
        [.., b'='] => 1,
        _ => 0,
    };
    let full = b.len() / 4 - usize::from(pad > 0);
    let mut written = 0;
    for i in 0..full {
        let Some(&[c0, c1, c2, c3]) = b.get(4 * i..4 * i + 4) else { return None };
        let v = [TABLE[usize::from(c0)], TABLE[usize::from(c1)], TABLE[usize::from(c2)], TABLE[usize::from(c3)]];
        if v.contains(&BAD) {
            return None;
        }
        let n = (u32::from(v[0]) << 18) | (u32::from(v[1]) << 12) | (u32::from(v[2]) << 6) | u32::from(v[3]);
        let out = b.get_mut(written..written + 3)?;
        out.copy_from_slice(&[(n >> 16) as u8, (n >> 8) as u8, n as u8]);
        written += 3;
    }
    if pad > 0 {
        let last = b.len() - 4;
        let Some(&[c0, c1, c2, _]) = b.get(last..last + 4) else { return None };
        let c2 = if pad == 2 { b'A' } else { c2 };
        let v = [TABLE[usize::from(c0)], TABLE[usize::from(c1)], TABLE[usize::from(c2)]];
        if v.contains(&BAD) {
            return None;
        }
        let n = (u32::from(v[0]) << 18) | (u32::from(v[1]) << 12) | (u32::from(v[2]) << 6);
        let tail = [(n >> 16) as u8, (n >> 8) as u8];
        let keep = 3 - pad;
        b.get_mut(written..written + keep)?.copy_from_slice(tail.get(..keep)?);
        written += keep;
    }
    b.truncate(written);
    b.shrink_to_fit();
    Some(b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustgis_plugin::{Map, json};

    /// Standard, padded base64, as RustGIS sends a file.
    fn base64(bytes: &[u8]) -> String {
        const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let mut out = String::new();
        for chunk in bytes.chunks(3) {
            let b = [chunk[0], chunk.get(1).copied().unwrap_or(0), chunk.get(2).copied().unwrap_or(0)];
            let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
            for k in 0..4 {
                if k <= chunk.len() {
                    out.push(char::from(ABC[(n >> (18 - 6 * k) & 63) as usize]));
                } else {
                    out.push('=');
                }
            }
        }
        out
    }

    /// The tool's request for `name` holding `bytes`, read at `at`.
    fn request(name: &str, bytes: &[u8], at: Option<&str>) -> Request {
        let mut files = Map::new();
        files.insert("file".into(), json!({"name": name, "data": base64(bytes)}));
        let mut params = json!({"file": name});
        if let Some(at) = at {
            params["at"] = json!(at);
        }
        Request {
            kind: Kind::Tool,
            id: "read-aixm".into(),
            params,
            layers: Map::new(),
            files,
            lang: "en".into(),
            panel: Map::new(),
            panel_changed: Vec::new(),
        }
    }

    const DONLON: &[u8] = include_bytes!("../../../crates/aixm-reader/tests/data/donlon-aixm.xml");
    const DFS: &[u8] = include_bytes!("../../../crates/aixm-reader/tests/data/dfs-airspace-aixm.xml");

    /// Each layer or table the tool returns: its name, and its rows' geometry types.
    fn returned(out: &Value, kind: &str) -> Vec<(String, Vec<String>)> {
        out[kind]
            .as_array()
            .map(|a| a.as_slice())
            .unwrap_or_default()
            .iter()
            .map(|l| {
                let types = l["geojson"]["features"]
                    .as_array()
                    .map(|a| a.as_slice())
                    .unwrap_or_default()
                    .iter()
                    .map(|f| f["geometry"]["type"].as_str().unwrap_or("none").to_string())
                    .collect();
                (l["name"].as_str().unwrap_or_default().to_string(), types)
            })
            .collect()
    }

    fn messages(out: &Value) -> Vec<String> {
        out["messages"].as_array().map(|a| a.as_slice()).unwrap_or_default().iter().filter_map(|m| m.as_str().map(str::to_string)).collect()
    }

    fn rows(types: &[&str]) -> Vec<String> {
        types.iter().map(|t| t.to_string()).collect()
    }

    #[test]
    fn the_donlon_sample_gives_its_layers_and_says_what_it_leaves_out() {
        let out = handle(request("donlon-aixm.xml", DONLON, Some("2026-01-15"))).unwrap();
        assert_eq!(
            returned(&out, "layers"),
            [
                ("donlon-aixm Airspace".to_string(), rows(&["Polygon", "Polygon", "none"])),
                ("donlon-aixm DesignatedPoint".to_string(), rows(&["Point"])),
                ("donlon-aixm RouteSegment".to_string(), rows(&["LineString"])),
                ("donlon-aixm AirportHeliport ARP".to_string(), rows(&["Point"])),
                ("donlon-aixm AirportHeliport aviationBoundary".to_string(), rows(&["Polygon"])),
                ("donlon-aixm VerticalStructure".to_string(), rows(&["Point"; 5])),
                ("donlon-aixm Navaid".to_string(), rows(&["Point"])),
            ]
        );
        assert_eq!(returned(&out, "tables"), [("donlon-aixm Runway".to_string(), rows(&["none"]))]);
        assert_eq!(
            messages(&out),
            [
                "donlon-aixm Airspace: 1 airspace built from other airspace or by subtraction or intersection is kept without a shape, not drawn (contributorAirspace)",
                "donlon-aixm Airspace: 2 features have arcs or circles, drawn as points along them within a meter",
            ]
        );
        // Values keep their types, and the first row names every column.
        let point = &out["layers"][1]["geojson"]["features"][0];
        assert_eq!(point["properties"]["designator"], "ABOLA");
        assert_eq!(point["properties"]["identifier"], "9fcb360c-6933-46d6-9c85-a337202efe70");
        assert_eq!(point["geometry"]["coordinates"], json!([-35.17, 45.71]));
        let arp = &out["layers"][3]["geojson"]["features"][0]["properties"];
        assert_eq!((&arp["elevation"], &arp["elevation_uom"]), (&json!(30), &json!("M")));
        assert!(arp.as_object().is_some_and(|p| p.contains_key("validTo")), "{arp}");
        assert_eq!(out["tables"][0]["geojson"]["features"][0]["properties"]["nominalLength"], 3200);
    }

    #[test]
    fn the_dfs_sample_follows_its_border_and_says_so() {
        let out = handle(request("dfs-airspace-aixm.xml", DFS, Some("2026-11-23"))).unwrap();
        assert_eq!(
            returned(&out, "layers"),
            [
                ("dfs-airspace-aixm GeoBorder".to_string(), rows(&["LineString"])),
                ("dfs-airspace-aixm Airspace".to_string(), rows(&["Polygon", "Polygon"])),
            ]
        );
        assert!(returned(&out, "tables").is_empty());
        assert_eq!(
            messages(&out),
            [
                "dfs-airspace-aixm GeoBorder: 1 feature is a SNAPSHOT: its state at its own instant, which may not be its state on the date asked (one later than that date may not have existed on it)",
                "dfs-airspace-aixm Airspace: 1 feature has arcs or circles, drawn as points along them within a meter",
                "dfs-airspace-aixm Airspace: 1 border given by reference is drawn along the GeoBorder it names, between the points on it nearest those either side (AIXM leaves this cut to the reader)",
                "dfs-airspace-aixm Airspace: 2 features are SNAPSHOTs: their state at their own instant, which may not be their state on the date asked (those later than that date may not have existed on it)",
            ]
        );
    }

    #[test]
    fn a_request_without_a_date_a_file_or_an_aixm_message_is_refused_and_says_why() {
        let e = handle(request("donlon-aixm.xml", DONLON, None)).unwrap_err();
        assert!(e.contains("'at' is required") && e.contains("2026-01-15"), "{e}");
        let e = handle(request("donlon-aixm.xml", DONLON, Some(" "))).unwrap_err();
        assert!(e.contains("'at' is required"), "{e}");
        let e = handle(request("donlon-aixm.xml", DONLON, Some("next tuesday"))).unwrap_err();
        assert!(e.contains("isn't a date"), "{e}");
        // A year, or a year and month, isn't a day.
        for partial in ["2026", "2026-01", "2026/01"] {
            let e = handle(request("donlon-aixm.xml", DONLON, Some(partial))).unwrap_err();
            assert!(e.contains("isn't a date"), "{partial}: {e}");
        }
        let mut number = request("donlon-aixm.xml", DONLON, None);
        number.params["at"] = json!(20260115);
        let e = handle(number).unwrap_err();
        assert!(e.contains("'at' must be text"), "{e}");
        let mut no_file = request("donlon-aixm.xml", DONLON, Some("2026-01-15"));
        no_file.files.clear();
        assert!(handle(no_file).unwrap_err().contains("'file'"));
        let e = handle(request("a.kml", b"<kml xmlns=\"http://www.opengis.net/kml/2.2\"/>", Some("2026-01-15"))).unwrap_err();
        assert!(e.contains("not an AIXM message"), "{e}");
        // A date nothing is in force on says why there is nothing to add.
        let e = handle(request("donlon-aixm.xml", DONLON, Some("1990-01-01"))).unwrap_err();
        assert!(e.contains("nothing to add") && e.contains("not in force"), "{e}");
        let mut other = request("donlon-aixm.xml", DONLON, Some("2026-01-15"));
        other.id = "centroids".into();
        assert!(handle(other).unwrap_err().contains("no 'centroids'"));
    }

    #[test]
    fn files_decode_as_rustgis_sends_them() {
        for plain in ["", "f", "fo", "foo", "foob", "fooba", "foobar"] {
            assert_eq!(base64_decode_in_place(base64(plain.as_bytes()).into_bytes()).as_deref(), Some(plain.as_bytes()), "{plain}");
        }
        assert_eq!(base64_decode_in_place(b"+/+/".to_vec()), Some(vec![0xfb, 0xff, 0xbf]));
        for bad in ["abc", "a=bc", "QQ==QQ==", "Q===", "QQ=A", "Zm9v!A==", "\u{e9}AAA"] {
            assert_eq!(base64_decode_in_place(bad.as_bytes().to_vec()), None, "{bad}");
        }
        let all: Vec<u8> = (0..=255).collect();
        assert_eq!(base64_decode_in_place(base64(&all).into_bytes()), Some(all));
    }

    #[test]
    fn junk_files_are_errors_or_layers_never_panics() {
        let mut seed = 11u64;
        for _ in 0..50 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let cut = (seed >> 33) as usize % DFS.len();
            let _ = handle(request("t.xml", &DFS[..cut], Some("2026-11-23")));
        }
        let _ = handle(request("t.xml", &[0xff, 0xfe, 0x00, b'<'], Some("2026-11-23")));
    }
}
