//! Immutable, bounded geometry read from individual repository blobs.
use super::art::{Art, Ink};
use std::collections::{BTreeMap, BTreeSet};
use std::{ops::Range, sync::Arc};
#[path = "metrology.rs"]
mod metrology;

pub type Point = [f32; 3];
pub type Triangle = [Point; 3];
const MAX_FACES: usize = 200_000;
const MAX_OBJECTS: usize = 2048;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Solid,
    Circuit,
}

#[derive(Clone)]
pub enum Shape {
    Surface(Vec<Triangle>),
    Symbol {
        center: Point,
        lines: Vec<Vec<Point>>,
        caption: String,
    },
    Wire(Vec<Point>),
    /// Some of the marks and words of the scene's art.
    Flat {
        bounds: Bounds,
        marks: Range<u32>,
        words: Range<u32>,
    },
}

pub struct Object {
    pub label: String,
    pub shape: Shape,
    pub properties: BTreeMap<String, String>,
    /// It only says how the design is drawn.
    pub layout: bool,
}
pub struct Scene {
    pub kind: Kind,
    pub objects: BTreeMap<String, Object>,
    pub art: Art,
}
impl Scene {
    pub fn new(kind: Kind, objects: BTreeMap<String, Object>) -> Self {
        Self {
            kind,
            objects,
            art: Art::default(),
        }
    }
    /// Copper is only on a circuit board.
    pub fn is_board(&self) -> bool {
        self.art.marks.iter().any(|m| {
            matches!(
                m.ink,
                Ink::FrontCopper | Ink::BackCopper | Ink::FrontPad | Ink::BackPad | Ink::Pad
            )
        })
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Bounds {
    pub min: Point,
    pub max: Point,
}
impl Default for Bounds {
    fn default() -> Self {
        Self {
            min: [f32::INFINITY; 3],
            max: [f32::NEG_INFINITY; 3],
        }
    }
}
impl Bounds {
    pub fn include(&mut self, point: Point) {
        for (i, v) in point.into_iter().enumerate() {
            self.min[i] = self.min[i].min(v);
            self.max[i] = self.max[i].max(v);
        }
    }
    pub fn center(self) -> Point {
        std::array::from_fn(|i| (self.min[i] + self.max[i]) * 0.5)
    }
    pub fn span(self) -> f32 {
        (0..3)
            .map(|i| (self.max[i] - self.min[i]).powi(2))
            .sum::<f32>()
            .sqrt()
            .max(0.001)
    }
}
impl Shape {
    pub fn bounds(&self) -> Bounds {
        let mut b = Bounds::default();
        match self {
            Self::Surface(faces) => faces.iter().flatten().for_each(|&p| b.include(p)),
            Self::Symbol { center, lines, .. } => {
                b.include(*center);
                lines.iter().flatten().for_each(|&p| b.include(p));
            }
            Self::Wire(points) => points.iter().for_each(|&p| b.include(p)),
            Self::Flat { bounds, .. } => b = *bounds,
        }
        b
    }
}
type VertexKey = [u32; 3];
type FaceKey = [VertexKey; 3];
fn vertex_key(p: Point) -> VertexKey {
    p.map(|v| if v == 0. { 0 } else { v.to_bits() })
}
fn face_key(t: &Triangle) -> FaceKey {
    let mut k = t.map(vertex_key);
    k.sort_unstable();
    k
}
pub fn normal(t: Triangle) -> Point {
    let sub = |p: Point, q: Point| [p[0] - q[0], p[1] - q[1], p[2] - q[2]];
    let a = sub(t[1], t[0]);
    let b = sub(t[2], t[0]);
    let n = [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ];
    let len = dot(n, n).sqrt().max(f32::MIN_POSITIVE);
    n.map(|x| x / len)
}
pub fn dot(a: Point, b: Point) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub struct Edge {
    pub ends: [Point; 2],
    pub normal: Point,
    pub adjacent: Option<Point>,
}
pub(super) fn outlines(faces: &[Triangle]) -> Vec<Edge> {
    let mut edges = BTreeMap::new();
    for t in faces {
        let n = normal(*t);
        for i in 0..3 {
            let ends = [t[i], t[(i + 1) % 3]];
            let mut k = ends.map(vertex_key);
            k.sort_unstable();
            let e = edges.entry(k).or_insert_with(|| Edge {
                ends,
                normal: n,
                adjacent: None,
            });
            if e.ends != ends || e.normal != n {
                e.adjacent = Some(n);
            }
        }
    }
    // Keep boundaries and potential view-dependent silhouettes, drop coplanar tessellation lines.
    edges
        .into_values()
        .filter(|e| e.adjacent.is_none_or(|n| dot(e.normal, n) < 0.99999))
        .collect()
}
/// What changed, and its value on each side. None for something that has no value.
pub(crate) type Change = (String, Option<[String; 2]>);

/// One difference between two revisions.
pub struct Delta {
    pub id: String,
    /// The thing that changed: `C1`, or `Bore`.
    pub label: String,
    /// What changed about it: `Capacitance`. `Added` or `Removed` for the thing itself.
    pub what: String,
    pub values: Option<[String; 2]>,
    /// Only the drawing changed, and not what it means.
    pub layout: bool,
    /// More about something that was added or removed.
    pub properties: Vec<String>,
    pub bounds: Bounds,
    pub outlines: Arc<[Vec<Edge>; 2]>,
}
impl Delta {
    pub fn detail(&self) -> String {
        match &self.values {
            Some([before, after]) => format!("{}  {before} → {after}", self.what),
            None => self.what.clone(),
        }
    }
    /// The same as a person would say it: "C1 capacitance: 1 µF to 2.2 µF".
    pub fn words(&self) -> String {
        let thing = super::table::named(&self.label, &self.what);
        match &self.values {
            Some([before, after]) => {
                match distance(before, after).filter(|_| self.what == "Position") {
                    Some(moved) => format!("{} moved by {moved}", self.label),
                    None => format!("{thing}: {before} to {after}"),
                }
            }
            None => thing,
        }
    }
}
/// How far apart two places are, both written as `12.5, 10 mm`.
fn distance(before: &str, after: &str) -> Option<String> {
    let read = |place: &str| {
        let (x, y) = place.strip_suffix(" mm")?.split_once(", ")?;
        Some([x.parse::<f64>().ok()?, y.parse::<f64>().ok()?])
    };
    let ([x0, y0], [x1, y1]) = (read(before)?, read(after)?);
    Some(format!(
        "{} mm",
        super::art::figure((x1 - x0).hypot(y1 - y0))
    ))
}

pub struct Pair {
    pub scenes: [Scene; 2],
    pub deltas: Vec<Delta>,
    pub bounds: Bounds,
}
impl Pair {
    /// What differs, in words.
    pub fn says(&self) -> Vec<String> {
        let matter =
            super::table::counted(self.deltas.iter().filter(|d| !d.layout).map(Delta::words));
        if matter.is_empty() && !self.deltas.is_empty() {
            return vec!["Drawn differently".into()];
        }
        matter
    }
    pub fn new(scenes: [Scene; 2]) -> Self {
        // Where a part sits on a board matters. In a circuit it is only how it is drawn.
        let board = scenes.iter().any(Scene::is_board);
        let mut bounds = Bounds::default();
        let mut deltas = vec![];
        let ids: BTreeSet<_> = scenes.iter().flat_map(|s| s.objects.keys()).collect();
        for id in ids {
            let obj = scenes.each_ref().map(|s| s.objects.get(id));
            let mut area = Bounds::default();
            let mut lines: [Vec<Edge>; 2] = Default::default();
            for x in obj.iter().flatten() {
                let b = x.shape.bounds();
                for p in [b.min, b.max] {
                    bounds.include(p);
                    area.include(p);
                }
            }
            let mut properties = Vec::new();
            let what = match obj {
                [Some(a), Some(b)] => match (&a.shape, &b.shape) {
                    (Shape::Surface(left), Shape::Surface(right)) => {
                        let sets =
                            [left, right].map(|f| f.iter().map(face_key).collect::<BTreeSet<_>>());
                        if sets[0] == sets[1] {
                            if a.properties.get("mesh-unit") != b.properties.get("mesh-unit") {
                                let previous = a
                                    .properties
                                    .get("mesh-unit")
                                    .map_or("unspecified", String::as_str);
                                let next = b
                                    .properties
                                    .get("mesh-unit")
                                    .map_or("unspecified", String::as_str);
                                deltas.push(Delta {
                                    id: id.clone(),
                                    label: b.label.clone(),
                                    what: "Declared units".into(),
                                    values: Some([previous.into(), next.into()]),
                                    layout: false,
                                    properties: vec![],
                                    bounds: area,
                                    outlines: Arc::new([outlines(left), outlines(right)]),
                                });
                            }
                            continue;
                        }
                        area = Bounds::default();
                        let changed = std::array::from_fn::<_, 2, _>(|i| {
                            [left, right][i]
                                .iter()
                                .filter(|f| !sets[1 - i].contains(&face_key(f)))
                                .copied()
                                .collect::<Vec<_>>()
                        });
                        for (i, changed) in changed.iter().enumerate() {
                            for &p in changed.iter().flatten() {
                                area.include(p);
                            }
                            lines[i] = outlines(changed);
                        }
                        let edge_keys = lines.each_ref().map(|edges| {
                            edges
                                .iter()
                                .map(|edge| {
                                    let mut k = edge.ends.map(vertex_key);
                                    k.sort_unstable();
                                    k
                                })
                                .collect::<BTreeSet<_>>()
                        });
                        if edge_keys[0] == edge_keys[1]
                            && metrology::same_planar_patch(&changed[0], &changed[1])
                        {
                            continue;
                        }
                        for (side, edges) in lines.iter_mut().enumerate() {
                            edges.retain(|edge| {
                                let mut k = edge.ends.map(vertex_key);
                                k.sort_unstable();
                                !edge_keys[1 - side].contains(&k)
                            });
                        }
                        let measures =
                            metrology::changes(a, b, [left, right], [&changed[0], &changed[1]]);
                        let outlines = Arc::new(lines);
                        for (what, values) in measures {
                            deltas.push(Delta {
                                id: id.clone(),
                                label: b.label.clone(),
                                what,
                                values,
                                layout: false,
                                properties: vec![],
                                bounds: area,
                                outlines: outlines.clone(),
                            });
                        }
                        continue;
                    }
                    _ if a.properties == b.properties => continue,
                    _ => {
                        let edges = Arc::new(lines);
                        for edit in super::electrical::changes(a, b) {
                            deltas.push(Delta {
                                id: id.clone(),
                                label: b.label.clone(),
                                layout: b.layout
                                    || (!board && LAYOUT.contains(&edit.field.as_str())),
                                what: edit.field,
                                values: Some([edit.before, edit.after]),
                                properties: vec![],
                                bounds: area,
                                outlines: edges.clone(),
                            });
                        }
                        continue;
                    }
                },
                _ => {
                    let side = usize::from(obj[0].is_none());
                    if let Shape::Surface(f) = &obj[side].unwrap().shape {
                        lines[side] = outlines(f);
                    } else {
                        properties = super::electrical::snapshot(obj[side].unwrap());
                    }
                    if side == 0 {
                        "Removed".into()
                    } else {
                        "Added".into()
                    }
                }
            };
            let thing = obj[1].or(obj[0]).unwrap();
            deltas.push(Delta {
                id: id.clone(),
                label: thing.label.clone(),
                layout: thing.layout,
                what,
                values: None,
                properties,
                bounds: area,
                outlines: Arc::new(lines),
            });
        }
        if !bounds.min[0].is_finite() {
            bounds.include([0.; 3]);
            bounds.include([1.; 3]);
        }
        Self {
            scenes,
            deltas,
            bounds,
        }
    }
}

fn coord(s: &str) -> Result<f32, String> {
    s.parse::<f32>()
        .ok()
        .filter(|v| v.is_finite() && v.abs() <= 1e8)
        .ok_or_else(|| "Invalid model coordinate".into())
}
fn obj_scene(text: &str) -> Result<Scene, String> {
    let mut vertices = Vec::new();
    let mut groups: BTreeMap<String, Vec<Triangle>> = BTreeMap::new();
    let mut object = "Model".to_string();
    let mut group = String::new();
    let mut total = 0;
    for line in text.lines() {
        let mut fields = line
            .split('#')
            .next()
            .unwrap_or_default()
            .split_ascii_whitespace();
        match fields.next() {
            Some("v") => {
                if vertices.len() >= MAX_FACES * 3 {
                    return Err("Vertex limit exceeded".into());
                }
                let mut p = [0.; 3];
                for value in &mut p {
                    *value = coord(fields.next().ok_or("Incomplete vertex")?)?;
                }
                vertices.push(p);
            }
            Some("g" | "o") => {
                let kind = line.trim_start().chars().next().unwrap();
                let text = fields.collect::<Vec<_>>().join(" ");
                if text.len() > 240 {
                    return Err("Group name too long".into());
                }
                if kind == 'o' {
                    object = text;
                    group.clear()
                } else {
                    group = text
                }
            }
            Some("f") => {
                let mut face = vec![];
                for field in fields {
                    if face.len() >= 256 {
                        return Err("Face exceeds 256 vertices".into());
                    }
                    let index = field
                        .split('/')
                        .next()
                        .unwrap_or("")
                        .parse::<isize>()
                        .map_err(|_| "Invalid OBJ index")?;
                    let i = if index > 0 {
                        index - 1
                    } else {
                        vertices.len() as isize + index
                    };
                    face.push(
                        *vertices
                            .get(i as usize)
                            .ok_or("OBJ vertex outside this model")?,
                    );
                }
                if face.len() < 3 {
                    return Err("Incomplete model face".into());
                }
                total += face.len() - 2;
                if total > MAX_FACES {
                    return Err(format!("Interactive model limit is {MAX_FACES} triangles"));
                }
                let key = match (object.as_str(), group.as_str()) {
                    (o, "") => o.to_owned(),
                    ("Model" | "", g) => g.to_owned(),
                    (o, g) => format!("{o} / {g}"),
                };
                let tris = groups.entry(key).or_default();
                let reference = normal([face[0], face[1], face[2]]);
                for i in 0..face.len() {
                    if dot(
                        reference,
                        normal([
                            face[i],
                            face[(i + 1) % face.len()],
                            face[(i + 2) % face.len()],
                        ]),
                    ) < -0.0001
                    {
                        return Err("Triangulate concave OBJ faces to view this model.".into());
                    }
                }
                for i in 1..face.len() - 1 {
                    tris.push([face[0], face[i], face[i + 1]]);
                }
                if groups.len() > MAX_OBJECTS {
                    return Err("Model part limit exceeded".into());
                }
            }
            _ => {}
        }
    }
    let mut scene = from_groups(groups)?;
    if let Some(unit) = metrology::obj_unit(text) {
        for obj in scene.objects.values_mut() {
            obj.properties.insert("mesh-unit".into(), unit.into());
        }
    }
    Ok(scene)
}
/// What about a schematic part only says where and how it is drawn.
const LAYOUT: [&str; 5] = [
    "Place on the sheet",
    "Position",
    "Rotation",
    "Mirrored",
    "Waypoints",
];

fn from_groups(groups: BTreeMap<String, Vec<Triangle>>) -> Result<Scene, String> {
    if groups.is_empty() {
        return Err("No triangular surfaces found.".into());
    }
    Ok(Scene::new(
        Kind::Solid,
        groups
            .into_iter()
            .map(|(name, tris)| {
                (
                    name.clone(),
                    Object {
                        label: name,
                        shape: Shape::Surface(tris),
                        properties: BTreeMap::new(),
                        layout: false,
                    },
                )
            })
            .collect(),
    ))
}

fn stl_scene(bytes: &[u8]) -> Result<Scene, String> {
    let mut tris = Vec::new();
    let n = bytes
        .get(80..84)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
    if let Some(count) = n.filter(|&n| n as u64 * 50 + 84 == bytes.len() as u64) {
        if count > MAX_FACES {
            return Err("Interactive STL face limit exceeded".into());
        }
        for face in bytes[84..].as_chunks::<50>().0 {
            let mut t = [[0.; 3]; 3];
            for (c, raw) in t.iter_mut().flatten().zip(face[12..48].as_chunks::<4>().0) {
                *c = f32::from_le_bytes(*raw);
                if !c.is_finite() || c.abs() > 1e8 {
                    return Err("Invalid STL vertex".into());
                }
            }
            tris.push(t);
        }
    } else {
        let text = std::str::from_utf8(bytes).map_err(|_| "Unrecognized STL file")?;
        let mut points = Vec::new();
        for l in text.lines() {
            let mut it = l.split_ascii_whitespace();
            if it.next() == Some("vertex") {
                if points.len() >= MAX_FACES * 3 {
                    return Err("Interactive STL face limit exceeded".into());
                }
                points.push([
                    coord(it.next().ok_or("Incomplete STL")?)?,
                    coord(it.next().ok_or("Incomplete STL")?)?,
                    coord(it.next().ok_or("Incomplete STL")?)?,
                ]);
            }
        }
        if points.len() % 3 != 0 {
            return Err("Incomplete STL triangle".into());
        }
        tris.extend_from_slice(points.as_chunks::<3>().0);
    }
    from_groups(
        BTreeMap::from([("Surface".into(), tris)])
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .collect(),
    )
}

pub fn priority(path: &str) -> u8 {
    let s = path.to_ascii_lowercase();
    if s.ends_with(".obj") || s.ends_with(".stl") {
        0
    } else if s.ends_with(".easim.json") {
        1
    } else if s.ends_with(".png") || s.ends_with(".jpeg") || s.ends_with(".jpg") {
        2
    } else {
        3
    }
}
pub fn parse(path: &str, bytes: &[u8]) -> Result<Scene, String> {
    let p = path.to_ascii_lowercase();
    if p.ends_with(".obj") {
        return obj_scene(std::str::from_utf8(bytes).map_err(|_| "Invalid OBJ text")?);
    }
    if p.ends_with(".stl") {
        return stl_scene(bytes);
    }
    super::schematic::parse(bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn compares_the_packaged_mesh_and_schematic_by_object() {
        let parse = |name: &str, b: &[u8]| super::parse(name, b).unwrap();
        let path = "part.obj";
        let pair = Pair::new([
            parse(
                path,
                include_bytes!("../../../examples/compare/main/flange.obj"),
            ),
            parse(
                path,
                include_bytes!("../../../examples/compare/wide-bore/flange.obj"),
            ),
        ]);
        assert_eq!(pair.deltas.len(), 1);
        let d = &pair.deltas[0];
        assert_eq!(d.label, "Bore");
        assert_eq!(d.detail(), "Bore diameter  26 mm → 38 mm");
        assert!(d.outlines.iter().all(|lines| !lines.is_empty()));
        let pair = Pair::new([
            parse(
                "filter.easim.json",
                include_bytes!("../../../examples/compare/main/filter.easim.json"),
            ),
            parse(
                "filter.easim.json",
                include_bytes!("../../../examples/compare/wide-bore/filter.easim.json"),
            ),
        ]);
        assert_eq!(pair.deltas.len(), 1);
        assert_eq!(pair.deltas[0].label, "C1");
        assert_eq!(pair.deltas[0].detail(), "Capacitance  1 µF → 2.2 µF");
        assert_eq!(pair.deltas[0].words(), "C1 capacitance: 1 µF to 2.2 µF");
    }
    #[test]
    fn circuit_identities_record_additions_removals_and_moves() {
        let node = |id: &str, x| json!({"id":id,"kind":"AND","x":x,"y":0,"width":1});
        let build = |nodes| {
            let data = json!({"format":"engacademi.easim","schemaVersion":1,"design":{"nodes":[],"edges":[],"digital":{"circuit":{"nodes":nodes,"wires":[]}}}});
            super::parse("gates.easim.json", data.to_string().as_bytes()).unwrap()
        };
        let pair = Pair::new([
            build(vec![node("retired", 80), node("move", 20)]),
            build(vec![node("move", 40), node("added", 90)]),
        ]);
        assert_eq!(pair.deltas.len(), 3);
        assert!(pair
            .deltas
            .iter()
            .any(|d| d.label == "move" && d.detail().contains("(20, 0) → (40, 0)")));
        assert!(pair
            .deltas
            .iter()
            .any(|d| d.label == "added" && d.what == "Added"));
        assert!(pair
            .deltas
            .iter()
            .any(|d| d.label == "retired" && d.what == "Removed"));
    }
    #[test]
    fn rejects_invalid_obj_and_reads_binary_and_text_stl() {
        for obj in ["v NaN 0 1\nf 1 1 1", "v 0 0 0\nf 0 1 1", "v 0 0 0\nf 1 2 3"] {
            assert!(obj_scene(obj).is_err());
        }
        let a=b"solid facet\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\nendloop\nendfacet\nendsolid facet";
        let mut b = vec![0u8; 134];
        b[80] = 1;
        b[108..112].copy_from_slice(&1f32.to_le_bytes());
        b[124..128].copy_from_slice(&1f32.to_le_bytes());
        let pair = Pair::new([stl_scene(a).unwrap(), stl_scene(&b).unwrap()]);
        assert!(pair.deltas.is_empty());
    }
}
