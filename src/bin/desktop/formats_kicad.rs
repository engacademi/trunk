//! Bounded KiCad S-expression structure inspector. It treats attributes, names and IDs as data.
use super::Document;
use std::{borrow::Cow, collections::BTreeMap};
#[path = "formats_board.rs"]
mod board;

enum Term<'a> {
    Atom(Cow<'a, str>),
    List(Vec<Term<'a>>),
}
impl Term<'_> {
    fn atom(&self) -> Option<&str> {
        match self {
            Self::Atom(s) => Some(s),
            _ => None,
        }
    }
    fn list(&self) -> Option<&[Self]> {
        match self {
            Self::List(v) => Some(v),
            _ => None,
        }
    }
}

fn parse(src: &str) -> Result<Vec<Term<'_>>, String> {
    let mut stack = vec![Vec::new()];
    let mut i = 0;
    let mut count = 0;
    let bytes = src.as_bytes();
    while i < bytes.len() {
        if count >= 240_000 {
            return Err(
                "KiCad structure exceeds 240,000 tokens. Export the original for full review."
                    .into(),
            );
        }
        let token = match bytes[i] {
            b if b.is_ascii_whitespace() => {
                i += 1;
                continue;
            }
            b';' => {
                i += src[i..].find('\n').unwrap_or(src.len() - i);
                continue;
            }
            b'(' => {
                if stack.len() >= 80 {
                    return Err("KiCad nesting exceeds 80 levels.".into());
                }
                stack.push(Vec::new());
                i += 1;
                count += 1;
                continue;
            }
            b')' => {
                if stack.len() == 1 {
                    return Err("Unexpected closing parenthesis.".into());
                }
                i += 1;
                Term::List(stack.pop().unwrap())
            }
            b'"' => {
                i += 1;
                let start = i;
                let mut escaped = false;
                while i < bytes.len() && bytes[i] != b'"' {
                    if bytes[i] == b'\\' {
                        escaped = true;
                        i += 1;
                    }
                    i += 1;
                }
                if i >= bytes.len() {
                    return Err("Unterminated KiCad string.".into());
                }
                let s = &src[start..i];
                i += 1;
                Term::Atom(if escaped {
                    Cow::Owned(s.replace("\\\"", "\"").replace("\\\\", "\\"))
                } else {
                    Cow::Borrowed(s)
                })
            }
            _ => {
                let start = i;
                while i < bytes.len()
                    && !bytes[i].is_ascii_whitespace()
                    && !matches!(bytes[i], b'(' | b')' | b'"')
                {
                    i += 1;
                }
                Term::Atom(Cow::Borrowed(&src[start..i]))
            }
        };
        count += 1;
        stack.last_mut().unwrap().push(token);
    }
    if stack.len() != 1 {
        return Err("Unclosed KiCad expression.".into());
    }
    Ok(stack.pop().unwrap())
}
fn value<'a>(list: &'a [Term<'a>], key: &str) -> Option<&'a str> {
    list.iter()
        .filter_map(Term::list)
        .find(|v| v.first().and_then(Term::atom) == Some(key))?
        .get(1)?
        .atom()
}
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
    doc.excerpt(source);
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
        if tag == "kicad_pcb" {
            board::attach(list, &mut doc);
        }
        fields(list, &path, 0, &mut budget, &mut doc);
    }
    if budget == 0 {
        doc.field("Structure limit", "First 2,048 populated fields");
    }
    Ok(doc)
}
