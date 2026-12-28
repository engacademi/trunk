//! What the tests of this library share.
#![allow(dead_code)]
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use trunk_files::{Back2, Choices, Files, Kind, Problem, Written};

pub const BRACKET: &str = include_str!("../fixtures/bracket.sc");
pub const SHAFT: &str = include_str!("../fixtures/shaft.step");

/// The converters without a 3D engine, whatever this computer has.
pub fn files() -> Files {
    Files::with_engine_in(concat!(env!("CARGO_TARGET_TMPDIR"), "/no-engine"))
}
pub fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
pub fn checkpoint(name: &str, data: &[u8]) -> Vec<u8> {
    let (schema, engine) = if name.ends_with(".eadesign.json") {
        ("engacademi.cad.v2", "cadcraft-0.20.1+solidcraft-0.42.0")
    } else {
        ("engacademi.cad.v1", "cadcraft-0.20.1")
    };
    json!({"schema": schema, "engine": engine, "id": "6f1f7a52-1111-4222-8333-444455556666", "designId": "6f1f7a52-1111-4222-8333-444455556667",
        "branch": "main", "parent": null, "title": "Plate", "message": "Saved", "createdAt": "2026-12-26T10:00:00.000Z",
        "sha256": sha(data), "drawing": {"name": name, "data": STANDARD.encode(data)}}).to_string().into_bytes()
}
pub fn cad(drawing: Option<(&str, &[u8])>, model: Option<&str>) -> Vec<u8> {
    let mut design = json!({"format": "engacademi.design/1"});
    if let Some((name, bytes)) = drawing {
        design["drawing"] = json!({"name": name, "data": STANDARD.encode(bytes)});
    }
    if let Some(text) = model {
        design["model"] = json!({"name": "part.sc", "text": text});
    }
    checkpoint("Workspace.eadesign.json", design.to_string().as_bytes())
}
/// A SolidCraft design that is nothing but an imported STEP file.
pub fn imported(step: &str) -> String {
    json!({"format": "solidcraft/57", "name": "shaft.sc", "units": "mm", "params": [], "next_id": 4,
        "features": [{"id": 3, "name": "Shaft", "suppressed": false, "type": "import", "file": "shaft.step", "step": step}],
        "occurrences": [{"id": 2, "transform": [[1.0,0.0,0.0,0.0],[0.0,1.0,0.0,0.0],[0.0,0.0,1.0,0.0],[0.0,0.0,0.0,1.0]]}]}).to_string()
}
pub fn choose(kind: Kind, id: &str) -> Choices {
    let mut choices = Choices::default();
    choices.set(kind, id).unwrap();
    choices
}
pub fn names(written: &Written) -> Vec<&str> {
    written
        .files
        .iter()
        .map(|file| file.name.as_str())
        .collect()
}
/// The files as Trunk wrote them, with some of them changed, deleted or added.
pub fn edit(
    files: &Files,
    name: &str,
    master: &[u8],
    choices: &Choices,
    changes: &[(&str, Option<&[u8]>)],
) -> Result<Back2, Problem> {
    let written = files.write(name, master, choices).unwrap();
    let mut now: Vec<_> = written
        .files
        .into_iter()
        .map(|file| (file.name, Some(file.bytes)))
        .collect();
    for &(name, bytes) in changes {
        let bytes = bytes.map(<[u8]>::to_vec);
        match now.iter_mut().find(|file| file.0 == name) {
            Some(file) => file.1 = bytes,
            None => now.push((name.into(), bytes)),
        }
    }
    files.read_back(name, master, choices, &now)
}
pub fn read(master: &[u8]) -> Value {
    serde_json::from_slice(master).unwrap()
}
