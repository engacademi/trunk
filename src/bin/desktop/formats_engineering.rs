//! Read-only descriptions for engineering study documents, solver files and CAD exchange.
use super::formats::Document;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub(super) fn inspect(path: &str, bytes: &[u8]) -> Option<Result<Document, String>> {
    let name = path.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    if ext == "json" {
        return json(&name, bytes);
    }
    if ext == "dwg" {
        let mut doc = Document::new("DWG drawing");
        let Some(signature) = bytes
            .get(..6)
            .and_then(|s| std::str::from_utf8(s).ok())
            .filter(|s| s.starts_with("AC") && s[2..].bytes().all(|b| b.is_ascii_digit()))
        else {
            return Some(Err("Invalid DWG format signature.".into()));
        };
        doc.field("Format signature", signature);
        doc.field("Length", format!("{} bytes", bytes.len()));
        doc.field("Drawing editor", "Eng Academi Mechanical · CADCraft");
        return Some(Ok(doc));
    }
    if ext == "msh" && bytes.starts_with(b"$MeshFormat") {
        let header = bytes.split(|b| *b == b'\n').nth(1).unwrap_or_default();
        let fields: Vec<_> = std::str::from_utf8(header)
            .unwrap_or("")
            .split_whitespace()
            .collect();
        if fields.len() != 3 || !matches!(fields[1], "0" | "1") {
            return Some(Err("Invalid Gmsh mesh header.".into()));
        }
        let mut doc = Document::new("Gmsh mesh");
        doc.field("Format version", fields[0]);
        doc.field(
            "Encoding",
            if fields[1] == "0" { "ASCII" } else { "Binary" },
        );
        doc.field("Real number width", format!("{} bytes", fields[2]));
        if fields[1] == "0" {
            if let Ok(text) = std::str::from_utf8(bytes) {
                doc.excerpt(text);
            }
        }
        return Some(Ok(doc));
    }
    if matches!(
        name.as_str(),
        "mesh.header" | "mesh.nodes" | "mesh.elements" | "mesh.boundary"
    ) {
        return std::str::from_utf8(bytes)
            .ok()
            .and_then(|text| elmer_mesh(&name, text))
            .map(Ok);
    }
    if ext == "sif" {
        return std::str::from_utf8(bytes)
            .ok()
            .and_then(elmer_input)
            .map(Ok);
    }
    if name
        .strip_prefix("probe-")
        .and_then(|s| s.strip_suffix(".dat"))
        .is_some_and(|s| s.len() == 24 && s.bytes().all(|v| v.is_ascii_hexdigit()))
        && bytes.len() <= 4096
    {
        if let Ok(text) = std::str::from_utf8(bytes) {
            let values: Vec<_> = text.split_whitespace().take(8).collect();
            if values.len() == 7
                && values
                    .iter()
                    .all(|s| s.parse::<f64>().is_ok_and(f64::is_finite))
            {
                let mut doc = Document::new("Elmer electrothermal probe");
                for (name, value) in [
                    "Peak temperature (K)",
                    "Mean temperature (K)",
                    "Elapsed time (s)",
                    "Maximum potential (V)",
                    "Minimum temperature (K)",
                    "Power per width (W/m)",
                    "Resistance × width (Ω m)",
                ]
                .into_iter()
                .zip(values)
                {
                    doc.field(name, value);
                }
                doc.excerpt(text);
                return Some(Ok(doc));
            }
        }
    }
    let kind = match ext {
        "step" | "stp" if bytes.trim_ascii_start().starts_with(b"ISO-10303-21") => "STEP exchange",
        "inp" => "Finite element input deck",
        "geo" => "Gmsh geometry",
        "gcode" | "nc" => "Machine program",
        "txt" if name.ends_with(".gcode.txt") => "Virtual machine program",
        "dat"
            if bytes.windows(8).any(|w| w == b"for set ")
                && bytes.windows(9).any(|w| w == b" and time") =>
        {
            "CalculiX results"
        }
        _ => return None,
    };
    let Ok(text) = std::str::from_utf8(bytes) else {
        return Some(Err(format!("{kind} is unavailable as UTF-8 text. Export the revision to open it in its native tool.")));
    };
    if text.as_bytes().contains(&0) {
        return Some(Err(format!("Binary {kind} requires its native editor.")));
    }
    let mut doc = Document::new(kind);
    let result = match ext {
        "step" | "stp" => step(text, &mut doc),
        "inp" => deck(text, &mut doc),
        "geo" => {
            geometry(text, &mut doc);
            Ok(())
        }
        "dat" => {
            results(text, &mut doc);
            Ok(())
        }
        _ => {
            machine(text, &mut doc);
            Ok(())
        }
    };
    doc.excerpt(text);
    Some(result.map(|_| doc))
}

