//! What changed between two versions of a design, named and measured by the website's own comparison.
use crate::sandbox;
use std::str::from_utf8;

/// A line for each difference: `C1 · Capacitor: capacitance 100 µF → 220 µF, +120 µF (+120%)`. Empty when the comparison
/// does not know this kind of design.
pub fn describe(name: &str, before: &[u8], after: &[u8]) -> Vec<String> {
    let (Ok(before), Ok(after)) = (from_utf8(before), from_utf8(after)) else {
        return vec![];
    };
    let Ok(answer) = sandbox::call("describe", &[name, before, after]) else {
        return vec![];
    };
    let list = answer["lines"].as_array().into_iter().flatten();
    let mut lines: Vec<String> = list
        .filter_map(|line| Some(line.as_str()?.to_string()))
        .collect();
    // Where a part is drawn changes nothing it does. One line says that much.
    match (answer["drawing"].as_u64().unwrap_or(0), lines.is_empty()) {
        (0, _) => {}
        (_, true) => lines.push("Only the drawing changed".into()),
        (1, false) => lines.push("1 more difference is only in the drawing".into()),
        (more, false) => lines.push(format!("{more} more differences are only in the drawing")),
    }
    lines
}
