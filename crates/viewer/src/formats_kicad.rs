//! Bounded KiCad S-expression structure inspector. It treats attributes, names and IDs as data.
use super::Document;
use crate::sexpr::{parse, value, Term};
use std::collections::BTreeMap;
fn short(s: &str) -> String {
    s.chars().take(180).collect()
}
fn fields(list: &[Term<'_>], path: &str, depth: usize, budget: &mut usize, doc: &mut Document) {
    if depth > 12 || *budget == 0 {
        return;
    }
    let atoms = list
        .iter()
        .skip(1)
        .filter_map(Term::atom)
        .take(24)
        .map(short)
        .collect::<Vec<_>>()
        .join(" ");
    if !atoms.is_empty() {
        doc.field(path, &atoms);
        *budget -= 1;
    }
    let mut counts = BTreeMap::<String, usize>::new();
    for child in list.iter().skip(1).filter_map(Term::list) {
        if *budget == 0 {
            break;
        }
        let Some(tag) = child.first().and_then(Term::atom) else {
            continue;
        };
        if matches!(tag, "uuid" | "tstamp") {
            continue;
        }
        let id = value(child, "uuid")
            .or_else(|| value(child, "tstamp"))
            .or_else(|| {
                if matches!(
                    tag,
                    "footprint"
                        | "symbol"
                        | "pad"
                        | "net"
                        | "property"
                        | "layer"
                        | "rule"
                        | "lib_id"
                        | "net_class"
                ) {
                    child.get(1).and_then(Term::atom)
                } else {
                    None
                }
            });
        let label = id
            .map(|v| format!("{} {}", short(tag), short(v)))
            .unwrap_or_else(|| short(tag));
        let n = counts.entry(label.clone()).or_default();
        *n += 1;
        let label = if *n == 1 {
            label
        } else {
            format!("{label} [{n}]")
        };
        fields(child, &format!("{path}/{label}"), depth + 1, budget, doc);
    }
}

pub(super) fn document(ext: &str, source: &str) -> Result<Document, String> {
    let roots = parse(source)?;
    let expected = match ext {
        "kicad_pcb" => &["kicad_pcb"][..],
        "kicad_sch" => &["kicad_sch"][..],
        "kicad_sym" => &["kicad_symbol_lib"][..],
        "kicad_mod" => &["footprint", "module"][..],
        "kicad_dru" => &["version", "rule"][..],
        _ => return Err("Unknown KiCad structure.".into()),
    };
    let title = match ext {
        "kicad_pcb" => "KiCad PCB",
        "kicad_mod" => "KiCad footprint",
        "kicad_sch" => "KiCad schematic",
        "kicad_sym" => "KiCad symbol library",
        _ => "KiCad design rules",
    };
    let mut doc = Document::new(title);
    if roots.is_empty() || (ext != "kicad_dru" && roots.len() != 1) {
        return Err("Missing or unexpected KiCad document root.".into());
    }
    let mut budget = 2048;
    for root in roots {
        let list = root.list().ok_or("Invalid KiCad root")?;
        let tag = list
            .first()
            .and_then(Term::atom)
            .filter(|t| expected.contains(t))
            .ok_or("KiCad root does not match this file type")?;
        let path = if tag == "rule" {
            format!(
                "rule {}",
                short(list.get(1).and_then(Term::atom).unwrap_or(""))
            )
        } else {
            tag.into()
        };
        fields(list, &path, 0, &mut budget, &mut doc);
    }
    if budget == 0 {
        doc.field("Structure limit", "First 2,048 populated fields");
    }
    Ok(doc)
}