fn json(name: &str, bytes: &[u8]) -> Option<Result<Document, String>> {
    let text = std::str::from_utf8(bytes).ok()?;
    let named = name.ends_with(".eamat.json")
        || name.ends_with(".studies.json")
        || name.ends_with(".decision.json")
        || matches!(
            name,
            "manufacture.json"
                | "trajectory.json"
                | "pose.json"
                | "solid-study.json"
                | "mechanical-run.json"
                | "native-inspection.json"
                | "material-assignment.json"
                | "cad-differences.json"
        );
    let markers = [
        "engacademi.eamat",
        "engacademi.mechanical.studies.v1",
        "engacademi.assembly-preview",
        "engacademi.mesh-run",
        "engacademi.cad-inspection/1",
        "engacademi.material-decision",
        "engacademi.material-assignment",
        "solid-grid-1",
        "elmer-rod/1",
        "virtual-mm-2",
        "solidcraft/",
        "engacademi.design/1",
        "engacademi.cad.v",
    ];
    let mesh_candidate = ["\"nodes\"", "\"regions\"", "\"sets\""]
        .iter()
        .all(|word| text.contains(word));
    if !named && !mesh_candidate && !markers.iter().any(|marker| text.contains(marker)) {
        return None;
    }
    let data: Value = match serde_json::from_slice(bytes) {
        Ok(v) => v,
        Err(_) => return Some(Err("Invalid engineering study JSON.".into())),
    };
    if mesh_candidate
        && data.get("nodes").is_some()
        && data.get("regions").is_some()
        && data.get("sets").is_some()
        && data.get("revision").is_some()
    {
        return Some(mesh(&data, bytes.len()).map(|mut doc| {
            doc.excerpt(text);
            doc
        }));
    }
    let cad_name = if data["format"]
        .as_str()
        .is_some_and(|s| s.starts_with("solidcraft/"))
    {
        Some("model.solidcraft")
    } else if data["format"] == "engacademi.design/1" {
        Some("model.eadesign.json")
    } else if data["schema"]
        .as_str()
        .is_some_and(|s| s.starts_with("engacademi.cad.v"))
    {
        Some("checkpoint.eacad.json")
    } else {
        None
    };
    if let Some(name) = cad_name {
        return Some(crate::cad::parse(name, bytes).map(|revision| {
            let mut doc = Document::new("Native CAD properties");
            for (id, item) in revision.items {
                for (field, value) in item.fields {
                    doc.field(format!("{} / {} / {field}", item.name, id), value);
                }
            }
            for (i, warning) in revision.warnings.iter().enumerate() {
                doc.field(format!("Preview note {}", i + 1), warning);
            }
            doc
        }));
    }
    let doc = data
        .get("document")
        .or_else(|| data.get("content"))
        .unwrap_or(&data);
    let format = doc["format"].as_str().unwrap_or("");
    let title = match format {
        "engacademi.eamat" => {
            let valid = doc["schemaVersion"] == 1
                && doc["selected"]
                    .as_str()
                    .and_then(|key| doc["items"].get(key))
                    .is_some()
                && data.get("workspace").is_none_or(|w| {
                    doc["designId"].as_str().is_some() && w["lineage"] == doc["designId"]
                });
            if !valid {
                return Some(Err(
                    "Unsupported Materials document version, selection or lineage.".into(),
                ));
            }
            "Materials study"
        }
        "engacademi.mechanical.studies.v1" if doc["records"].is_object() => "Mechanical studies",
        "engacademi.material-decision" => "Material decision",
        "engacademi.material-assignment" => "Material assignment",
        "engacademi.assembly-preview" => "Assembly study",
        "engacademi.mesh-run" => "Finite element mesh results",
        "engacademi.cad-inspection/1" => "CAD inspection",
        _ if name.ends_with(".eamat.json") || name.ends_with(".studies.json") => {
            return Some(Err("Unrecognized engineering study schema.".into()))
        }
        _ if data["adapter"] == "elmer-rod/1" && data["v"].is_object() => {
            "Elmer electrothermal case"
        }
        _ if data["version"] == "solid-grid-1" => "Solid field study",
        _ if data["postVersion"] == "virtual-mm-2" => "Manufacturing study",
        _ if name == "mechanical-run.json"
            && data["input"].is_object()
            && data.get("result").is_some() =>
        {
            "Mechanical simulation results"
        }
        _ if matches!(name, "trajectory.json" | "pose.json") && data["source"].is_string() => {
            "Motion study"
        }
        _ if name == "cad-differences.json" && data.is_object() => "CAD comparison report",
        _ => return None,
    };
    let mut out = Document::new(title);
    let mut budget = 0;
    flatten("", &data, &mut out, &mut budget);
    out.excerpt(text);
    Some(Ok(out))
}

