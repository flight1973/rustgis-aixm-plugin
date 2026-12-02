//! AIXM (Desktop): reads AIXM 5.1, 5.1.1 and 5.2 messages (and the FAA's NASR subscriber files of
//! AIXM 5.1) into RustGIS, a layer per feature kind, each feature as it is on an effective date.
//! The process plugin: a native program, run by the desktop app and the command line (not the web
//! app), that opens the file itself, so files past the 64 MB RustGIS hands a WebAssembly plugin
//! are read, up to [`LIMITS`], with no fuel budget.
//!
//! One tool, `read-aixm`, as AIXM (Web) has, with the same parameters, except that its `file`
//! parameter is `"mode": "path"`: RustGIS sends the file's full path, not its contents.
//!
//! ```text
//! rustgis-cli run --no-plugins --plugin dist/aixm-desktop --sample \
//!   --cmd 'gp.run={"tool": "plugin:aixm-desktop/read-aixm", "params": {"file": "donlon.xml", "at": "2026-01-15"}}'
//! ```

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

mod protocol;

use aixm_reader::{aixm, output};
use protocol::Connection;
use serde_json::Value;
use std::io::{self, BufRead, Read, Write};

/// The largest file the program reads: a larger one is refused before it is read, with a way out
/// (read a smaller extract), rather than running out of memory partway.
const MAX_FILE_BYTES: usize = 512 << 20;

/// The GeoJSON a result may come to, as written: within the 256 MiB line RustGIS reads from a
/// process plugin, with room for the reply around it and its messages. Rows past it are left out,
/// and each layer that loses some says how many.
pub const REPLY_BYTES: usize = 240 << 20;

/// What the reply's JSON values hold for each byte of GeoJSON they are written as, at most:
/// `serde_json`'s tree of it (a value for each number, a map for each object) takes two to three
/// times its text. The reply is written from them as it goes, so its text is never held whole.
const REPLY_HELD_PER_BYTE: usize = 3;

/// The most a run is planned to hold at once, 2.75 GiB: the file (512 MiB), what the read holds
/// beside it ([`LIMITS`]`.planned`, at least three times the file, [`aixm::HELD_PER_BYTE`]) and
/// the reply's JSON values (three times [`REPLY_BYTES`], 720 MiB), counted as if all were held
/// together. (The file's bytes are dropped before the reply is made, and the read's layers as it
/// is made, so a run holds less: 1.8 GiB reading a 503 MB message of many values, and 2.6 GiB one
/// of 599,204 designated points, as measured. The reply's JSON values take more for a small row
/// than three times what it counts, so a message of still smaller features can pass the plan a
/// little: 2.81 GiB for 689,343 bare designated points in 503 MB.)
pub const PLANNED_TOTAL: usize = 2816 << 20;

/// What the program reads, within [`PLANNED_TOTAL`]: files of up to 512 MB, and what is left of
/// the plan once the file and the reply are counted for the read to hold beside the file. That is
/// more than three times the largest file, so the size check is the one that refuses: a file within
/// it is never refused as needing more than the read may hold. Arcs and geodesics add at most the
/// points half of [`REPLY_BYTES`] holds (2,419,790), so a file of many arcs draws them with fewer
/// points, and says so, rather than losing rows from the reply.
pub const LIMITS: aixm::Limits = aixm::Limits {
    max_file_bytes: MAX_FILE_BYTES,
    planned: PLANNED_TOTAL - MAX_FILE_BYTES - REPLY_HELD_PER_BYTE * REPLY_BYTES,
    max_file_is: "AIXM (Desktop) reads",
    max_added_points: output::added_points_within(REPLY_BYTES),
};
const _: () = assert!(
    REPLY_BYTES < 256 << 20
        && LIMITS.max_file_bytes > aixm::Limits::WEB.max_file_bytes
        && LIMITS.planned >= aixm::HELD_PER_BYTE * LIMITS.max_file_bytes
        && LIMITS.max_file_bytes + LIMITS.planned + REPLY_HELD_PER_BYTE * REPLY_BYTES <= PLANNED_TOTAL
);

