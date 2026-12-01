//! Reads an AIXM message as the tool does, on your own computer, and prints its layers and
//! messages with how long each step took:
//!
//! ```text
//! cargo run --release --example read -- message.xml 2026-01-15
//! ```

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(path), Some(at)) = (args.next(), args.next()) else {
        eprintln!("usage: read <message.xml> <effective date>");
        std::process::exit(2);
    };
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{path}: {e}");
            std::process::exit(1);
        }
    };
    let name = std::path::Path::new(&path).file_name().and_then(|n| n.to_str()).unwrap_or("message.xml").to_string();
    let opts = match aixm_reader::aixm::Options::at_text(&at) {
        Ok(o) => o,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };
    let start = std::time::Instant::now();
    let read = match aixm_reader::aixm::read(&name, &bytes, &opts) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1);
        }
    };
    let read_time = start.elapsed();
    for (ds, _) in &read {
        println!("{}: {} rows", ds.name, ds.features.len());
    }
    let start = std::time::Instant::now();
    let out = aixm_reader::output::tool_output(read);
    let output_time = start.elapsed();
    let start = std::time::Instant::now();
    let text = out.to_string();
    let text_time = start.elapsed();
    for m in out["messages"].as_array().map(Vec::as_slice).unwrap_or_default() {
        println!("{}", m.as_str().unwrap_or_default());
    }
    println!("read {read_time:?}, GeoJSON {output_time:?}, written {text_time:?} ({} bytes)", text.len());
}