fn mesh(data: &Value, length: usize) -> Result<Document, String> {
    let err = "Invalid or unsupported assembly mesh structure.";
    let unit = data["unit"]
        .as_str()
        .filter(|s| matches!(*s, "m" | "mm"))
        .ok_or(err)?;
    let revision = data["revision"]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 80)
        .ok_or(err)?;
    let nodes = data["nodes"]
        .as_array()
        .filter(|a| (4..=10000).contains(&a.len()))
        .ok_or(err)?;
    let regions = data["regions"]
        .as_array()
        .filter(|a| (1..=64).contains(&a.len()))
        .ok_or(err)?;
    let sets = data["sets"]
        .as_object()
        .filter(|a| (1..=256).contains(&a.len()))
        .ok_or(err)?;
    if data["version"] != 1 || length > 1024 * 1024 {
        return Err(err.into());
    }
    let mut doc = Document::new("Assembly tetrahedral mesh");
    doc.field("Revision", revision);
    doc.field("Length unit", unit);
    doc.field("Nodes", nodes.len().to_string());
    let mut extents = [(f64::INFINITY, f64::NEG_INFINITY); 3];
    for node in nodes {
        let point = node.as_array().filter(|a| a.len() == 3).ok_or(err)?;
        for (coordinate, range) in point.iter().zip(extents.iter_mut()) {
            let n = coordinate
                .as_f64()
                .filter(|n| n.is_finite() && n.abs() <= 1e8)
                .ok_or(err)?;
            range.0 = range.0.min(n);
            range.1 = range.1.max(n);
        }
    }
    for (axis, (low, high)) in ["X", "Y", "Z"].into_iter().zip(extents) {
        doc.field(
            format!("{axis} bounds ({unit})"),
            format!("{low} to {high}"),
        );
    }
    let indices_valid = |item: &Value, count: usize| {
        item.as_array().is_some_and(|arr| {
            arr.len() == count
                && arr
                    .iter()
                    .all(|i| i.as_u64().is_some_and(|n| n < nodes.len() as u64))
        })
    };
    let mut count = 0;
    for r in regions {
        let id = r["id"]
            .as_str()
            .filter(|s| !s.is_empty() && s.len() <= 80)
            .ok_or(err)?;
        let kind = r["kind"]
            .as_str()
            .filter(|s| matches!(*s, "part" | "layer"))
            .ok_or(err)?;
        let cells = r["cells"].as_array().filter(|a| !a.is_empty()).ok_or(err)?;
        count += cells.len();
        if count > 5000 || !cells.iter().all(|c| indices_valid(c, 4)) {
            return Err(err.into());
        }
        doc.field(format!("Region / {id} / Kind"), kind);
        doc.field(
            format!("Region / {id} / Tetrahedra"),
            cells.len().to_string(),
        );
        doc.field(
            format!("Region / {id} / Connectivity SHA-256"),
            digest(&r["cells"])?,
        );
    }
    for (id, set) in sets {
        let faces = set
            .as_array()
            .filter(|a| !a.is_empty() && a.iter().all(|f| indices_valid(f, 3)))
            .ok_or(err)?;
        doc.field(
            format!("Face set / {id} / Triangles"),
            faces.len().to_string(),
        );
        doc.field(
            format!("Face set / {id} / Connectivity SHA-256"),
            digest(set)?,
        );
    }
    doc.field("Tetrahedra", count.to_string());
    doc.field("Node coordinates SHA-256", digest(&data["nodes"])?);
    Ok(doc)
}

