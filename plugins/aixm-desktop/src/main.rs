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

/// What the program reads: files of up to 512 MB, with up to three times that held beside the
/// file while it is read ([`aixm::HELD_PER_BYTE`]), so a read is planned at about 2 GB at most
/// before the result is written. A larger file is refused before it is read, with a way out (read
/// a smaller extract), rather than running out of memory partway.
pub const LIMITS: aixm::Limits =
    aixm::Limits { max_file_bytes: 512 << 20, planned: aixm::HELD_PER_BYTE * (512 << 20), max_file_is: "AIXM (Desktop) reads" };

/// The GeoJSON a result may come to, as written: within the 256 MiB line RustGIS reads from a
/// process plugin, with room for the reply around it and its messages. Rows past it are left out,
/// and each layer that loses some says how many.
pub const REPLY_BYTES: usize = 240 << 20;
const _: () = assert!(REPLY_BYTES < 256 << 20 && LIMITS.max_file_bytes > aixm::Limits::WEB.max_file_bytes);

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
    // ends the run once the read returns.
    let mut unsent = None;
    let read = aixm::read_reporting(path, &bytes, &opts, limits, &mut |step| {
        if unsent.is_none() {
            unsent = host.progress(step).err();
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
    // Messages name the file, not the folders it is in.
    let name = std::path::Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path);
    let file = std::fs::File::open(path).map_err(|e| format!("can't open {name}: {e}"))?;
    let len = file.metadata().map_err(|e| format!("can't read {name}: {e}"))?.len();
    aixm::check_size(path, len, limits).map_err(|e| e.to_string())?;
    let mut bytes = Vec::with_capacity(usize::try_from(len).unwrap_or(0));
    // One byte past the limit is enough to tell a file that grew.
    let most = u64::try_from(limits.max_file_bytes).unwrap_or(u64::MAX).saturating_add(1);
    file.take(most).read_to_end(&mut bytes).map_err(|e| format!("can't read {name}: {e}"))?;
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
    fn a_file_past_the_limits_is_refused_before_it_is_read() {
        let len = std::fs::metadata(DONLON).map(|m| m.len()).unwrap_or(0) as usize;
        let small = aixm::Limits { max_file_bytes: len - 1, ..LIMITS };
        let e = run(json!({"file": DONLON, "at": "2026-01-15"}), &small).unwrap_err();
        assert_eq!(e, "donlon-aixm.xml is larger than the 0 MB AIXM (Desktop) reads: read a smaller extract of it");
        let exact = aixm::Limits { max_file_bytes: len, ..LIMITS };
        assert!(run(json!({"file": DONLON, "at": "2026-01-15"}), &exact).is_ok());
    }

    #[test]
    fn its_limits_are_planned_at_three_times_the_file() {
        assert_eq!(LIMITS.planned, aixm::HELD_PER_BYTE * LIMITS.max_file_bytes);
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