/// Dispatch one ABI request. Keep application logic here and transport in protocol.rs.
fn handle<R: BufRead, W: Write>(request: &Value, host: &mut Connection<R, W>, limits: &aixm::Limits) -> Result<Value, String> {
    if request.get("abi").and_then(Value::as_u64) != Some(1) {
        return Err("request needs ABI version 1".into());
    }
    let kind = request.get("kind").and_then(Value::as_str).ok_or("request needs kind")?;
    let id = request.get("id").and_then(Value::as_str).ok_or("request needs id")?;
    match (kind, id) {
        ("tool", "read-aixm") => read_aixm(request, host, limits),
        _ => Err(format!("AIXM has no {kind} '{id}'")),
    }
}

/// The `read-aixm` tool: the file its path names, read at its date.
fn read_aixm<R: BufRead, W: Write>(request: &Value, host: &mut Connection<R, W>, limits: &aixm::Limits) -> Result<Value, String> {
    let params = request.get("params");
    let param = |name: &str| params.and_then(|p| p.get(name)).filter(|v| !v.is_null());
    if param("at").is_some_and(|v| !v.is_string()) {
        return Err("'at' must be text: the effective date, written like 2026-01-15 or 2026-01-15T12:00Z".into());
    }
    let at = param("at").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).ok_or(
        "'at' is required: the effective date, written like 2026-01-15 or 2026-01-15T12:00Z (the plugin doesn't default to today)",
    )?;
    let opts = aixm::Options::at_text(at)?;
    // With `"mode": "path"`, RustGIS sends the file's full path and no `files` entry. A RustGIS
    // older than that sends the contents instead (and only up to 64 MB): it needs updating.
    if request.get("files").and_then(|f| f.get("file")).is_some() {
        return Err("'file': this RustGIS sends the file's contents, not its path: update RustGIS to 0.7.0 or later".into());
    }
    let path = param("file").and_then(Value::as_str).filter(|p| !p.is_empty()).ok_or("'file' is required: the AIXM message to read")?;
    host.progress("Loading the file")?;
    let bytes = read_file(path, limits)?;
    host.progress("Reading the AIXM message")?;
    // The read says what it is doing as it goes; the first progress line that can't be written
    // (RustGIS closed the pipe: the run was canceled) stops the read and ends the run.
    let mut unsent = None;
    let read = aixm::read_reporting(path, &bytes, &opts, limits, &mut |step| match host.progress(step) {
        Ok(()) => true,
        Err(e) => {
            unsent = Some(e);
            false
        }
    });
    if let Some(e) = unsent {
        return Err(e);
    }
    let read = read.map_err(|e| e.to_string())?;
    // The layers hold their own values: the file's bytes aren't needed for the result.
    drop(bytes);
    host.progress("Writing the layers")?;
    Ok(output::tool_output_within(read, REPLY_BYTES))
}

/// The file at `path`, refused before it is read when it is larger than `limits` allow (or grows
/// past them while it is read).
fn read_file(path: &str, limits: &aixm::Limits) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("can't open {}: {e}", name_of(path)))?;
    let len = file.metadata().map_err(|e| format!("can't read {}: {e}", name_of(path)))?.len();
    read_sized(path, len, file, limits)
}

/// The file's name, not the folders it is in, as messages name it.
fn name_of(path: &str) -> &str {
    std::path::Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path)
}

/// The bytes of the file at `path`, read from `source`, whose metadata says it is `len` bytes:
/// refused before any is read when `len` is past `limits`, and when more than they allow come (it
/// grew while it was read).
fn read_sized(path: &str, len: u64, source: impl Read, limits: &aixm::Limits) -> Result<Vec<u8>, String> {
    aixm::check_size(path, len, limits).map_err(|e| e.to_string())?;
    let mut bytes = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    // One byte past the limit is enough to tell a file that grew.
    let most = u64::try_from(limits.max_file_bytes).unwrap_or(u64::MAX).saturating_add(1);
    source.take(most).read_to_end(&mut bytes).map_err(|e| format!("can't read {}: {e}", name_of(path)))?;
    aixm::check_size(path, bytes.len() as u64, limits).map_err(|e| e.to_string())?;
    Ok(bytes)
}