fn digest(value: &Value) -> Result<String, String> {
    let mut hash = Sha256::new();
    serde_json::to_writer(&mut hash, value).map_err(|e| e.to_string())?;
    Ok(format!("{:x}", hash.finalize()))
}

fn flatten(path: &str, v: &Value, doc: &mut Document, visited: &mut usize) {
    if *visited >= 2400 {
        return;
    }
    *visited += 1;
    if *visited == 2400 {
        doc.field(
            "Preview coverage",
            "Field traversal limit reached; export the full document.",
        );
        return;
    }
    let field = |name: &str| {
        if path.is_empty() {
            name.to_string()
        } else {
            format!("{path} / {name}")
        }
    };
    match v {
        Value::Object(map) if !map.is_empty() => {
            for (key, value) in map {
                if *visited >= 2400 {
                    break;
                }
                flatten(&field(key), value, doc, visited);
            }
        }
        Value::Array(items) if items.len() > 48 => {
            doc.field(field("Count"), items.len().to_string());
            if items.iter().all(Value::is_number) {
                let range = items
                    .iter()
                    .filter_map(Value::as_f64)
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), n| {
                        (lo.min(n), hi.max(n))
                    });
                doc.field(field("Minimum"), range.0.to_string());
                doc.field(field("Maximum"), range.1.to_string());
            }
            let mut hash = Sha256::new();
            if serde_json::to_writer(&mut hash, v).is_ok() {
                doc.field(field("Content SHA-256"), format!("{:x}", hash.finalize()));
            }
        }
        Value::Array(items) if !items.is_empty() => {
            for (i, value) in items.iter().enumerate() {
                if *visited >= 2400 {
                    break;
                }
                flatten(&field(&format!("[{i}]")), value, doc, visited);
            }
        }
        _ => {
            let val = if let Some(s) = v.as_str() {
                if s.len() > 2048 {
                    format!(
                        "{} bytes · SHA-256 {:x}",
                        s.len(),
                        Sha256::digest(s.as_bytes())
                    )
                } else {
                    s.to_string()
                }
            } else {
                v.to_string()
            };
            doc.field(path, val);
        }
    }
}

fn step(text: &str, doc: &mut Document) -> Result<(), String> {
    if !text.trim_start().starts_with("ISO-10303-21;") {
        return Err("Unrecognized STEP exchange header.".into());
    }
    let mut records = BTreeMap::<String, usize>::new();
    let mut data = false;
    let mut ended = false;
    let mut quoted = false;
    let mut comment = false;
    let mut buf = String::new();
    let mut chars = text.chars().peekable();
    let mut count = 0;
    while let Some(c) = chars.next() {
        if comment {
            if c == '*' && chars.next_if_eq(&'/').is_some() {
                comment = false;
            }
            continue;
        }
        if !quoted && c == '/' && chars.next_if_eq(&'*').is_some() {
            comment = true;
            buf.push(' ');
            continue;
        }
        if c == '\'' {
            buf.push(c);
            if quoted && chars.next_if_eq(&'\'').is_some() {
                buf.push(c);
            } else {
                quoted = !quoted;
            }
            continue;
        }
        if c != ';' || quoted {
            if buf.len() > 256 * 1024 {
                return Err("STEP record exceeds the preview limit.".into());
            }
            buf.push(c);
            continue;
        }
        let record = buf.trim();
        if record.eq_ignore_ascii_case("DATA") {
            data = true;
        } else if record.eq_ignore_ascii_case("ENDSEC") {
            data = false;
        } else if record.eq_ignore_ascii_case("END-ISO-10303-21") {
            ended = true;
        } else if !data {
            if let Some((key, value)) = record.split_once('(') {
                if matches!(key.trim(), "FILE_SCHEMA" | "FILE_NAME" | "FILE_DESCRIPTION") {
                    doc.field(
                        key.trim(),
                        value
                            .trim_end_matches(')')
                            .split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" "),
                    );
                }
            }
        } else if let Some((id, body)) = record.split_once('=') {
            if !id
                .trim()
                .strip_prefix('#')
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
            {
                return Err("Invalid STEP entity identifier.".into());
            }
            let body = body.trim_start();
            let kind = body.split('(').next().unwrap_or("").trim();
            let kind = if kind.is_empty() {
                "Complex entity"
            } else {
                kind
            };
            if kind.len() > 96 {
                return Err("Unrecognized STEP entity type.".into());
            }
            *records.entry(kind.to_owned()).or_default() += 1;
            count += 1;
            if records.len() > 2048 {
                return Err("STEP entity type limit exceeded.".into());
            }
            if matches!(kind, "CYLINDRICAL_SURFACE" | "SPHERICAL_SURFACE" | "CIRCLE") {
                let radius = body
                    .trim_end_matches(')')
                    .rsplit(',')
                    .next()
                    .unwrap_or("")
                    .trim();
                if radius.parse::<f64>().is_ok_and(|r| r.is_finite()) {
                    doc.field(
                        format!("{} / {kind} radius (model units)", id.trim()),
                        radius,
                    );
                }
            }
            if matches!(
                kind,
                "PRODUCT"
                    | "MANIFOLD_SOLID_BREP"
                    | "CYLINDRICAL_SURFACE"
                    | "CONICAL_SURFACE"
                    | "SPHERICAL_SURFACE"
                    | "TOROIDAL_SURFACE"
                    | "CIRCLE"
            ) || (kind == "Complex entity" && body.contains("LENGTH_UNIT("))
            {
                doc.field(
                    format!("{} / {kind}", id.trim()),
                    body.split_whitespace().collect::<Vec<_>>().join(" "),
                );
            }
        }
        buf.clear();
    }
    if !ended || quoted || comment || data {
        return Err("Incomplete STEP exchange file.".into());
    }
    doc.field("Entities", count.to_string());
    for (kind, count) in records {
        doc.field(format!("Entities / {kind}"), count.to_string());
    }
    Ok(())
}

