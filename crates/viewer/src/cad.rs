//! Read the website's immutable CAD checkpoints and native SolidCraft feature history.
use super::scene::Scene;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

#[path = "cad_drawing.rs"]
mod drawing;

pub struct Item {
    pub name: String,
    pub fields: BTreeMap<String, String>,
}
#[derive(Default)]
pub struct Document {
    pub items: BTreeMap<String, Item>,
    pub drawing: Option<Scene>,
    pub warnings: Vec<String>,
}

pub fn supported(path: &str) -> bool {
    let name = path.to_ascii_lowercase();
    [
        ".eacad.json",
        ".eadesign.json",
        ".solidcraft",
        ".sc",
        ".dxf",
    ]
    .iter()
    .any(|ext| name.ends_with(ext))
}

fn decode(file: &Value) -> Result<(&str, Vec<u8>), String> {
    let name = file["name"].as_str().ok_or("CAD file name missing.")?;
    let data = file["data"].as_str().ok_or("CAD file content missing.")?;
    if data.is_empty() || data.len() > 4 * 1024 * 1024 {
        return Err("Embedded CAD file exceeds the 3 MiB website limit or is empty.".into());
    }
    let bytes = STANDARD
        .decode(data)
        .map_err(|_| "Invalid embedded CAD file encoding.")?;
    Ok((name, bytes))
}

pub fn parse(path: &str, bytes: &[u8]) -> Result<Document, String> {
    let path = path.to_ascii_lowercase();
    if bytes.len() > 5 * 1024 * 1024 {
        return Err("CAD checkpoint preview limit is 5 MiB.".into());
    }
    let mut doc = Document::default();
    if path.ends_with(".dxf") {
        drawing::read(bytes, &mut doc)?;
        return Ok(doc);
    }
    let data: Value = serde_json::from_slice(bytes).map_err(|_| "Invalid native CAD JSON.")?;
    if path.ends_with(".eacad.json") {
        let (name, drawing) = decode(&data["drawing"])?;
        if Some(format!("{:x}", Sha256::digest(&drawing)).as_str()) != data["sha256"].as_str() {
            return Err("CAD checkpoint drawing checksum mismatch.".into());
        }
        match (data["schema"].as_str(), name.to_ascii_lowercase()) {
            (Some("engacademi.cad.v1"), n) if n.ends_with(".dxf") => {
                drawing::read(&drawing, &mut doc)?
            }
            (Some("engacademi.cad.v2"), n) if n.ends_with(".eadesign.json") => {
                let pair =
                    serde_json::from_slice(&drawing).map_err(|_| "Invalid embedded CAD design.")?;
                read_pair(&pair, &mut doc)?;
            }
            _ => return Err("Unsupported CAD checkpoint schema or drawing format.".into()),
        }
    } else if path.ends_with(".eadesign.json") {
        read_pair(&data, &mut doc)?;
    } else {
        read_model(&data, &mut doc)?;
    }
    Ok(doc)
}

fn read_pair(pair: &Value, doc: &mut Document) -> Result<(), String> {
    if pair["format"] != "engacademi.design/1"
        || (pair["model"].is_null() && pair["drawing"].is_null())
    {
        return Err("Unrecognized paired CAD design.".into());
    }
    if let Some(model) = pair.get("model").filter(|v| !v.is_null()) {
        let text = model["text"]
            .as_str()
            .ok_or("Native feature history missing.")?;
        let model = serde_json::from_str(text).map_err(|_| "Invalid native feature history.")?;
        read_model(&model, doc)?;
    }
    if let Some(drawing) = pair.get("drawing").filter(|v| !v.is_null()) {
        let (name, bytes) = decode(drawing)?;
        if name.to_ascii_lowercase().ends_with(".dxf") {
            drawing::read(&bytes, doc)?;
        } else {
            doc.warnings
                .push("Drawing preview requires an ASCII DXF export.".into());
        }
    }
    Ok(())
}

fn read_model(model: &Value, doc: &mut Document) -> Result<(), String> {
    let valid_format = model["format"]
        .as_str()
        .and_then(|s| s.strip_prefix("solidcraft/"))
        .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()));
    let features = model["features"]
        .as_array()
        .filter(|_| valid_format)
        .ok_or("Unrecognized SolidCraft feature history.")?;
    if features.len() > 2048 {
        return Err("Native CAD preview supports up to 2,048 features.".into());
    }
    let mut remaining = 16_384;
    for feature in features {
        let id = feature["id"]
            .as_u64()
            .ok_or("A CAD feature has no stable numeric ID.")?;
        let kind = feature["type"].as_str().unwrap_or("Feature");
        let name = feature["name"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map_or_else(|| format!("{kind} #{id}"), |s| format!("{s} ({kind})"));
        add(doc, format!("feature:{id}"), name, feature, &mut remaining)?;
    }
    if let Some(params) = model["params"].as_array() {
        for param in params {
            let name = param["name"]
                .as_str()
                .ok_or("A CAD parameter has no name.")?;
            add(
                doc,
                format!("parameter:{name}"),
                format!("Parameter · {name}"),
                param,
                &mut remaining,
            )?;
        }
    } else if let Some(params) = model["params"].as_object() {
        for (name, value) in params {
            add(
                doc,
                format!("parameter:{name}"),
                format!("Parameter · {name}"),
                value,
                &mut remaining,
            )?;
        }
    }
    if let Some(settings) = model.as_object() {
        for (key, value) in settings {
            if !matches!(key.as_str(), "format" | "features" | "params") {
                add(
                    doc,
                    format!("setting:{key}"),
                    key.clone(),
                    value,
                    &mut remaining,
                )?;
            }
        }
    }
    Ok(())
}

