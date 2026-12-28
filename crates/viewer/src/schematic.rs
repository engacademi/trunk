//! Eng Academi's portable circuit design, keyed by stable component/wire IDs.
use super::scene::{Kind, Object, Point, Scene, Shape};
use serde_json::Value;
use std::collections::BTreeMap;

fn list<'a>(v: &'a Value, k: &str) -> Result<&'a [Value], String> {
    v.get(k)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .ok_or_else(|| format!("Missing circuit {k}"))
}
fn string<'a>(v: &'a Value, k: &str) -> Result<&'a str, String> {
    v[k].as_str()
        .filter(|s| !s.is_empty() && s.len() <= 256)
        .ok_or_else(|| format!("Invalid component {k}"))
}
fn position(v: &Value) -> Result<Point, String> {
    let number = |k: &str| {
        v[k].as_f64()
            .filter(|x| x.is_finite() && x.abs() < 1e8)
            .map(|x| x as f32)
            .ok_or("Invalid schematic position")
    };
    Ok([number("x")?, number("y")?, 0.])
}
fn properties(node: &Value) -> Result<BTreeMap<String, String>, String> {
    fn flatten(
        prefix: &str,
        value: &Value,
        out: &mut BTreeMap<String, String>,
    ) -> Result<(), String> {
        if out.len() > 256 {
            return Err("Component property limit exceeded".into());
        }
        match value {
            Value::Object(map) => {
                for (k, v) in map {
                    let key = if prefix.is_empty() {
                        k.clone()
                    } else {
                        format!("{prefix}.{k}")
                    };
                    flatten(&key, v, out)?;
                }
            }
            Value::Array(pins)
                if prefix == "params.definition.pins"
                    && pins.iter().all(|p| p["id"].as_str().is_some()) =>
            {
                let mut seen = std::collections::BTreeSet::new();
                for pin in pins {
                    let id = string(pin, "id")?;
                    if !seen.insert(id) {
                        return Err("Duplicate circuit pin identity".into());
                    }
                    flatten(&format!("{prefix}[{id}]"), pin, out)?;
                }
            }
            v => {
                out.insert(
                    prefix.into(),
                    v.as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| v.to_string()),
                );
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    flatten("", node, &mut out)?;
    Ok(out)
}

struct Node {
    center: Point,
    angle: f32,
    mirror: bool,
    device: String,
    name: String,
}
impl Node {
    fn transform(&self, x: f32, y: f32) -> Point {
        let (c, s) = (self.angle.cos(), self.angle.sin());
        let x = if self.mirror { -x } else { x };
        [
            self.center[0] + x * c - y * s,
            self.center[1] + x * s + y * c,
            0.,
        ]
    }
    fn pin(&self, p: &str, start: bool) -> Point {
        let x = match p {
            "p" | "in" | "a" => -30.,
            "n" | "out" | "k" => 30.,
            "g" => 0.,
            _ if start => 30.,
            _ => -30.,
        };
        self.transform(x, 0.)
    }
    fn symbol(&self) -> Vec<Vec<Point>> {
        let mut paths: Vec<Vec<[f32; 2]>> = vec![];
        match self.device.as_str() {
            "resistor" => paths.push(vec![
                [-30., 0.],
                [-19., 0.],
                [-15., -7.],
                [-10., 7.],
                [-5., -7.],
                [0., 7.],
                [5., -7.],
                [10., 7.],
                [15., -7.],
                [19., 0.],
                [30., 0.],
            ]),
            "capacitor" => paths.extend([
                vec![[-30., 0.], [-3., 0.]],
                vec![[-3., -12.], [-3., 12.]],
                vec![[3., -12.], [3., 12.]],
                vec![[3., 0.], [30., 0.]],
            ]),
            "ground" => paths.extend([
                vec![[0., 0.], [0., 7.]],
                vec![[-10., 7.], [10., 7.]],
                vec![[-7., 11.], [7., 11.]],
                vec![[-3., 15.], [3., 15.]],
            ]),
            "inductor" => {
                let mut pts = vec![[-30., 0.], [-20., 0.]];
                for i in 0..=40 {
                    pts.push([
                        -20. + i as f32,
                        -8. * (i as f32 * std::f32::consts::PI / 10.).sin().abs(),
                    ]);
                }
                pts.push([30., 0.]);
                paths.push(pts);
            }
            s if s.starts_with("voltage-") || s.starts_with("current-") => {
                paths.extend([
                    vec![[-30., 0.], [-14., 0.]],
                    vec![[14., 0.], [30., 0.]],
                    (0..=32)
                        .map(|i| {
                            let a = i as f32 * std::f32::consts::TAU / 32.;
                            [14. * a.cos(), 14. * a.sin()]
                        })
                        .collect(),
                ]);
            }
            _ => paths.extend([
                vec![[-30., 0.], [-23., 0.]],
                vec![
                    [-23., -12.],
                    [23., -12.],
                    [23., 12.],
                    [-23., 12.],
                    [-23., -12.],
                ],
                vec![[23., 0.], [30., 0.]],
            ]),
        }
        paths
            .into_iter()
            .map(|l| l.into_iter().map(|p| self.transform(p[0], p[1])).collect())
            .collect()
    }
}
fn add(objects: &mut BTreeMap<String, Object>, key: String, object: Object) -> Result<(), String> {
    if objects.insert(key, object).is_some() {
        return Err("Duplicate circuit identity".into());
    }
    Ok(())
}
fn graph(
    design: &Value,
    digital: bool,
    objects: &mut BTreeMap<String, Object>,
) -> Result<(), String> {
    let nodes = list(design, "nodes")?;
    let edges = list(design, if digital { "wires" } else { "edges" })?;
    if objects.len() + nodes.len() + edges.len() > 2048 {
        return Err("Interactive schematic limit is 2,048 components and wires.".into());
    }
    let mut placement = BTreeMap::new();
    let scope = if digital { "digital" } else { "analog" };
    for v in nodes {
        let id = string(v, "id")?;
        let params = &v["params"];
        let center = position(if digital { v } else { &v["position"] })?;
        let dev = params["device"]
            .as_str()
            .or_else(|| v["kind"].as_str())
            .unwrap_or("component");
        let name = params["reference"]
            .as_str()
            .filter(|s| !s.is_empty())
            .unwrap_or(id);
        let node = Node {
            name: name.into(),
            center,
            angle: (params["rotation"]
                .as_f64()
                .or_else(|| v["rotation"].as_f64())
                .unwrap_or(0.) as f32)
                .to_radians(),
            mirror: params["mirrored"]
                .as_bool()
                .or_else(|| v["mirrored"].as_bool())
                .unwrap_or(false),
            device: dev.into(),
        };
        let value = params["values"]["value"].as_str().unwrap_or("");
        let caption = if value.is_empty() {
            name.to_owned()
        } else {
            format!("{name}  {value}")
        };
        add(
            objects,
            format!("{scope}/node/{id}"),
            Object {
                label: name.into(),
                shape: Shape::Symbol {
                    center,
                    lines: node.symbol(),
                    caption,
                },
                properties: properties(v)?,
                layout: false,
            },
        )?;
        placement.insert(id, node);
    }
    for v in edges {
        let from = string(v, "from")?;
        let to = string(v, "to")?;
        let src = placement.get(from).ok_or("Unknown wire source")?;
        let dst = placement.get(to).ok_or("Unknown wire target")?;
        let output = v["output"].as_str().unwrap_or("out");
        let input = v["input"].as_str().unwrap_or("in");
        let port = v["port"].as_i64().unwrap_or(0);
        let a = src.pin(output, true);
        let b = dst.pin(input, false);
        let mut points = vec![a];
        if let Some(waypoints) = v["points"].as_array().or_else(|| v["waypoints"].as_array()) {
            if waypoints.len() > 1024 {
                return Err("Wire route limit exceeded".into());
            }
            for p in waypoints {
                points.push(position(p)?);
            }
        } else if a[0] != b[0] && a[1] != b[1] {
            let x = (a[0] + b[0]) * 0.5;
            points.extend([[x, a[1], 0.], [x, b[1], 0.]]);
        }
        points.push(b);
        let fallback = format!("{from}.{output}/{to}.{input}/{port}");
        let id = v["id"].as_str().unwrap_or(&fallback);
        add(
            objects,
            format!("{scope}/wire/{id}"),
            Object {
                label: format!("Wire {} to {}", src.name, dst.name),
                shape: Shape::Wire(points),
                properties: properties(v)?,
                layout: false,
            },
        )?;
    }
    Ok(())
}
pub fn parse(bytes: &[u8]) -> Result<Scene, String> {
    let doc: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if doc["format"] != "engacademi.easim" || doc["schemaVersion"] != 1 {
        return Err("Unsupported Eng Academi circuit format".into());
    }
    let design = &doc["design"];
    let mut objects = BTreeMap::new();
    graph(design, false, &mut objects)?;
    if let Some(d) = design.pointer("/digital/circuit") {
        graph(d, true, &mut objects)?
    }
    Ok(Scene::new(Kind::Circuit, objects))
}

/// Recognize the Digital Canvas "Save circuit JSON" and checkpoint files by their content signature.
pub(super) fn standalone_digital(bytes: &[u8]) -> Option<Result<Scene, String>> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    if value.get("format")?.as_str()? != "engacademi.logic" {
        return None;
    }
    if value["version"].as_u64() != Some(2) {
        return Some(Err("Unsupported Eng Academi logic version".into()));
    }
    let mut objects = BTreeMap::new();
    Some(graph(&value, true, &mut objects).map(|()| Scene::new(Kind::Circuit, objects)))
}