fn deck(text: &str, doc: &mut Document) -> Result<(), String> {
    let mut groups = BTreeMap::<String, (usize, usize)>::new();
    let mut current = String::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with("**"))
    {
        if let Some(keyword) = line.strip_prefix('*') {
            current = keyword
                .split(',')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_uppercase();
            if current.len() > 128 || current.is_empty() {
                return Err("Invalid input deck keyword.".into());
            }
            groups.entry(current.clone()).or_default().0 += 1;
            if groups.len() > 512 {
                return Err("Too many distinct input deck keywords.".into());
            }
            if current == "ELEMENT"
                || current == "MATERIAL"
                || current == "NSET"
                || current == "ELSET"
            {
                for option in keyword.split(',').skip(1) {
                    if let Some((key, val)) = option.trim().split_once('=') {
                        doc.field(
                            format!("{} / {} / {}", current, key.trim(), val.trim()),
                            "Declared",
                        );
                    }
                }
            }
        } else if let Some(group) = groups.get_mut(&current) {
            group.1 += 1;
            if group.1 <= 256 {
                if matches!(current.as_str(), "NODE" | "ELEMENT") {
                    if let Some((id, values)) = line.split_once(',') {
                        if id.trim().parse::<u64>().is_ok() {
                            doc.field(format!("{} / {}", current, id.trim()), values.trim());
                        }
                    }
                } else {
                    doc.field(format!("{} / Data row {}", current, group.1), line);
                }
            }
        }
    }
    if groups.is_empty() {
        return Err("No finite element deck keywords found.".into());
    }
    for (key, (sections, rows)) in groups {
        doc.field(key, format!("{sections} blocks · {rows} data rows"));
    }
    Ok(())
}

fn results(text: &str, doc: &mut Document) {
    let mut tables = BTreeMap::<String, usize>::new();
    let mut key = String::new();
    let mut row = 0;
    for line in text.lines() {
        if let Some((header, rest)) = line.trim().split_once(" for set ") {
            if let Some((set, time)) = rest.split_once(" and time") {
                if header.len() + set.len() + time.len() <= 240 && tables.len() < 1024 {
                    *tables.entry(format!("{header} / {set}")).or_default() += 1;
                    key = format!("{header} / {set} / t={}", time.trim());
                    row = 0;
                } else {
                    key.clear();
                }
            }
        } else if !key.is_empty()
            && row < 32
            && line
                .split_whitespace()
                .next()
                .is_some_and(|v| v.parse::<f64>().is_ok())
        {
            row += 1;
            doc.field(format!("{key} / {row}"), line.trim());
        }
    }
    for (key, count) in tables {
        doc.field(key, format!("{count} reported steps"));
    }
}

