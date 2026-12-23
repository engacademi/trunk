//! Front-copper plan in KiCad board coordinates (mm, positive y down).
use super::{value, Term};
use crate::{
    formats::Document,
    scene::{Kind, Object, Point, Scene, Shape},
};
use std::{collections::BTreeMap, f64::consts::FRAC_PI_2};

const LIMIT: usize = 1024;
type XY = [f64; 2];
fn tag<'a>(v: &'a [Term<'a>]) -> &'a str {
    v.first().and_then(Term::atom).unwrap_or("")
}
fn child<'a>(v: &'a [Term<'a>], key: &str) -> Option<&'a [Term<'a>]> {
    v.iter().filter_map(Term::list).find(|s| tag(s) == key)
}
fn num(v: &[Term<'_>], i: usize) -> Option<f64> {
    v.get(i)?
        .atom()?
        .parse::<f64>()
        .ok()
        .filter(|x| x.is_finite() && x.abs() <= 1.0e8)
}
fn xy(v: &[Term<'_>], key: &str) -> Option<XY> {
    let row = child(v, key)?;
    Some([num(row, 1)?, num(row, 2)?])
}
fn at(v: &[Term<'_>]) -> Option<(XY, f64)> {
    let row = child(v, "at")?;
    Some((
        [num(row, 1)?, num(row, 2)?],
        if row.len() > 3 { num(row, 3)? } else { 0. },
    ))
}
fn move_point([x, y]: XY, center: XY, degrees: f64) -> XY {
    let (s, c) = degrees.to_radians().sin_cos();
    [center[0] + x * c + y * s, center[1] - x * s + y * c]
}
fn point(p: XY) -> Point {
    [p[0] as f32, p[1] as f32, 0.]
}
fn display([x, y]: XY) -> String {
    let clean = |v: f64| {
        if v.abs() < 0.0000005 {
            "0".into()
        } else {
            format!("{v:.6}")
                .trim_end_matches('0')
                .trim_end_matches('.')
                .to_owned()
        }
    };
    format!("{}, {}", clean(x), clean(y))
}

/// Rectangles, circles, ovals and roundrects share the rounded-rectangle perimeter.
fn perimeter(w: f64, h: f64, r: f64) -> Vec<XY> {
    let mut points = vec![];
    for (corner, [sx, sy]) in [[1., 1.], [-1., 1.], [-1., -1.], [1., -1.]]
        .into_iter()
        .enumerate()
    {
        if r == 0. {
            points.push([sx * w / 2., sy * h / 2.]);
            continue;
        }
        for step in 0..=8 {
            let theta = (corner as f64 + step as f64 / 8.) * FRAC_PI_2;
            points.push([
                sx * (w / 2. - r) + r * theta.cos(),
                sy * (h / 2. - r) + r * theta.sin(),
            ]);
        }
    }
    points.push(points[0]);
    points
}
fn entry(label: String, kind: &str, layer: &str, points: Vec<XY>) -> Object {
    Object {
        label,
        shape: Shape::Wire(points.into_iter().map(point).collect()),
        properties: BTreeMap::from([
            ("PCB feature".into(), kind.into()),
            ("Layer".into(), layer.into()),
        ]),
    }
}
fn native_id<'a>(v: &'a [Term<'a>]) -> Option<&'a str> {
    value(v, "uuid").or_else(|| value(v, "tstamp"))
}
fn net(v: &[Term<'_>], obj: &mut Object) {
    if let Some(n) = child(v, "net") {
        obj.properties.insert(
            "Net".into(),
            n.iter()
                .skip(1)
                .filter_map(Term::atom)
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
}

struct Plan {
    scene: Scene,
    omitted: usize,
    ordinal: BTreeMap<String, usize>,
}
impl Plan {
    fn new() -> Self {
        Self {
            scene: Scene {
                kind: Kind::Circuit,
                objects: BTreeMap::new(),
            },
            omitted: 0,
            ordinal: BTreeMap::new(),
        }
    }
    fn key(&mut self, scope: &str, kind: &str, id: Option<&str>) -> String {
        let base = format!(
            "{scope}/{kind}/{}",
            id.unwrap_or("unnamed")
                .chars()
                .take(180)
                .collect::<String>()
        );
        let n = self.ordinal.entry(base.clone()).or_default();
        *n += 1;
        if *n == 1 {
            base
        } else {
            format!("{base} [{n}]")
        }
    }
    fn add(&mut self, scope: &str, kind: &str, id: Option<&str>, obj: Option<Object>) {
        if let Some(obj) = obj {
            let key = self.key(scope, kind, id);
            self.scene.objects.insert(key, obj);
        } else {
            self.omitted += 1;
        }
    }
    fn footprint(&mut self, v: &[Term<'_>]) {
        let reference = v
            .iter()
            .filter_map(Term::list)
            .find(|e| tag(e) == "property" && e.get(1).and_then(Term::atom) == Some("Reference"))
            .and_then(|p| p.get(2))
            .and_then(Term::atom);
        let prefix = self.key(
            "board",
            "footprint",
            native_id(v).or(reference).or_else(|| v.get(1)?.atom()),
        );
        for pad in v.iter().filter_map(Term::list).filter(|p| tag(p) == "pad") {
            if self.scene.objects.len() >= LIMIT || value(v, "layer") != Some("F.Cu") {
                self.omitted += 1;
                continue;
            }
            let number = pad.get(1).and_then(Term::atom).unwrap_or("");
            let obj = at(v).and_then(|(origin, rotation)| {
                pad_outline(pad, reference.unwrap_or("Footprint"), origin, rotation)
            });
            self.add(&prefix, "pad", native_id(pad).or(Some(number)), obj);
        }
    }
}
fn pad_outline(v: &[Term<'_>], reference: &str, origin: XY, fp_angle: f64) -> Option<Object> {
    let layers = child(v, "layers")?;
    let layer = layers
        .iter()
        .skip(1)
        .filter_map(Term::atom)
        .find(|l| *l == "F.Cu" || *l == "*.Cu")?;
    let (offset, angle) = at(v)?;
    let center = move_point(offset, origin, fp_angle);
    let [w, h] = xy(v, "size")?;
    if w <= 0. || h <= 0. {
        return None;
    }
    let shape = v.get(3)?.atom()?;
    let radius = match shape {
        "rect" => 0.,
        "circle" if w == h => w / 2.,
        "oval" => w.min(h) / 2.,
        "roundrect" => {
            num(child(v, "roundrect_rratio")?, 1).filter(|r| (0.0..=0.5).contains(r))? * w.min(h)
        }
        _ => return None,
    };
    let number = v.get(1)?.atom()?;
    let mut obj = entry(
        format!("{reference} · Pad {number}"),
        "Pad",
        layer,
        perimeter(w, h, radius)
            .into_iter()
            .map(|p| move_point(p, center, angle))
            .collect(),
    );
    obj.properties.extend([
        ("Center (mm)".into(), display(center)),
        ("Size (mm)".into(), display([w, h])),
        ("Shape".into(), shape.into()),
        ("Angle (degrees)".into(), angle.to_string()),
        ("Footprint".into(), reference.into()),
        ("Pad".into(), number.into()),
    ]);
    if shape == "roundrect" {
        obj.properties
            .insert("Corner radius (mm)".into(), radius.to_string());
    }
    if let Some(drill) = child(v, "drill") {
        obj.properties.insert(
            "Drill (mm)".into(),
            drill
                .iter()
                .skip(1)
                .filter_map(Term::atom)
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    net(v, &mut obj);
    Some(obj)
}
fn feature(v: &[Term<'_>]) -> Option<Object> {
    let kind = tag(v);
    let layer = value(v, "layer").unwrap_or("");
    if kind == "via" {
        let layer = child(v, "layers")?
            .iter()
            .skip(1)
            .filter_map(Term::atom)
            .find(|l| *l == "F.Cu" || *l == "*.Cu")?;
        let center = xy(v, "at")?;
        let d = num(child(v, "size")?, 1).filter(|d| *d > 0.)?;
        let pts = perimeter(d, d, d / 2.)
            .into_iter()
            .map(|p| move_point(p, center, 0.))
            .collect();
        let mut obj = entry(format!("Via · {}", display(center)), "Via", layer, pts);
        obj.properties.insert("Diameter (mm)".into(), d.to_string());
        obj.properties.insert("Center (mm)".into(), display(center));
        if let Some(drill) = value(v, "drill") {
            obj.properties.insert("Drill (mm)".into(), drill.into());
        }
        net(v, &mut obj);
        return Some(obj);
    }
    let (name, points) = match (kind, layer) {
        ("segment", "F.Cu") | ("gr_line", "Edge.Cuts") => (
            if kind == "segment" {
                "Track"
            } else {
                "Board edge"
            },
            vec![xy(v, "start")?, xy(v, "end")?],
        ),
        ("gr_rect", "Edge.Cuts") => {
            let a = xy(v, "start")?;
            let b = xy(v, "end")?;
            ("Board edge", vec![a, [b[0], a[1]], b, [a[0], b[1]], a])
        }
        ("gr_circle", "Edge.Cuts") => {
            let a = xy(v, "center")?;
            let b = xy(v, "end")?;
            let r = (b[0] - a[0]).hypot(b[1] - a[1]);
            (
                "Board edge",
                perimeter(2. * r, 2. * r, r)
                    .into_iter()
                    .map(|p| move_point(p, a, 0.))
                    .collect(),
            )
        }
        _ => return None,
    };
    let mut obj = entry(
        format!("{name} · {}", display(points[0])),
        name,
        layer,
        points,
    );
    for (k, label) in [
        ("start", "Start (mm)"),
        ("end", "End (mm)"),
        ("center", "Center (mm)"),
    ] {
        if let Some(p) = xy(v, k) {
            obj.properties.insert(label.into(), display(p));
        }
    }
    if let Some(w) =
        value(v, "width").or_else(|| child(v, "stroke").and_then(|s| value(s, "width")))
    {
        obj.properties.insert("Width (mm)".into(), w.into());
    }
    net(v, &mut obj);
    Some(obj)
}

fn build(root: &[Term<'_>]) -> Plan {
    let mut plan = Plan::new();
    for v in root.iter().filter_map(Term::list) {
        let kind = tag(v);
        match kind {
            "footprint" | "module" => plan.footprint(v),
            "segment" | "via" | "arc" | "zone" => {}
            _ if kind.starts_with("gr_") && value(v, "layer") == Some("Edge.Cuts") => {}
            _ => continue,
        }
        if matches!(kind, "footprint" | "module") {
            continue;
        }
        if plan.scene.objects.len() >= LIMIT {
            plan.omitted += 1;
            continue;
        }
        plan.add("board", kind, native_id(v), feature(v));
    }
    plan
}
pub(super) fn attach(root: &[Term<'_>], doc: &mut Document) {
    let plan = build(root);
    doc.field("Layout view","Front copper · track centerlines, pad and via perimeters, straight/circular board edges · mm");
    doc.field("Layout features", plan.scene.objects.len().to_string());
    doc.field("Other or limited features", plan.omitted.to_string());
    if !plan.scene.objects.is_empty() {
        doc.plan(plan.scene);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::Pair;
    const PCB: &str = r#"(kicad_pcb
        (footprint "R" (layer "F.Cu") (uuid fp) (at 10 20 90) (property "Reference" "R1")
            (pad "1" smd rect (at 2 1 90) (size 4 2) (layers "F.Cu") (uuid p1)))
        (segment (start 0 0) (end 5 8) (width 0.25) (layer "F.Cu") (uuid trace))
        (gr_rect (start 0 0) (end 12 22) (layer "Edge.Cuts") (uuid outline))
        (via (at 3 5) (size 1) (drill 0.35) (layers "F.Cu" "B.Cu") (uuid via))
        (segment (start 5 8) (end 12 6) (width 0.25) (layer "B.Cu"))
        (arc (start 0 0) (mid 3 5) (end 0 7) (layer "F.Cu")))"#;
    fn plan(text: &str) -> Plan {
        let root = super::super::parse(text).unwrap();
        build(root[0].list().unwrap())
    }
    #[test]
    fn board_coordinates_feature_identity_and_diff() {
        let first = plan(PCB);
        assert_eq!(first.omitted, 2);
        assert_eq!(first.scene.objects.len(), 4);
        let p = &first.scene.objects["board/footprint/fp/pad/p1"];
        assert_eq!(p.properties["Center (mm)"], "11, 18");
        let b = p.shape.bounds();
        assert_eq!(b.min, [10., 16., 0.]);
        assert_eq!(b.max, [12., 20., 0.]);
        assert_eq!(
            first.scene.objects["board/via/via"].shape.bounds().min,
            [2.5, 4.5, 0.]
        );
        assert_eq!(
            first.scene.objects["board/gr_rect/outline"]
                .shape
                .bounds()
                .max,
            [12., 22., 0.]
        );
        let second = plan(
            &PCB.replace("(width 0.25)", "(width 0.34)")
                .replace("(at 2 1 90)", "(at 4 1 90)"),
        );
        let changes = Pair::new([first.scene, second.scene]).deltas;
        assert_eq!(changes.len(), 2);
        assert!(changes
            .iter()
            .any(|d| d.id == "board/segment/trace" && d.detail.contains("0.34")));
        assert!(changes
            .iter()
            .any(|d| d.id == "board/footprint/fp/pad/p1" && d.detail.contains("11, 16")));
    }
    #[test]
    fn plan_truncation_and_missing_positions_are_explicit() {
        let trace = "(segment (start 0 0) (end 1 2) (width 0.2) (layer F.Cu))";
        let s = format!(
            "(kicad_pcb {} (segment (layer F.Cu)))",
            trace.repeat(LIMIT + 1)
        );
        let p = plan(&s);
        assert_eq!((p.scene.objects.len(), p.omitted), (LIMIT, 2));
        let p=plan("(kicad_pcb (footprint part (layer F.Cu) (pad 1 smd rect (at 0 0) (size 2 4) (layers F.Cu))))");
        assert!(p.scene.objects.is_empty());
        assert_eq!(p.omitted, 1);
    }
}
