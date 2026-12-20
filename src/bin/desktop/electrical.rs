//! Present individual EASIM field changes without inferring connectivity from drawing geometry.
use super::scene::{Object, Shape};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

type Catalog = BTreeMap<(&'static str, &'static str), (&'static str, &'static str)>;
fn field(device: &str, key: &str) -> Option<(&'static str, &'static str)> {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG
        .get_or_init(|| {
            include_str!("circuit-fields.tsv")
                .lines()
                .map(|line| {
                    let fields: Vec<_> = line.split('\t').collect();
                    (
                        (fields[0], fields[1]),
                        (fields[2], fields.get(3).copied().unwrap_or("")),
                    )
                })
                .collect()
        })
        .get(&(device, key))
        .copied()
}

fn get<'a>(obj: &'a Object, key: &str) -> Option<&'a str> {
    obj.properties.get(key).map(String::as_str)
}
fn device(obj: &Object) -> &str {
    get(obj, "params.device")
        .or_else(|| get(obj, "kind"))
        .unwrap_or("")
}

fn quantity(raw: &str, unit: &str) -> String {
    if unit.is_empty() {
        return raw.into();
    }
    let input = raw.trim();
    if input.ends_with(unit) {
        return raw.into();
    }
    if input.parse::<f64>().is_ok_and(f64::is_finite) {
        return format!("{input} {unit}");
    }
    let start = input
        .trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == 'µ' || c == 'μ')
        .len();
    let (number, suffix) = input.split_at(start);
    if !number.trim().parse::<f64>().is_ok_and(f64::is_finite) {
        return raw.into();
    }
    let prefix = match suffix.to_ascii_lowercase().as_str() {
        "t" => "T",
        "g" => "G",
        "meg" => "M",
        "k" => "k",
        "m" => "m",
        "u" | "µ" | "μ" => "µ",
        "n" => "n",
        "p" => "p",
        "f" => "f",
        _ => return raw.into(),
    };
    format!("{} {prefix}{unit}", number.trim())
}
pub(super) fn display_value(obj: &Object, key: &str) -> Option<String> {
    get(obj, key).map(|value| {
        if let Some((_, unit)) = key
            .strip_prefix("params.values.")
            .and_then(|k| field(device(obj), k))
        {
            return quantity(value, unit);
        }
        if matches!(key, "rotation" | "params.rotation")
            && value.parse::<f64>().is_ok_and(f64::is_finite)
        {
            return format!("{value}°");
        }
        value.into()
    })
}
fn endpoint(obj: &Object, start: bool) -> String {
    let node = get(obj, if start { "from" } else { "to" }).unwrap_or("?");
    if let Some(pin) = get(obj, if start { "output" } else { "input" }) {
        if !start {
            if let Some(port) = get(obj, "port") {
                return format!("{node}.{pin}[{port}]");
            }
        }
        format!("{node}.{pin}")
    } else if !start && get(obj, "port").is_some() {
        format!("{node}[{}]", get(obj, "port").unwrap_or(""))
    } else {
        node.into()
    }
}
fn position(obj: &Object) -> String {
    let x = get(obj, "position.x")
        .or_else(|| get(obj, "x"))
        .unwrap_or("?");
    let y = get(obj, "position.y")
        .or_else(|| get(obj, "y"))
        .unwrap_or("?");
    format!("({x}, {y})")
}
fn shortened(value: &str, skip: usize) -> String {
    let mut chars = value.chars().skip(skip);
    let mut s: String = chars.by_ref().take(82).collect();
    if skip > 0 {
        s.insert(0, '…');
    }
    if chars.next().is_some() {
        s.push('…');
    }
    s
}
pub(super) struct Edit {
    pub field: String,
    pub before: String,
    pub after: String,
}
impl Edit {
    pub(super) fn summary(&self) -> String {
        format!("{}  {} → {}", self.field, self.before, self.after)
    }
}
fn edit(name: String, a: Option<String>, b: Option<String>) -> Option<Edit> {
    if a == b {
        return None;
    }
    let empty = |v: Option<String>| match v {
        None => "Absent".into(),
        Some(s) if s.is_empty() => "(empty)".into(),
        Some(s) => s,
    };
    let a = empty(a);
    let b = empty(b);
    let skip = a
        .chars()
        .zip(b.chars())
        .take_while(|(x, y)| x == y)
        .count()
        .saturating_sub(14);
    Some(Edit {
        field: name,
        before: shortened(&a, skip),
        after: shortened(&b, skip),
    })
}
fn field_name(key: &str, obj: &Object) -> String {
    if let Some(k) = key.strip_prefix("params.values.") {
        return field(device(obj), k)
            .map(|(label, _)| label)
            .unwrap_or(k)
            .into();
    }
    if let Some(pin) = key.strip_prefix("params.definition.pins[") {
        if let Some((id, attribute)) = pin.split_once("].") {
            return format!("Pin {id} · {attribute}");
        }
    }
    match key {
        "params.device" | "kind" => "Device",
        "params.reference" => "Reference",
        "params.rotation" | "rotation" => "Rotation",
        "params.mirrored" | "mirrored" => "Mirrored",
        "params.netLabel" => "Net label",
        "points" | "waypoints" => "Waypoints",
        "width" => "Bus width",
        "value" => "Value",
        _ => key.strip_prefix("params.").unwrap_or(key),
    }
    .into()
}
pub(super) fn changes(a: &Object, b: &Object) -> Vec<Edit> {
    let mut edits = vec![];
    let keys: BTreeSet<_> = a
        .properties
        .keys()
        .chain(b.properties.keys())
        .map(String::as_str)
        .collect();
    let wire = matches!(a.shape, Shape::Wire(_));
    if wire {
        for (start, label) in [(true, "Source pin"), (false, "Destination pin")] {
            edits.extend(edit(
                label.into(),
                Some(endpoint(a, start)),
                Some(endpoint(b, start)),
            ));
        }
    } else {
        edits.extend(edit(
            "Position".into(),
            Some(position(a)),
            Some(position(b)),
        ));
    }
    for key in keys {
        if wire && matches!(key, "from" | "to" | "input" | "output" | "port") {
            continue;
        }
        if !wire && matches!(key, "x" | "y" | "position.x" | "position.y") {
            continue;
        }
        if a.properties.get(key) == b.properties.get(key)
            && !(key.starts_with("params.values.") && device(a) != device(b))
        {
            continue;
        }
        let old = display_value(a, key);
        let new = display_value(b, key);
        // Numerically equivalent spellings are still distinct stored parameter edits.
        if old == new && get(a, key) != get(b, key) {
            edits.extend(edit(
                field_name(key, b),
                get(a, key).map(str::to_owned),
                get(b, key).map(str::to_owned),
            ));
        } else {
            edits.extend(edit(field_name(key, b), old, new));
        }
    }
    edits
}
pub(super) fn snapshot(obj: &Object) -> Vec<String> {
    if obj.properties.contains_key("PCB feature") {
        return obj
            .properties
            .iter()
            .map(|(name, value)| format!("{name}  {value}"))
            .collect();
    }
    if matches!(obj.shape, Shape::Wire(_)) {
        return vec![
            format!("Source pin  {}", endpoint(obj, true)),
            format!("Destination pin  {}", endpoint(obj, false)),
        ];
    }
    let mut out = vec![
        format!("Device  {}", device(obj)),
        format!("Position  {}", position(obj)),
    ];
    if let Some(v) = display_value(obj, "params.values.value") {
        out.push(format!("{}  {}", field_name("params.values.value", obj), v));
    }
    out
}

#[cfg(test)]
#[path = "../../../validation/electrical_checks.rs"]
mod checks;
