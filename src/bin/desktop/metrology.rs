//! Measurements of bounded OBJ/STL triangle meshes in their declared coordinate units.
use super::{vertex_key, Object, Triangle, VertexKey};
use std::collections::BTreeMap;
type Vector = [f64; 3];

fn sub(a: Vector, b: Vector) -> Vector {
    std::array::from_fn(|i| a[i] - b[i])
}
fn dot(a: Vector, b: Vector) -> f64 {
    (0..3).map(|i| a[i] * b[i]).sum()
}
fn cross(a: Vector, b: Vector) -> Vector {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn length(v: Vector) -> f64 {
    dot(v, v).sqrt()
}
fn unit(v: Vector) -> Option<Vector> {
    let len = length(v);
    (len > 0.).then(|| v.map(|x| x / len))
}
fn point(key: VertexKey) -> Vector {
    key.map(|x| f64::from(f32::from_bits(x)))
}
fn area(triangles: &[Triangle]) -> f64 {
    triangles
        .iter()
        .map(|tri| {
            let [a, b, c] = tri.map(|p| p.map(f64::from));
            0.5 * length(cross(sub(b, a), sub(c, a)))
        })
        .sum()
}

pub(super) fn obj_unit(text: &str) -> Option<&'static str> {
    let mut chosen = None;
    for line in text
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix('#'))
    {
        for part in line.split(',') {
            let text = part.trim().to_ascii_lowercase();
            let name = text
                .strip_prefix("units:")
                .or_else(|| text.strip_prefix("units="))
                .unwrap_or(&text)
                .trim();
            let unit = match name {
                "mm" | "millimetres" | "millimeters" => "mm",
                "cm" | "centimetres" | "centimeters" => "cm",
                "m" | "metres" | "meters" => "m",
                "in" | "inches" => "in",
                "ft" | "feet" => "ft",
                _ => continue,
            };
            if chosen.is_some_and(|old| old != unit) {
                return None;
            }
            chosen = Some(unit);
        }
    }
    chosen
}

/// Equal coplanar rim segments plus equal covered area tolerate a flipped diagonal.
/// Other remeshing retains an explicit surface-change entry.
pub(super) fn same_planar_patch(left: &[Triangle], right: &[Triangle]) -> bool {
    let Some(first) = left.first() else {
        return false;
    };
    if right.is_empty() {
        return false;
    }
    let [a, b, c] = first.map(|p| p.map(f64::from));
    let Some(n) = unit(cross(sub(b, a), sub(c, a))) else {
        return false;
    };
    let base_area = area(left);
    let tolerance = (base_area.sqrt() * 1e-6).max(1e-12);
    (area(right) - base_area).abs() <= base_area * 1e-6
        && left
            .iter()
            .chain(right)
            .flatten()
            .all(|p| dot(sub(p.map(f64::from), a), n).abs() <= tolerance)
}