fn geometry(text: &str, doc: &mut Document) {
    for line in text.lines().take(100_000) {
        let Some((name, expr)) = line
            .split("//")
            .next()
            .and_then(|l| l.trim().trim_end_matches(';').split_once('='))
        else {
            continue;
        };
        let key = name.trim();
        if !key.is_empty()
            && key.len() <= 200
            && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        {
            doc.field(format!("Parameter / {key}"), expr.trim());
        }
    }
}

fn elmer_input(text: &str) -> Option<Document> {
    let mut doc = Document::new("Elmer solver input");
    let mut section = "";
    let mut recognized = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with(['!', '#', '$']) {
            continue;
        }
        if line.eq_ignore_ascii_case("End") {
            section = "";
            continue;
        }
        if section.is_empty() {
            if line.len() > 160 {
                return None;
            }
            section = line;
            recognized |= section.eq_ignore_ascii_case("Simulation");
        } else if let Some((key, value)) = line.split_once('=') {
            doc.field(format!("{section} / {}", key.trim()), value.trim());
        }
    }
    doc.excerpt(text);
    recognized.then_some(doc)
}

fn elmer_mesh(name: &str, text: &str) -> Option<Document> {
    let mut rows = text.lines().map(str::trim).filter(|s| !s.is_empty());
    let mut doc = Document::new("Elmer mesh");
    if name == "mesh.header" {
        let counts: Vec<_> = rows.next()?.split_whitespace().collect();
        if counts.len() != 3 || !counts.iter().all(|v| v.parse::<u64>().is_ok()) {
            return None;
        }
        for (field, count) in ["Nodes", "Bulk elements", "Boundary elements"]
            .into_iter()
            .zip(counts)
        {
            doc.field(field, count);
        }
        rows.next()?.parse::<usize>().ok()?;
        for line in rows {
            let (kind, count) = line.split_once(char::is_whitespace)?;
            if kind.parse::<u64>().is_err() || count.trim().parse::<u64>().is_err() {
                return None;
            }
            doc.field(format!("Element type / {kind}"), count.trim());
        }
    } else {
        let mut total = 0;
        for line in rows {
            let (id, values) = line.split_once(char::is_whitespace)?;
            if id.parse::<u64>().is_err() {
                return None;
            }
            total += 1;
            if total <= 256 {
                doc.field(format!("Record / {id}"), values.trim());
            }
        }
        if total == 0 {
            return None;
        }
        doc.field("Records", total.to_string());
        if total > 256 {
            doc.field("Rows shown", "First 256 records");
        }
    }
    doc.excerpt(text);
    Some(doc)
}

fn machine(text: &str, doc: &mut Document) {
    let mut words = BTreeMap::<String, usize>::new();
    let mut ranges = BTreeMap::<char, (f64, f64)>::new();
    for raw in text.lines() {
        let code = raw.split([';', '(']).next().unwrap_or("");
        for word in code.split_ascii_whitespace() {
            let word = word.to_ascii_uppercase();
            if word.len() > 1
                && word.len() < 8
                && matches!(word.as_bytes()[0], b'G' | b'M')
                && word[1..].bytes().all(|b| b.is_ascii_digit() || b == b'.')
            {
                *words.entry(word).or_default() += 1;
            } else if let Some(axis) = word
                .chars()
                .next()
                .filter(|c| matches!(c, 'X' | 'Y' | 'Z' | 'F' | 'E' | 'S'))
            {
                if let Ok(value) = word[1..].parse::<f64>() {
                    if value.is_finite() {
                        let range = ranges.entry(axis).or_insert((value, value));
                        range.0 = range.0.min(value);
                        range.1 = range.1.max(value);
                    }
                }
            }
        }
    }
    for (word, count) in words {
        doc.field(format!("Program words / {word}"), count.to_string());
    }
    for (axis, (lo, hi)) in ranges {
        doc.field(format!("Recorded {axis} words"), format!("{lo} to {hi}"));
    }
}

#[cfg(test)]
#[path = "../../../validation/formats_engineering_checks.rs"]
mod tests;