fn add(
    doc: &mut Document,
    id: String,
    name: String,
    value: &Value,
    remaining: &mut usize,
) -> Result<(), String> {
    let mut fields = BTreeMap::new();
    fn flatten(
        value: &Value,
        path: &str,
        fields: &mut BTreeMap<String, String>,
        left: &mut usize,
    ) -> Result<(), String> {
        *left = left
            .checked_sub(1)
            .ok_or("Too many native CAD fields for interactive review.")?;
        if path.len() > 2048 {
            return Err("CAD feature path is too long.".into());
        }
        match value {
            Value::Object(obj) if !obj.is_empty() => {
                for (k, v) in obj {
                    let p = if path.is_empty() {
                        k.to_string()
                    } else {
                        format!("{path}.{k}")
                    };
                    flatten(v, &p, fields, left)?;
                }
            }
            Value::Array(arr) if !arr.is_empty() => {
                for (i, v) in arr.iter().enumerate() {
                    flatten(v, &format!("{path}[{i}]"), fields, left)?;
                }
            }
            leaf => {
                // Long embedded imports are represented by their content digest, never executed.
                let mut text = leaf
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| leaf.to_string());
                if text.len() > 4096 {
                    text = format!(
                        "{} bytes · SHA-256 {:x}",
                        text.len(),
                        Sha256::digest(text.as_bytes())
                    );
                }
                if fields
                    .insert(
                        if path.is_empty() {
                            "Value".into()
                        } else {
                            path.to_owned()
                        },
                        text,
                    )
                    .is_some()
                {
                    return Err("Ambiguous CAD field path.".into());
                }
            }
        }
        Ok(())
    }
    flatten(value, "", &mut fields, remaining)?;
    if doc.items.insert(id, Item { name, fields }).is_some() {
        return Err("Duplicate native CAD identity.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    const BEFORE: &[u8] = include_bytes!("../../../examples/compare/main/plate.eacad.json");
    const AFTER: &[u8] = include_bytes!("../../../examples/compare/wide-bore/plate.eacad.json");

    #[test]
    fn website_packed_pair_retains_dimensions_expressions_and_entities() {
        let a = parse("plate.eacad.json", BEFORE).unwrap();
        let b = parse("plate.eacad.json", AFTER).unwrap();
        for (key, field, left, right) in [
            ("feature:1", "height", "6 mm", "8 mm"),
            ("parameter:plate_width", "expression", "70 mm", "74 mm"),
            ("entity:A1", "Length", "70 mm", "74 mm"),
            ("entity:B1", "Diameter", "26 mm", "38 mm"),
        ] {
            assert_eq!(a.items[key].fields[field], left);
            assert_eq!(b.items[key].fields[field], right);
        }
        let pair = crate::scene::Pair::new([a.drawing.unwrap(), b.drawing.unwrap()]);
        let entities: std::collections::BTreeSet<_> =
            pair.deltas.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(entities, ["entity:A1", "entity:B1"].into_iter().collect());
        assert!(pair.deltas.iter().all(|d| d.bounds.span() > 0.));
    }

    #[test]
    fn damaged_checkpoints_and_duplicate_feature_ids_are_not_interpreted_as_deletions() {
        let mut wrapper: Value = serde_json::from_slice(BEFORE).unwrap();
        wrapper["sha256"] = "invalid".into();
        assert!(
            parse("plate.eacad.json", &serde_json::to_vec(&wrapper).unwrap())
                .err()
                .unwrap()
                .contains("checksum")
        );
        let model = br#"{"format":"solidcraft/57","features":[{"id":1,"type":"box"},{"id":1,"type":"hole"}]}"#;
        assert!(parse("plate.sc", model).is_err());
    }

    #[test]
    fn drawing_only_checkpoints_keep_declared_units_and_signal_unsupported_entities() {
        let drawing = b"0\nSECTION\n2\nHEADER\n9\n$INSUNITS\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nLINE\n5\nA\n10\n0\n20\n0\n11\n3\n21\n4\n0\nINSERT\n2\nbolt\n0\nENDSEC\n0\nEOF\n";
        let wrapper = serde_json::json!({"schema":"engacademi.cad.v1","drawing":{"name":"test.dxf","data":STANDARD.encode(drawing)},"sha256":format!("{:x}",Sha256::digest(drawing))});
        let d = parse("test.eacad.json", &serde_json::to_vec(&wrapper).unwrap()).unwrap();
        assert_eq!(d.items["entity:A"].fields["Length"], "5 in");
        assert_eq!(d.warnings.len(), 1);
    }
}