fn number(v: f64) -> String {
    if v == 0. {
        return "0".into();
    }
    if v.abs() < 1e-4 || v.abs() >= 1e9 {
        return format!("{v:.5e}");
    }
    let digits = (5. - v.abs().log10().floor()).clamp(0., 10.) as usize;
    let s = format!("{v:.digits$}");
    if digits == 0 {
        s
    } else {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}
fn measurement(name: &str, before: f64, after: f64, units: [&str; 2], power: &str) -> String {
    if units[0] == units[1] {
        format!(
            "{name} {} → {} {}{power}",
            number(before),
            number(after),
            units[1]
        )
    } else {
        format!(
            "{name} {} {}{power} → {} {}{power}",
            number(before),
            units[0],
            number(after),
            units[1]
        )
    }
}

pub(super) fn changes(
    a: &Object,
    b: &Object,
    faces: [&[Triangle]; 2],
    changed: [&[Triangle]; 2],
) -> Vec<String> {
    let units = [a, b].map(|o| {
        o.properties
            .get("mesh-unit")
            .map_or("model units", String::as_str)
    });
    let bounds = [a, b].map(|o| o.shape.bounds());
    let extent = bounds.map(|bb| sub(bb.max.map(f64::from), bb.min.map(f64::from)));
    let tol = extent
        .iter()
        .flatten()
        .fold(1e-10f64, |m, &v| m.max(v * 1e-6));
    let centers = bounds.map(|bb| {
        std::array::from_fn::<_, 3, _>(|i| (f64::from(bb.min[i]) + f64::from(bb.max[i])) / 2.)
    });
    let mut rows = Vec::new();
    if let [Some(old), Some(new)] = changed.map(circular_wall) {
        if dot(old.axis, new.axis).abs() > 0.9999 && (old.diameter - new.diameter).abs() > tol {
            let name = if b
                .label
                .to_ascii_lowercase()
                .split(|c: char| !c.is_alphanumeric())
                .any(|w| w == "bore")
            {
                "Bore diameter"
            } else {
                "Circular diameter"
            };
            rows.push(measurement(name, old.diameter, new.diameter, units, ""));
        }
    }
    for (i, axis) in ["X", "Y", "Z"].into_iter().enumerate() {
        if (extent[0][i] - extent[1][i]).abs() > tol {
            rows.push(measurement(
                &format!("{axis} span"),
                extent[0][i],
                extent[1][i],
                units,
                "",
            ));
        }
        if (centers[0][i] - centers[1][i]).abs() > tol {
            rows.push(measurement(
                &format!("Bounds center {axis}"),
                centers[0][i],
                centers[1][i],
                units,
                "",
            ));
        }
    }
    if rows.is_empty() {
        let [old, new] = faces.map(area);
        if (old - new).abs() > old.max(new) * 1e-6 {
            rows.push(measurement("Mesh surface area", old, new, units, "²"));
        } else {
            rows.push("Surface tessellation changed".into());
        }
    }
    rows
}

struct Circle {
    axis: Vector,
    diameter: f64,
}

// Candidate axial edges must be repeated throughout a triangulated wall. A face
// contributes a rim chord only when it has both an axial edge and a perpendicular
// lower edge. End caps, partial arcs and a mere circular bounding box are insufficient.
fn circular_wall(faces: &[Triangle]) -> Option<Circle> {
    if faces.len() < 24 {
        return None;
    }
    let mut directions = BTreeMap::<[i16; 3], (usize, Vector)>::new();
    for tri in faces {
        for i in 0..3 {
            let Some(mut v) = unit(sub(tri[i].map(f64::from), tri[(i + 1) % 3].map(f64::from)))
            else {
                continue;
            };
            let major = (0..3)
                .max_by(|&a, &b| v[a].abs().total_cmp(&v[b].abs()))
                .unwrap();
            if v[major] < 0. {
                v = v.map(|x| -x);
            }
            let key = v.map(|x| (x * 1000.).round() as i16);
            directions.entry(key).or_insert((0, v)).0 += 1;
        }
    }
    let mut candidates = directions
        .into_values()
        .filter(|(n, _)| *n >= 12)
        .collect::<Vec<_>>();
    candidates.sort_by_key(|item| std::cmp::Reverse(item.0));
    let mut found = None;
    for (_, axis) in candidates.into_iter().take(4) {
        let origin = faces[0][0].map(f64::from);
        let span = faces
            .iter()
            .flatten()
            .map(|p| length(sub(p.map(f64::from), origin)))
            .fold(0., f64::max);
        let tolerance = (span * 2e-5).max(1e-12);
        let mut layers = BTreeMap::<(i64, i64), Vec<[VertexKey; 2]>>::new();
        for tri in faces {
            let pts = tri.map(|p| p.map(f64::from));
            let z = pts.map(|p| dot(sub(p, origin), axis));
            for i in 0..3 {
                let j = (i + 1) % 3;
                let k = (j + 1) % 3;
                if (z[i] - z[j]).abs() > tolerance || z[k] - z[i] <= tolerance {
                    continue;
                }
                if ![i, j]
                    .iter()
                    .any(|&end| length(cross(sub(pts[end], pts[k]), axis)) <= tolerance)
                {
                    continue;
                }
                let key = (
                    (z[i] / tolerance).round() as i64,
                    (z[k] / tolerance).round() as i64,
                );
                layers
                    .entry(key)
                    .or_default()
                    .push([vertex_key(tri[i]), vertex_key(tri[j])]);
            }
        }
        for edges in layers.into_values().filter(|e| e.len() >= 12) {
            let Some(diameter) = ring_diameter(edges, axis) else {
                continue;
            };
            // Multiple distinct wall bands or widths are ambiguous without persistent feature IDs.
            if found.is_some() {
                return None;
            }
            found = Some(Circle { axis, diameter });
        }
    }
    found
}

fn ring_diameter(edges: Vec<[VertexKey; 2]>, axis: Vector) -> Option<f64> {
    let mut links = BTreeMap::<VertexKey, Vec<VertexKey>>::new();
    for [a, b] in edges {
        links.entry(a).or_default().push(b);
        links.entry(b).or_default().push(a);
    }
    if links.len() < 12 || links.values().any(|v| v.len() != 2 || v[0] == v[1]) {
        return None;
    }
    let start = *links.first_key_value()?.0;
    let mut order = Vec::new();
    let mut current = start;
    let mut prev = None;
    loop {
        order.push(point(current));
        let neighbors = &links[&current];
        let next = if Some(neighbors[0]) == prev {
            neighbors[1]
        } else {
            neighbors[0]
        };
        prev = Some(current);
        current = next;
        if current == start {
            break;
        }
    }
    if order.len() != links.len() {
        return None;
    }
    let a = order[0];
    let ab = sub(order[order.len() / 3], a);
    let ac = sub(order[2 * order.len() / 3], a);
    let normal = cross(ab, ac);
    let scale = 2. * dot(normal, normal);
    if scale <= f64::MIN_POSITIVE {
        return None;
    }
    let u = cross(normal, ab);
    let v = cross(ac, normal);
    let center = std::array::from_fn(|i| a[i] + (u[i] * dot(ac, ac) + v[i] * dot(ab, ab)) / scale);
    let radius = length(sub(a, center));
    let mut sweep = 0.;
    for i in 0..order.len() {
        let arm = sub(order[i], center);
        let next = sub(order[(i + 1) % order.len()], center);
        if (length(arm) - radius).abs() > radius * 5e-4 {
            return None;
        }
        let turn = dot(cross(arm, next), axis).atan2(dot(arm, next));
        if turn.abs() > std::f64::consts::FRAC_PI_4 || (sweep * turn) < 0. {
            return None;
        }
        sweep += turn;
    }
    ((sweep.abs() - std::f64::consts::TAU).abs() < 0.001).then_some(2. * radius)
}