/// Serve a single invocation, reporting input and application errors over the protocol.
fn serve<R: BufRead, W: Write>(mut host: Connection<R, W>, limits: &aixm::Limits) -> Result<(), String> {
    let result = host.read().and_then(|request| handle(&request, &mut host, limits));
    host.finish(result)
}

fn main() {
    let (input, output) = (io::stdin(), io::stdout());
    // A large reply is written in one go: a buffer keeps it from being a write per value.
    if let Err(error) = serve(Connection::new(input.lock(), io::BufWriter::new(output.lock())), &LIMITS) {
        eprintln!("{error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Cursor;

    const DONLON: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/aixm-reader/tests/data/donlon-aixm.xml");

    /// The reply `handle` gives a tool request with `params`, within `limits`.
    fn run(params: Value, limits: &aixm::Limits) -> Result<Value, String> {
        let request = json!({"abi": 1, "kind": "tool", "id": "read-aixm", "params": params});
        handle(&request, &mut Connection::new(Cursor::new(""), Vec::new()), limits)
    }

    #[test]
    fn a_file_past_the_limits_is_refused_and_one_at_them_is_read() {
        let len = std::fs::metadata(DONLON).map(|m| m.len()).unwrap_or(0) as usize;
        let small = aixm::Limits { max_file_bytes: len - 1, ..LIMITS };
        let e = run(json!({"file": DONLON, "at": "2026-01-15"}), &small).unwrap_err();
        assert_eq!(e, "donlon-aixm.xml is larger than the 0 MB AIXM (Desktop) reads: read a smaller extract of it");
        let exact = aixm::Limits { max_file_bytes: len, ..LIMITS };
        assert!(run(json!({"file": DONLON, "at": "2026-01-15"}), &exact).is_ok());
    }

    /// A source that fails whenever it is read: a refusal it gives back was made before reading.
    struct Unread;
    impl Read for Unread {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::Error::other("it was read"))
        }
    }

    #[test]
    fn a_length_past_the_limits_is_refused_without_reading_and_one_within_them_is_read() {
        let limits = aixm::Limits { max_file_bytes: 2 << 20, ..LIMITS };
        let e = read_sized("/data/big.xml", (2 << 20) + 1, Unread, &limits).unwrap_err();
        assert_eq!(e, "big.xml is larger than the 2 MB AIXM (Desktop) reads: read a smaller extract of it");
        // Within the limits it is read: the source is.
        let e = read_sized("/data/big.xml", 2 << 20, Unread, &limits).unwrap_err();
        assert_eq!(e, "can't read big.xml: it was read");
        let bytes = vec![b' '; 2 << 20];
        assert_eq!(read_sized("big.xml", 2 << 20, bytes.as_slice(), &limits).map(|b| b.len()), Ok(2 << 20));
    }

    #[test]
    fn a_file_that_grows_past_the_limits_while_it_is_read_is_refused() {
        let limits = aixm::Limits { max_file_bytes: 2 << 20, ..LIMITS };
        // Its metadata said it was within them; more came.
        let bytes = vec![b' '; (2 << 20) + 10];
        let e = read_sized("/data/big.xml", 1 << 20, bytes.as_slice(), &limits).unwrap_err();
        assert_eq!(e, "big.xml is larger than the 2 MB AIXM (Desktop) reads: read a smaller extract of it");
        // One that grew but stayed within them is read whole.
        assert_eq!(read_sized("big.xml", 1 << 20, &bytes[..2 << 20], &limits).map(|b| b.len()), Ok(2 << 20));
    }

    /// The Donlon sample with a comment after its XML declaration, making it `len` bytes.
    fn donlon_padded_to(len: usize) -> Vec<u8> {
        let donlon = std::fs::read(DONLON).unwrap_or_default();
        let declaration = donlon.iter().position(|&b| b == b'>').map_or(0, |i| i + 1);
        let mut bytes = Vec::with_capacity(len);
        bytes.extend_from_slice(&donlon[..declaration]);
        bytes.extend_from_slice(b"<!--");
        bytes.resize(len - (donlon.len() - declaration) - 3, b' ');
        bytes.extend_from_slice(b"-->");
        bytes.extend_from_slice(&donlon[declaration..]);
        bytes
    }

    #[test]
    fn the_plan_admits_every_file_the_size_check_does_and_the_read_holds_no_more_than_it() {
        // A file at the limit is never refused as needing more memory than the read may hold
        // (the read is planned at three times the file, and the run within PLANNED_TOTAL, as the
        // const assertion beside LIMITS checks), and one byte more is refused by its size.
        assert!(LIMITS.plan_holds() && aixm::Limits::WEB.plan_holds());
        let e = aixm::check_size("donlon-aixm.xml", LIMITS.max_file_bytes as u64, &LIMITS);
        assert!(e.is_ok());
        let e = aixm::check_size("donlon-aixm.xml", LIMITS.max_file_bytes as u64 + 1, &LIMITS).unwrap_err().to_string();
        assert_eq!(e, "donlon-aixm.xml is larger than the 512 MB AIXM (Desktop) reads: read a smaller extract of it");
    }

    /// A message of `n` airspaces, each a circle of 1,000 km radius (about 2,200 points drawn
    /// within a meter), written in about 1,300 bytes.
    fn circles(n: usize) -> Vec<u8> {
        let ns = r#"xmlns:message="http://www.aixm.aero/schema/5.1.1/message" xmlns:aixm="http://www.aixm.aero/schema/5.1.1" xmlns:gml="http://www.opengis.net/gml/3.2""#;
        let mut text = format!("<?xml version=\"1.0\"?>\n<message:AIXMBasicMessage {ns}>");
        for i in 0..n {
            text.push_str(&format!(
                r#"<message:hasMember><aixm:Airspace gml:id="a{i}"><gml:identifier codeSpace="urn:uuid:">c{i}</gml:identifier><aixm:timeSlice><aixm:AirspaceTimeSlice gml:id="s{i}"><gml:validTime><gml:TimePeriod gml:id="t{i}"><gml:beginPosition>2025-01-01T00:00:00Z</gml:beginPosition><gml:endPosition indeterminatePosition="unknown"/></gml:TimePeriod></gml:validTime><aixm:interpretation>BASELINE</aixm:interpretation><aixm:sequenceNumber>1</aixm:sequenceNumber><aixm:correctionNumber>0</aixm:correctionNumber><aixm:geometryComponent><aixm:AirspaceGeometryComponent gml:id="g{i}"><aixm:operation>BASE</aixm:operation><aixm:operationSequence>1</aixm:operationSequence><aixm:theAirspaceVolume><aixm:AirspaceVolume gml:id="v{i}"><aixm:horizontalProjection><aixm:Surface srsName="urn:ogc:def:crs:EPSG::4326" gml:id="p{i}"><gml:patches><gml:PolygonPatch><gml:exterior><gml:Ring><gml:curveMember><aixm:Curve gml:id="k{i}"><gml:segments><gml:CircleByCenterPoint numArc="1"><gml:pos>10 {}</gml:pos><gml:radius uom="km">1000</gml:radius></gml:CircleByCenterPoint></gml:segments></aixm:Curve></gml:curveMember></gml:Ring></gml:exterior></gml:PolygonPatch></gml:patches></aixm:Surface></aixm:horizontalProjection></aixm:AirspaceVolume></aixm:theAirspaceVolume></aixm:AirspaceGeometryComponent></aixm:geometryComponent></aixm:AirspaceTimeSlice></aixm:timeSlice></aixm:Airspace></message:hasMember>"#,
                (i % 300) as i64 - 150
            ));
        }
        text.push_str("</message:AIXMBasicMessage>");
        text.into_bytes()
    }

    #[test]
    fn a_message_of_many_arcs_keeps_its_rows_drawing_them_with_fewer_points() {
        // The desktop's limits with a 2 MiB reply in place of its 240 MiB one, the points arcs add
        // tied to it as they are to REPLY_BYTES: 300 circles want about 667,000 points, past what the
        // reply holds. Every row is kept, the arcs drawn coarser, and that is said.
        let reply = 2 << 20;
        let limits = aixm::Limits { max_added_points: output::added_points_within(reply), ..LIMITS };
        let bytes = circles(300);
        let opts = aixm::Options::at_text("2026-01-15").unwrap_or_default();
        let out = output::tool_output_within(aixm::read_limited("circles.xml", &bytes, &opts, &limits).unwrap(), reply);
        let rows = out["layers"][0]["geojson"]["features"].as_array().map_or(0, Vec::len);
        assert_eq!(rows, 300, "{}", out["messages"]);
        let said = out["messages"].to_string();
        assert!(said.contains("drawn with fewer points"), "{said}");
        assert!(!said.contains("left out"), "{said}");
        // Without that cap the arcs take more points than the reply holds: rows are lost.
        let uncapped = aixm::Limits { max_added_points: usize::MAX, ..LIMITS };
        let out = output::tool_output_within(aixm::read_limited("circles.xml", &bytes, &opts, &uncapped).unwrap(), reply);
        assert!(out["layers"][0]["geojson"]["features"].as_array().map_or(0, Vec::len) < 300);
        assert!(out["messages"].to_string().contains("left out"));
    }

    /// A writer that takes as many more lines as it holds, then fails as a closed pipe does.
    struct ClosesAfter(usize);
    impl Write for ClosesAfter {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.0 == 0 {
                return Err(io::Error::from(io::ErrorKind::BrokenPipe));
            }
            self.0 -= buf.iter().filter(|&&b| b == b'\n').count().min(self.0);
            Ok(buf.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_progress_line_that_cant_be_written_stops_the_read() {
        // RustGIS takes the first two lines (loading, reading) and closes the pipe: the read's first
        // report fails, and the run ends with that error rather than reading on.
        let request = json!({"abi": 1, "kind": "tool", "id": "read-aixm", "params": {"file": DONLON, "at": "2026-01-15"}});
        let e = handle(&request, &mut Connection::new(Cursor::new(""), ClosesAfter(2)), &LIMITS).unwrap_err();
        assert!(e.starts_with("could not write plugin output"), "{e}");
        // Left open, the same run is read.
        assert!(handle(&request, &mut Connection::new(Cursor::new(""), ClosesAfter(usize::MAX)), &LIMITS).is_ok());
    }

    /// A folder of the system's temporary one, removed when it is dropped.
    struct TempFolder(std::path::PathBuf);
    impl Drop for TempFolder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn it_reads_a_file_past_the_64_mb_a_webassembly_plugin_is_handed() {
        let folder = TempFolder(std::env::temp_dir().join(format!("aixm-desktop-test-{}", std::process::id())));
        std::fs::create_dir_all(&folder.0).unwrap();
        let path = folder.0.join("donlon-large.xml");
        std::fs::write(&path, donlon_padded_to((64 << 20) + (1 << 20))).unwrap();
        let path = path.to_str().unwrap_or_default();
        let out = run(json!({"file": path, "at": "2026-01-15"}), &LIMITS).unwrap();
        assert!(!out["layers"].as_array().unwrap().is_empty(), "{out}");
        // The same file, within the web plugin's limits, is refused before it is read.
        let e = run(json!({"file": path, "at": "2026-01-15"}), &aixm::Limits::WEB).unwrap_err();
        assert_eq!(e, "donlon-large.xml is larger than the 64 MB a plugin is handed: read a smaller extract of it");
    }

    #[test]
    fn a_missing_file_a_folder_or_contents_sent_instead_of_a_path_say_why() {
        let e = run(json!({"file": "/no/such/donlon.xml", "at": "2026-01-15"}), &LIMITS).unwrap_err();
        assert!(e.starts_with("can't open donlon.xml:"), "{e}");
        let folder = env!("CARGO_MANIFEST_DIR");
        assert!(run(json!({"file": folder, "at": "2026-01-15"}), &LIMITS).is_err());
        let request = json!({"abi": 1, "kind": "tool", "id": "read-aixm", "params": {"file": "d.xml", "at": "2026-01-15"},
            "files": {"file": {"name": "d.xml", "data": ""}}});
        let e = handle(&request, &mut Connection::new(Cursor::new(""), Vec::new()), &LIMITS).unwrap_err();
        assert!(e.contains("update RustGIS to 0.7.0"), "{e}");
    }
}
