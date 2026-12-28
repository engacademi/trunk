use super::{Document, Item};
use crate::scene::{Kind, Object, Scene, Shape};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

type Record<'a> = [(i16, &'a str)];
fn field<'a>(record: &Record<'a>, code: i16) -> Option<&'a str> {
    record.iter().find(|(k, _)| *k == code).map(|(_, v)| *v)
}
fn number(record: &Record, code: i16) -> Result<f64, String> {
    field(record, code)
        .and_then(|v| v.parse().ok())
        .filter(|v: &f64| v.is_finite() && v.abs() <= 1e8)
        .ok_or_else(|| format!("Invalid DXF group {code}."))
}
fn format(v: f64, unit: &str) -> String {
    format!("{v} {unit}")
}

pub(super) fn read(bytes: &[u8], doc: &mut Document) -> Result<(), String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "CAD drawing preview requires ASCII DXF.")?;
    if text.as_bytes().contains(&0) {
        return Err("Binary DXF requires an ASCII DXF export.".into());
    }
    let mut lines = text.trim_end().lines();
    let mut pairs = Vec::new();
    while let Some(code) = lines.next() {
        let code = code.trim().parse().map_err(|_| "Invalid DXF group code.")?;
        let value = lines.next().ok_or("Incomplete DXF record.")?.trim();
        if pairs.len() >= 150_000 {
            return Err("DXF group limit exceeded.".into());
        }
        pairs.push((code, value));
    }
    let declared = pairs
        .windows(2)
        .find(|p| p[0] == (9, "$INSUNITS") && p[1].0 == 70)
        .map(|p| p[1].1);
    let unit = match declared {
        None | Some("0") => "drawing units".into(),
        Some("1") => "in".into(),
        Some("2") => "ft".into(),
        Some("4") => "mm".into(),
        Some("5") => "cm".into(),
        Some("6") => "m".into(),
        Some(n) => format!("DXF units ({n})"),
    };
    let mut objects = BTreeMap::new();
    let mut duplicates = BTreeMap::<String, usize>::new();
    let mut unsupported = BTreeMap::<String, usize>::new();
    let mut in_entities = false;
    let mut found = false;
    let mut index = 0;
    while index < pairs.len() {
        let (code, kind) = pairs[index];
        if code != 0 {
            index += 1;
            continue;
        }
        let start = index + 1;
        index = start;
        while index < pairs.len() && pairs[index].0 != 0 {
            index += 1;
        }
        let record = &pairs[start..index];
        if kind == "SECTION" {
            in_entities = field(record, 2) == Some("ENTITIES");
            found |= in_entities;
            continue;
        }
        if kind == "ENDSEC" {
            in_entities = false;
            continue;
        }
        if !in_entities {
            continue;
        }
        if !matches!(kind, "LINE" | "CIRCLE" | "ARC")
            || [30, 31, 38, 39, 67, 210, 220]
                .iter()
                .any(|&c| field(record, c).is_some_and(|v| v.parse::<f64>() != Ok(0.)))
            || field(record, 230).is_some_and(|v| v.parse::<f64>() != Ok(1.))
        {
            *unsupported.entry(kind.to_owned()).or_default() += 1;
            continue;
        }
        if objects.len() >= 1000 {
            return Err("DXF preview supports up to 1,000 planar entities.".into());
        }
        let layer = field(record, 8).unwrap_or("0");
        let handle = field(record, 5).filter(|id| !id.is_empty());
        let (x, y) = (number(record, 10)?, number(record, 20)?);
        let mut fields = BTreeMap::from([("Layer".into(), layer.to_owned())]);
        let point = |x: f64, y: f64| [x as f32, -(y as f32), 0.];
        let xy = |x: f64, y: f64| format!("({x}, {y}) {unit}");
        let points = if kind == "LINE" {
            let (xx, yy) = (number(record, 11)?, number(record, 21)?);
            fields.insert("Start".into(), xy(x, y));
            fields.insert("End".into(), xy(xx, yy));
            fields.insert("Length".into(), format((xx - x).hypot(yy - y), &unit));
            vec![point(x, y), point(xx, yy)]
        } else {
            let radius = number(record, 40)?;
            if radius <= 0. {
                return Err("DXF circle or arc has an invalid radius.".into());
            }
            fields.insert("Center".into(), xy(x, y));
            fields.insert("Radius".into(), format(radius, &unit));
            let (start, span) = if kind == "CIRCLE" {
                fields.insert("Diameter".into(), format(radius * 2., &unit));
                (0., 360.)
            } else {
                let a = number(record, 50)?;
                let b = number(record, 51)?;
                fields.insert("Start angle".into(), format!("{a}°"));
                fields.insert("End angle".into(), format!("{b}°"));
                let span = (b - a).rem_euclid(360.);
                fields.insert(
                    "Arc length".into(),
                    format(radius * span.to_radians(), &unit),
                );
                (a, span)
            };
            (0..=64)
                .map(|i| {
                    let a = (start + span * (i as f64 / 64.)).to_radians();
                    point(x + radius * a.cos(), y + radius * a.sin())
                })
                .collect()
        };
        let label = match handle {
            Some(h) => format!("{kind} {h} · {layer}"),
            None => format!("{kind} · {layer}"),
        };
        let id = if let Some(h) = handle {
            format!("entity:{}", h.to_uppercase())
        } else {
            let digest =
                Sha256::digest(serde_json::to_vec(&(kind, &fields)).map_err(|e| e.to_string())?);
            let key = format!("entity:{digest:x}");
            let seq = duplicates.entry(key.clone()).or_default();
            *seq += 1;
            format!("{key}:{seq}")
        };
        objects.insert(
            id.clone(),
            Object {
                label: label.clone(),
                shape: Shape::Wire(points),
                properties: fields.clone(),
                layout: false,
            },
        );
        if doc
            .items
            .insert(
                id,
                Item {
                    name: label,
                    fields,
                },
            )
            .is_some()
        {
            return Err("Duplicate DXF handle.".into());
        }
    }
    if !found || in_entities {
        return Err("DXF ENTITIES section missing or incomplete.".into());
    }
    if !unsupported.is_empty() {
        let omitted = unsupported
            .into_iter()
            .map(|(k, n)| format!("{n} {k}"))
            .collect::<Vec<_>>()
            .join(", ");
        doc.warnings.push(format!(
            "Outside planar line/circle/arc preview: {omitted}."
        ));
    }
    doc.drawing = Some(Scene::new(Kind::Circuit, objects));
    Ok(())
}
