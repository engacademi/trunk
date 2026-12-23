//! Read-only views of file formats imported/exported by the website's electrical workspaces.
use super::formats::Document;
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

#[path = "formats_firmware.rs"]
mod firmware;
#[path = "formats_kicad.rs"]
mod kicad;
#[path = "formats_traces.rs"]
mod traces;

fn text(bytes: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(bytes)
        .ok()
        .filter(|s| !s.contains('\0'))
        .ok_or_else(|| "Source preview requires UTF-8 text.".into())
}

pub(super) fn inspect(path: &str, bytes: &[u8]) -> Option<Result<Document, String>> {
    let path = Path::new(path);
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let plain = |title: &str| {
        let source = text(bytes)?;
        let mut doc = Document::new(title);
        doc.excerpt(source);
        Ok(doc)
    };
    let report = match ext.as_str() {
        "json" | "kicad_pro" => return json(path, bytes),
        "kicad_pcb" | "kicad_mod" | "kicad_sym" | "kicad_sch" | "kicad_dru" => {
            text(bytes).and_then(|s| kicad::document(&ext, s))
        }
        "vcd" => text(bytes).and_then(traces::vcd),
        "gbr" | "ger" | "gerber" | "gtl" | "gbl" | "gts" | "gbs" | "gto" | "gbo" | "gtp"
        | "gbp" | "gko" => text(bytes).and_then(traces::gerber),
        e if e
            .strip_prefix("gm")
            .or_else(|| e.strip_prefix('g'))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) =>
        {
            text(bytes).and_then(traces::gerber)
        }
        "drl" | "xln" | "xnc" => text(bytes).and_then(traces::drill),
        "elf" => firmware::elf(bytes),
        "uf2" => firmware::uf2(bytes),
        "hex" if bytes.first() == Some(&b':') => text(bytes).and_then(firmware::intel_hex),
        "mif" | "mem" | "coe" | "hex" => text(bytes).map(|s| {
            let mut doc = Document::new("Memory initialization");
            for l in s.lines() {
                if let Some((name, val)) = l.split_once('=') {
                    let name = name.trim().to_ascii_uppercase();
                    if matches!(
                        name.as_str(),
                        "WIDTH"
                            | "DEPTH"
                            | "ADDRESS_RADIX"
                            | "DATA_RADIX"
                            | "MEMORY_INITIALIZATION_RADIX"
                    ) {
                        doc.field(name, val.trim().trim_end_matches(';'));
                    }
                }
            }
            doc.excerpt(s);
            doc
        }),
        "cir" | "sp" | "spc" | "net" | "sub" | "inc" | "mod" | "lib" => {
            // A library may contain an unrelated binary or a SPICE model.
            let source = text(bytes).ok()?;
            if matches!(ext.as_str(), "mod" | "lib" | "inc")
                && !source.lines().any(|l| {
                    let name = l.split_whitespace().next().unwrap_or("");
                    [".model", ".subckt", ".param", ".include", ".lib"]
                        .iter()
                        .any(|s| name.eq_ignore_ascii_case(s))
                })
            {
                return None;
            }
            Ok(spice(source))
        }
        "asc" | "asy" => {
            let s = text(bytes).ok()?;
            if !s
                .trim_start_matches('\u{feff}')
                .trim_start()
                .starts_with("Version ")
                || !s
                    .lines()
                    .any(|l| l.starts_with("SHEET ") || l.starts_with("SymbolType "))
            {
                return None;
            }
            Ok({
                let mut doc = Document::new("LTspice drawing");
                let mut i = 0;
                for l in s.lines() {
                    let (tag, value) = l.split_once(' ').unwrap_or((l, ""));
                    if matches!(
                        tag,
                        "Version"
                            | "SHEET"
                            | "SYMBOL"
                            | "SYMATTR"
                            | "PIN"
                            | "PINATTR"
                            | "FLAG"
                            | "WIRE"
                    ) {
                        i += 1;
                        doc.field(format!("Drawing {i:05} · {tag}"), value);
                        if i == 1024 {
                            doc.field("Drawing limit", "First 1,024 drawing records");
                            break;
                        }
                    }
                }
                doc.excerpt(s);
                doc
            })
        }
        "v" | "sv" | "vh" | "svh" | "vo" | "vhd" | "vhdl" | "vho" => {
            text(bytes).map(|s| hdl(s, &ext))
        }
        "sdf" | "sdo" => plain("Timing annotation"),
        "sdc" => plain("Timing constraints"),
        "qsf" | "qpf" | "qip" | "do" | "tcl" | "f" => plain("FPGA project source"),
        "raw" => return traces::spice_raw(bytes),
        _ => return None,
    };
    Some(report)
}

