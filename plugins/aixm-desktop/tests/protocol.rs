//! Runs the actual executable as RustGIS does: one request line in, protocol lines out.

use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/aixm-reader/tests/data");

/// Run the actual executable with the initial request.
fn invoke(input: &str) -> Vec<Value> {
    let mut child =
        Command::new(env!("CARGO_BIN_EXE_plugin")).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert!(output.stderr.is_empty(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

/// The tool's request to read `file` (in the reader's tests/data) at `at`.
fn read_aixm(file: &str, at: &str) -> String {
    let request = json!({"abi": 1, "kind": "tool", "id": "read-aixm", "params": {"file": format!("{DATA}/{file}"), "at": at}, "layers": {}, "lang": "en"});
    format!("{request}\n")
}

/// What AIXM (Web) returns for the same file and date: the shared reader within its limits, as JSON text.
fn as_the_web_plugin_reads(file: &str, at: &str) -> Value {
    let bytes = std::fs::read(format!("{DATA}/{file}")).unwrap();
    let opts = aixm_reader::aixm::Options::at_text(at).unwrap();
    let out = aixm_reader::output::tool_output(aixm_reader::aixm::read(file, &bytes, &opts).unwrap());
    // As written and read back, as the program's reply is.
    serde_json::from_str(&out.to_string()).unwrap()
}

#[test]
fn the_samples_give_what_the_web_plugin_gives_after_progress() {
    for (file, at) in [("donlon-aixm.xml", "2026-01-15"), ("dfs-airspace-aixm.xml", "2026-11-23")] {
        let lines = invoke(&read_aixm(file, at));
        let (ok, progress) = lines.split_last().unwrap();
        let progress: Vec<&str> = progress.iter().map(|l| l["progress"].as_str().unwrap()).collect();
        // Progress through the read too, between reading the message and writing the layers.
        assert_eq!(progress[..2], ["Loading the file", "Reading the AIXM message"], "{file}");
        assert!(progress[2].starts_with("Found ") && progress[2].ends_with(" members: reading their time slices"), "{progress:?}");
        assert!(progress[3].starts_with("Reading ") && progress[3].ends_with(" features at the date"), "{progress:?}");
        // Then each layer's columns but the last's, and the reply.
        let columns = progress.iter().position(|p| *p == "Making the layers' columns").unwrap();
        let layers = progress.len() - columns - 1;
        let made: Vec<String> = (1..layers).map(|i| format!("Made the columns of {i} of {layers} layers")).collect();
        assert_eq!(progress[columns + 1..progress.len() - 1], made[..], "{file}");
        assert_eq!(progress.last(), Some(&"Writing the layers"), "{file}");
        let ok = &ok["ok"];
        assert_eq!(ok, &as_the_web_plugin_reads(file, at), "{file}");
        assert!(!ok["layers"].as_array().unwrap().is_empty(), "{file}");
    }
}

#[test]
fn a_date_nothing_is_in_force_on_is_an_error_that_says_why() {
    let lines = invoke(&read_aixm("donlon-aixm.xml", "1990-01-01"));
    let e = lines.last().and_then(|l| l["error"].as_str()).unwrap();
    assert!(e.contains("nothing to add") && e.contains("not in force"), "{e}");
}

#[test]
fn malformed_requests_return_protocol_errors_without_panicking() {
    let donlon = format!("{DATA}/donlon-aixm.xml");
    for input in [
        String::new(),
        "garbage\n".into(),
        "[]\n".into(),
        "{}\n".into(),
        "{\"abi\":2,\"kind\":\"tool\",\"id\":\"read-aixm\"}\n".into(),
        "{\"abi\":1,\"kind\":\"command\",\"id\":\"read-aixm\"}\n".into(),
        "{\"abi\":1,\"kind\":\"tool\",\"id\":\"missing\"}\n".into(),
        "{\"abi\":1,\"kind\":\"tool\",\"id\":\"read-aixm\",\"params\":{}}\n".into(),
        format!("{}\n", json!({"abi": 1, "kind": "tool", "id": "read-aixm", "params": {"file": donlon}})),
        format!("{}\n", json!({"abi": 1, "kind": "tool", "id": "read-aixm", "params": {"file": donlon, "at": 20260115}})),
        format!("{}\n", json!({"abi": 1, "kind": "tool", "id": "read-aixm", "params": {"file": donlon, "at": "next tuesday"}})),
        format!("{}\n", json!({"abi": 1, "kind": "tool", "id": "read-aixm", "params": {"at": "2026-01-15"}})),
        format!(
            "{}\n",
            json!({"abi": 1, "kind": "tool", "id": "read-aixm", "params": {"file": format!("{DATA}/ATTRIBUTION.md"), "at": "2026-01-15"}})
        ),
    ] {
        let lines = invoke(&input);
        assert_eq!(lines.iter().filter(|line| line.get("error").is_some()).count(), 1, "{input}");
        assert!(lines.iter().all(|line| line.get("ok").is_none() && line.get("call").is_none()), "{input}");
    }
}