fn json(path: &Path, bytes: &[u8]) -> Option<Result<Document, String>> {
    let s = text(bytes).ok()?;
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    let pcb = name.ends_with(".eapcb.json");
    let wave = name.ends_with(".eawave.json");
    let value: Value = match serde_json::from_str(s) {
        Ok(v) => v,
        Err(e) if pcb => return Some(Err(format!("Invalid PCB project JSON: {e}"))),
        Err(e) if wave => return Some(Err(format!("Invalid saved waveform JSON: {e}"))),
        Err(_) => return None,
    };
    let tag = value
        .get("format")
        .or_else(|| value.get("profile"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if tag == "engacademi.waveform.v1" {
        return Some((|| {
            let string = |key: &str| {
                value
                    .pointer(key)
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
            };
            if string("/input/conditions/mode") != Some("digital") {
                return Err("Saved waveform is missing its digital run conditions.".into());
            }
            let run =
                string("/capture/sourceRun").ok_or("Saved waveform is missing its source run.")?;
            let vcd =
                string("/capture/result/vcd").ok_or("Saved waveform has no VCD recording.")?;
            let mut doc = traces::vcd(vcd)?;
            doc.title = "Eng Academi waveform".into();
            doc.field("Source run", run);
            for (key, metadata) in [
                ("Branch", "/branch"),
                ("Design", "/input/design/title"),
                ("Source revision", "/capture/manifest/fullHash"),
                ("Top", "/capture/manifest/runIdentity/top"),
            ] {
                if let Some(v) = string(metadata) {
                    doc.field(key, v);
                }
            }
            Ok(doc)
        })());
    }
    if wave {
        return Some(Err("Unrecognized saved waveform format.".into()));
    }
    let board = match tag {
        "engacademi.pcb.project.v1" => value.get("document"),
        "engacademi.kicad.document.v1" => Some(&value),
        _ => None,
    };
    if let Some(board) = board {
        return Some((|| {
            if board["format"] != "engacademi.kicad.document.v1" {
                return Err("Unsupported KiCad document version.".into());
            }
            let src = board["board"]
                .as_str()
                .ok_or("Missing KiCad board source")?;
            let mut doc = kicad::document("kicad_pcb", src)?;
            doc.field("Container", tag);
            for key in ["project", "rules"] {
                if let Some(v) = board[key].as_str() {
                    doc.field(format!("Companion / {key}"), v);
                }
            }
            if let Some(id) = value.pointer("/design/id").and_then(Value::as_str) {
                doc.field("Design ID", id);
            }
            Ok(doc)
        })());
    }
    let complete = value["schemaVersion"] == 2
        && value["id"].is_string()
        && value["systems"]["blocks"].is_array()
        && value["systems"]["connections"].is_array()
        && value["digital"]["files"].is_array();
    let board = value.get("board").unwrap_or(&value);
    let legacy_board = board["id"].is_string()
        && board["sourceHash"]
            .as_str()
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|v| v.is_ascii_hexdigit()))
        && ["parts", "tracks", "vias", "omittedEntityIds"]
            .iter()
            .all(|k| board[*k].is_array());
    if pcb && !complete && !legacy_board {
        return Some(Err("Unrecognized Eng Academi PCB project signature.".into()));
    }
    let title = match tag {
        _ if complete => "Simulation Space design",
        _ if legacy_board => "Simulation Space board",

        "ea.sequential-graph.v1" => "Sequential logic graph",
        "ea.shared-model.v1" => "Shared simulation model",
        "engacademi.kicad.manufacturing.v1" => "Manufacturing manifest",
        _ if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("kicad_pro")) =>
        {
            "KiCad project settings"
        }
        _ => return None,
    };
    let mut doc = Document::new(title);
    doc.excerpt(s);
    fn flatten(value: &Value, key: &str, budget: &mut usize, doc: &mut Document) {
        if *budget == 0 {
            return;
        }
        match value {
            Value::Object(m) => {
                for (k, v) in m {
                    if *budget == 0 {
                        break;
                    }
                    let name = k.chars().take(120).collect::<String>();
                    flatten(v, &format!("{key}/{name}"), budget, doc);
                }
            }
            Value::Array(a) => {
                for (i, v) in a.iter().enumerate() {
                    if *budget == 0 {
                        break;
                    }
                    let name = v
                        .get("id")
                        .or_else(|| v.get("name"))
                        .and_then(Value::as_str)
                        .map(|s| s.chars().take(96).collect())
                        .unwrap_or_else(|| i.to_string());
                    flatten(v, &format!("{key}/{name}"), budget, doc);
                }
            }
            v => {
                *budget -= 1;
                doc.field(
                    key,
                    v.as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| v.to_string()),
                );
            }
        }
    }
    let mut budget = 1024;
    flatten(&value, "Document", &mut budget, &mut doc);
    if budget == 0 {
        doc.field("Field preview", "First 1,024 scalar fields");
    }
    Some(Ok(doc))
}

fn hdl(source: &str, ext: &str) -> Document {
    let vhdl = matches!(ext, "vhd" | "vhdl" | "vho");
    let mut doc = Document::new(if vhdl {
        "VHDL source"
    } else {
        "Verilog / SystemVerilog source"
    });
    let mut declarations = 0;
    for line in source.lines() {
        let mut words = line
            .split(if vhdl { "--" } else { "//" })
            .next()
            .unwrap_or("")
            .split_whitespace();
        let kind = words.next().unwrap_or("").to_ascii_lowercase();
        if matches!(
            kind.as_str(),
            "module" | "interface" | "package" | "entity" | "architecture"
        ) {
            if let Some(name) = words
                .next()
                .map(|s| s.split(['(', ';', '#']).next().unwrap_or(""))
                .filter(|n| !n.is_empty())
            {
                doc.field(format!("Declaration / {name}"), kind);
                declarations += 1;
            }
        }
        if declarations == 512 {
            doc.field("Declarations", "First 512 declarations");
            break;
        }
    }
    doc.excerpt(source);
    doc
}

fn spice(source: &str) -> Document {
    let mut doc = Document::new("SPICE deck");
    doc.excerpt(source);
    let mut scope = String::new();
    let mut records = BTreeMap::<String, usize>::new();
    let mut pending: Option<(String, String)> = None;
    let mut count = 0;
    for raw in source.lines() {
        let l = raw.trim();
        if l.is_empty() || l.starts_with('*') {
            continue;
        }
        if let Some(rest) = l.strip_prefix('+') {
            if let Some((_, v)) = &mut pending {
                if v.len() < 8192 {
                    v.push(' ');
                    v.extend(rest.trim().chars().take(2048));
                }
            }
            continue;
        }
        if let Some((k, v)) = pending.take() {
            doc.field(k, v);
        }
        if count >= 2048 {
            doc.field("Deck limit", "First 2,048 statements");
            break;
        }
        let (tag, tail) = l.split_once(char::is_whitespace).unwrap_or((l, ""));
        let name = tag.to_ascii_uppercase();
        if name == ".SUBCKT" {
            scope = tail
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_ascii_uppercase();
        }
        let key = if matches!(name.as_str(), ".MODEL" | ".SUBCKT") {
            format!(
                "{name} {}",
                tail.split_whitespace()
                    .next()
                    .unwrap_or("")
                    .to_ascii_uppercase()
            )
        } else {
            name.clone()
        };
        let key = if scope.is_empty() {
            key
        } else {
            format!("{scope} / {key}")
        };
        let n = records.entry(key.clone()).or_default();
        *n += 1;
        let key = if *n > 1 { format!("{key} [{n}]") } else { key };
        pending = Some((key, tail.trim().chars().take(8192).collect()));
        count += 1;
        if name == ".ENDS" {
            scope.clear();
        }
    }
    if let Some((key, val)) = pending {
        doc.field(key, val);
    }
    doc
}

#[cfg(test)]
#[path = "../../../validation/formats_electrical_checks.rs"]
mod checks;
