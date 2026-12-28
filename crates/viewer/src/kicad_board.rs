//! A KiCad board: its parts, copper, holes and outline, in millimetres with y down, as KiCad has them.
use super::{
    art::{self, arc, bezier, facts, figure, place, Flat, Ink, Mark, Sheet, Thing, Words},
    scene::Scene,
    sexpr::{child, has, lists, number, tag, value, Term},
};
use std::collections::BTreeMap;

type List<'a> = [Term<'a>];

fn xy(list: &List, key: &str) -> Option<Flat> {
    let found = child(list, key)?;
    Some([number(found, 1)? as f32, number(found, 2)? as f32])
}
fn at(list: &List) -> Option<(Flat, f32)> {
    let found = child(list, "at")?;
    let angle = number(found, 3).unwrap_or(0.);
    Some((
        [number(found, 1)? as f32, number(found, 2)? as f32],
        angle as f32,
    ))
}
fn points(list: &List) -> Vec<Flat> {
    let Some(found) = child(list, "pts") else {
        return Vec::new();
    };
    let mut points = Vec::new();
    for entry in lists(found) {
        match tag(entry) {
            "xy" => points.extend(
                number(entry, 1)
                    .zip(number(entry, 2))
                    .map(|(x, y)| [x as f32, y as f32]),
            ),
            "arc" => points.extend(three(entry).map(arc).unwrap_or_default()),
            _ => {}
        }
    }
    points
}
fn three(list: &List) -> Option<[Flat; 3]> {
    Some([xy(list, "start")?, xy(list, "mid")?, xy(list, "end")?])
}
fn id_of<'a>(list: &'a List) -> &'a str {
    value(list, "uuid")
        .or_else(|| value(list, "tstamp"))
        .unwrap_or("")
}
/// KiCad turns against the clock, and y goes down.
fn turn([x, y]: Flat, degrees: f32, around: Flat) -> Flat {
    let (s, c) = degrees.to_radians().sin_cos();
    [around[0] + x * c + y * s, around[1] - x * s + y * c]
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Front,
    Back,
    Through,
    Inside,
}
fn copper(layer: &str) -> Option<Side> {
    match layer {
        "F.Cu" => Some(Side::Front),
        "B.Cu" => Some(Side::Back),
        "*.Cu" | "F&B.Cu" => Some(Side::Through),
        _ if layer.ends_with(".Cu") => Some(Side::Inside),
        _ => None,
    }
}
fn layers<'a>(list: &'a List) -> Vec<&'a str> {
    let found = child(list, "layers").or_else(|| child(list, "layer"));
    found.map_or(Vec::new(), |found| {
        found.iter().skip(1).filter_map(Term::atom).collect()
    })
}

struct Board<'a> {
    /// Older files name a net by its number.
    nets: BTreeMap<&'a str, &'a str>,
    sheet: Sheet,
    edges: Vec<Vec<Flat>>,
    width: f32,
    /// Things that are in the file and not in the picture.
    left_out: usize,
}

impl<'a> Board<'a> {
    fn net(&self, list: &'a List) -> String {
        let Some(found) = child(list, "net") else {
            return String::new();
        };
        let (first, second) = (
            found.get(1).and_then(Term::atom),
            found.get(2).and_then(Term::atom),
        );
        let name = second
            .or_else(|| self.nets.get(first?).copied())
            .or(first)
            .unwrap_or("");
        name.trim_start_matches('/').to_owned()
    }

    /// The lines of a graphic item: `gr_line`, `fp_arc` and so on. The flag says that they come back to the start.
    fn graphic(list: &List) -> Option<(Vec<Flat>, bool)> {
        let kind = tag(list).split_once('_')?.1;
        Some(match kind {
            "line" => (vec![xy(list, "start")?, xy(list, "end")?], false),
            "rect" => {
                let ([left, top], [right, bottom]) = (xy(list, "start")?, xy(list, "end")?);
                (
                    vec![[left, top], [right, top], [right, bottom], [left, bottom]],
                    true,
                )
            }
            "circle" => {
                let (center, end) = (xy(list, "center")?, xy(list, "end")?);
                (
                    art::ring(center, (end[0] - center[0]).hypot(end[1] - center[1])),
                    true,
                )
            }
            "arc" => (arc(three(list)?), false),
            "poly" => (points(list), true),
            "curve" => {
                let p = points(list);
                (
                    bezier([*p.first()?, *p.get(1)?, *p.get(2)?, *p.get(3)?]),
                    false,
                )
            }
            _ => return None,
        })
    }
    fn stroke(list: &List) -> f32 {
        let found = child(list, "stroke")
            .and_then(|s| child(s, "width"))
            .or_else(|| child(list, "width"));
        found.and_then(|w| number(w, 1)).unwrap_or(0.) as f32
    }

    fn footprint(&mut self, list: &'a List) {
        let Some((origin, angle)) = at(list) else {
            self.left_out += 1;
            return;
        };
        let back = value(list, "layer") == Some("B.Cu");
        let mut named = BTreeMap::new();
        for entry in lists(list) {
            // Before KiCad 8 the reference was a text.
            let key = if tag(entry) == "property" || tag(entry) == "fp_text" {
                entry.get(1).and_then(Term::atom)
            } else {
                None
            };
            if let (Some(key), Some(text)) = (key, entry.get(2).and_then(Term::atom)) {
                named.entry(key.to_lowercase()).or_insert((text, entry));
            }
        }
        let text = |key: &str| named.get(key).map_or("", |(text, _)| *text);
        let library = list.get(1).and_then(Term::atom).unwrap_or("");
        let (mut marks, mut words) = (Vec::new(), Vec::new());
        let mut nets = Vec::new();
        for entry in lists(list) {
            match tag(entry) {
                "pad" => {
                    if self.pad(entry, origin, angle, &mut marks) {
                        let name = entry.get(1).and_then(Term::atom).unwrap_or("");
                        if !name.is_empty() {
                            nets.push((name, or_none(&self.net(entry)).to_owned()));
                        }
                    }
                }
                kind if kind.starts_with("fp_") => {
                    let layer = value(entry, "layer").unwrap_or("");
                    let ink = match layer {
                        "F.SilkS" => Ink::FrontSilk,
                        "B.SilkS" => Ink::BackSilk,
                        "Edge.Cuts" => Ink::Edge,
                        _ => continue,
                    };
                    let Some((lines, closed)) = Self::graphic(entry) else {
                        continue;
                    };
                    let lines: Vec<Flat> =
                        lines.into_iter().map(|p| turn(p, angle, origin)).collect();
                    if ink == Ink::Edge {
                        self.edges.push(close(lines, closed));
                        continue;
                    }
                    let width = Self::stroke(entry);
                    marks.push(if closed {
                        Mark::outline(ink, lines, width)
                    } else {
                        Mark::line(ink, lines, width)
                    });
                }
                _ => {}
            }
        }
        if let Some((reference, entry)) = named.get("reference").filter(|(_, entry)| {
            !has(entry, "hide") && !child(entry, "effects").is_some_and(|e| has(e, "hide"))
        }) {
            if let Some((offset, _)) = at(entry) {
                words.push(Words {
                    ink: if back { Ink::BackSilk } else { Ink::FrontSilk },
                    text: (*reference).to_owned(),
                    at: turn(offset, angle, origin),
                    size: size(entry).unwrap_or(1.),
                    upright: false,
                    anchor: [0.5, 0.5],
                });
            }
        }
        let mut properties = facts([
            ("Value", text("value").to_owned()),
            ("Position", place(origin)),
            ("Rotation", format!("{}°", figure(f64::from(angle)))),
            ("Side", if back { "Back" } else { "Front" }.into()),
            (
                "Footprint",
                library.rsplit(':').next().unwrap_or(library).to_owned(),
            ),
        ]);
        // Pads count 1, 2, 10 and not 1, 10, 2.
        nets.sort_by_key(|(pad, _)| (pad.parse().unwrap_or(usize::MAX), *pad));
        properties.extend(
            nets.into_iter()
                .map(|(pad, net)| (format!("Net of pad {pad}"), net)),
        );
        let reference = text("reference");
        self.sheet.add(Thing {
            id: format!(
                "1/{}",
                if id_of(list).is_empty() {
                    reference
                } else {
                    id_of(list)
                }
            ),
            label: if reference.is_empty() {
                library.to_owned()
            } else {
                reference.to_owned()
            },
            properties,
            marks,
            words,
            layout: false,
        });
    }

    /// Adds the shape of a pad. Returns whether it is in the picture.
    fn pad(&mut self, list: &'a List, origin: Flat, angle: f32, marks: &mut Vec<Mark>) -> bool {
        let sides: Vec<Side> = layers(list).into_iter().filter_map(copper).collect();
        let hole = child(list, "drill");
        let through = sides.contains(&Side::Through)
            || sides.contains(&Side::Front) && sides.contains(&Side::Back);
        let ink = if through || sides.is_empty() {
            Ink::Pad
        } else if sides.contains(&Side::Back) {
            Ink::BackPad
        } else {
            Ink::FrontPad
        };
        let (Some((offset, own)), Some([w, h])) = (at(list), xy(list, "size")) else {
            self.left_out += 1;
            return false;
        };
        let center = turn(offset, angle, origin);
        let shift = hole.and_then(|d| xy(d, "offset")).unwrap_or([0., 0.]);
        let corner = match list.get(3).and_then(Term::atom).unwrap_or("rect") {
            "circle" | "oval" => w.min(h) / 2.,
            "roundrect" => {
                value(list, "roundrect_rratio")
                    .and_then(|r| r.parse::<f32>().ok())
                    .unwrap_or(0.25)
                    .clamp(0., 0.5)
                    * w.min(h)
            }
            _ => 0.,
        };
        if !sides.is_empty() && w > 0. && h > 0. {
            let shape = rounded(w, h, corner)
                .into_iter()
                .map(|[x, y]| turn([x + shift[0], y + shift[1]], own, center))
                .collect();
            marks.push(Mark::area(ink, shape));
        }
        for entry in child(list, "primitives").into_iter().flat_map(lists) {
            if let Some((lines, closed)) = Self::graphic(entry) {
                let lines: Vec<Flat> = lines.into_iter().map(|p| turn(p, own, center)).collect();
                marks.push(if closed {
                    Mark::area(ink, lines)
                } else {
                    Mark::line(ink, lines, Self::stroke(entry))
                });
            }
        }
        if let Some(hole) = hole {
            let oval = hole.get(1).and_then(Term::atom) == Some("oval");
            let first = number(hole, 1 + usize::from(oval)).unwrap_or(0.) as f32;
            let second = if oval {
                number(hole, 3).map_or(first, |n| n as f32)
            } else {
                first
            };
            if first > 0. {
                let shape = rounded(first, second, first.min(second) / 2.)
                    .into_iter()
                    .map(|p| turn(p, own, center))
                    .collect();
                marks.push(Mark::area(Ink::Hole, shape));
            }
        }
        true
    }

    fn track(&mut self, list: &'a List) {
        let layer = value(list, "layer").unwrap_or("");
        let ink = match copper(layer) {
            Some(Side::Front) => Ink::FrontCopper,
            Some(Side::Back) => Ink::BackCopper,
            _ => {
                self.left_out += 1;
                return;
            }
        };
        let line = if tag(list) == "arc" {
            three(list).map(arc)
        } else {
            xy(list, "start")
                .zip(xy(list, "end"))
                .map(|(a, b)| vec![a, b])
        };
        let (Some(line), Some(width)) = (line, child(list, "width").and_then(|w| number(w, 1)))
        else {
            self.left_out += 1;
            return;
        };
        let net = self.net(list);
        self.sheet.add(Thing {
            id: format!("2/{}", id_of(list)),
            label: format!("Track {}", or_none(&net)),
            properties: facts([
                ("Net", net),
                ("Width", format!("{} mm", figure(width))),
                (
                    "Side",
                    if ink == Ink::BackCopper {
                        "Back"
                    } else {
                        "Front"
                    }
                    .into(),
                ),
                ("From", place(line[0])),
                ("To", place(line[line.len() - 1])),
            ]),
            marks: vec![Mark::line(ink, line, width as f32)],
            words: Vec::new(),
            layout: false,
        });
    }

    fn via(&mut self, list: &'a List) {
        let (Some((center, _)), Some(size)) =
            (at(list), child(list, "size").and_then(|s| number(s, 1)))
        else {
            self.left_out += 1;
            return;
        };
        let drill = child(list, "drill")
            .and_then(|d| number(d, 1))
            .unwrap_or(size / 2.);
        let net = self.net(list);
        self.sheet.add(Thing {
            id: format!("3/{}", id_of(list)),
            label: format!("Via {}", or_none(&net)),
            properties: facts([
                ("Net", net),
                ("Position", place(center)),
                ("Diameter", format!("{} mm", figure(size))),
                ("Drill", format!("{} mm", figure(drill))),
            ]),
            marks: vec![
                Mark::circle(Ink::Via, center, size as f32 / 2.),
                Mark::circle(Ink::Hole, center, drill as f32 / 2.),
            ],
            words: Vec::new(),
            layout: false,
        });
    }

    fn zone(&mut self, list: &'a List) {
        let on = layers(list);
        let ink = |layer: &str| match copper(layer) {
            Some(Side::Front | Side::Through) => Some(Ink::FrontZone),
            Some(Side::Back) => Some(Ink::BackZone),
            _ => None,
        };
        let outline: Vec<Flat> = lists(list)
            .filter(|e| tag(e) == "polygon")
            .flat_map(points)
            .collect();
        let mut marks: Vec<Mark> = Vec::new();
        for filled in lists(list).filter(|e| tag(e) == "filled_polygon") {
            if let Some(ink) = ink(value(filled, "layer").unwrap_or(on.first().unwrap_or(&""))) {
                marks.push(Mark::area(ink, points(filled)));
            }
        }
        // A zone that was never filled, or one that keeps copper away.
        if marks.is_empty() {
            let Some(ink) = on.iter().find_map(|l| ink(l)) else {
                self.left_out += 1;
                return;
            };
            let line = if ink == Ink::BackZone {
                Ink::BackCopper
            } else {
                Ink::FrontCopper
            };
            marks.push(Mark::outline(line, outline.clone(), 0.));
        }
        let name = value(list, "net_name")
            .map(str::to_owned)
            .unwrap_or_else(|| self.net(list));
        let name = name.trim_start_matches('/').to_owned();
        let area = outline
            .iter()
            .zip(outline.iter().cycle().skip(1))
            .map(|(a, b)| f64::from(a[0] * b[1] - b[0] * a[1]))
            .sum::<f64>()
            .abs()
            / 2.;
        let sum = outline
            .iter()
            .fold([0_f32; 2], |s, p| [s[0] + p[0], s[1] + p[1]]);
        let count = outline.len().max(1) as f32;
        self.sheet.add(Thing {
            id: format!("4/{}", id_of(list)),
            label: format!("Zone {}", or_none(&name)),
            properties: facts([
                ("Net", name),
                ("Layers", on.join(", ")),
                (
                    "Outline",
                    format!(
                        "{} corners, {} mm²",
                        outline.len(),
                        figure((area * 100.).round() / 100.)
                    ),
                ),
                ("Center", place([sum[0] / count, sum[1] / count])),
                (
                    "Clearance",
                    child(list, "connect_pads")
                        .and_then(|c| value(c, "clearance"))
                        .map_or(String::new(), |c| format!("{c} mm")),
                ),
            ]),
            marks,
            words: Vec::new(),
            layout: false,
        });
    }

    fn drawn(&mut self, list: &'a List) {
        let ink = match value(list, "layer") {
            Some("Edge.Cuts") => Ink::Edge,
            Some("F.SilkS") => Ink::FrontSilk,
            Some("B.SilkS") => Ink::BackSilk,
            _ => return,
        };
        let mut thing = Thing {
            id: format!("5/{}", id_of(list)),
            label: "Print".into(),
            properties: Vec::new(),
            marks: Vec::new(),
            words: Vec::new(),
            layout: true,
        };
        if tag(list) == "gr_text" {
            let (Some(text), Some((center, angle))) = (list.get(1).and_then(Term::atom), at(list))
            else {
                return;
            };
            thing.label = "Printed text".into();
            thing.properties = facts([
                ("Text", text.replace('\n', " ").trim().to_owned()),
                ("Position", place(center)),
            ]);
            thing.words = vec![Words {
                ink,
                text: text.trim_end().to_owned(),
                at: center,
                size: size(list).unwrap_or(1.),
                upright: angle.rem_euclid(180.) == 90.,
                anchor: anchor(list),
            }];
            self.sheet.add(thing);
            return;
        }
        let Some((lines, closed)) = Self::graphic(list) else {
            return;
        };
        if ink == Ink::Edge {
            self.edges.push(close(lines, closed));
            self.width = self.width.max(Self::stroke(list));
            return;
        }
        let first = lines.first().copied().unwrap_or_default();
        let last = lines.last().copied().unwrap_or_default();
        thing.properties = facts([("From", place(first)), ("To", place(last))]);
        thing.marks = vec![if closed {
            Mark::outline(ink, lines, Self::stroke(list))
        } else {
            Mark::line(ink, lines, Self::stroke(list))
        }];
        self.sheet.add(thing);
    }

    /// The outline of the board is one thing, whatever lines it is made of.
    fn outline(&mut self, root: &'a List) {
        if self.edges.is_empty() {
            return;
        }
        let (mut low, mut high) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
        let mut long = 0.;
        for line in &self.edges {
            for p in line {
                low = [low[0].min(p[0]), low[1].min(p[1])];
                high = [high[0].max(p[0]), high[1].max(p[1])];
            }
            long += line
                .windows(2)
                .map(|w| f64::from((w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1])))
                .sum::<f64>();
        }
        let mut marks: Vec<Mark> = self
            .edges
            .iter()
            .map(|line| Mark::line(Ink::Edge, line.clone(), self.width.max(0.1)))
            .collect();
        if let Some(around) = around(&self.edges) {
            marks.insert(0, Mark::area(Ink::Board, around));
        }
        let of = |list: Option<&'a List>| {
            list.map_or(0, |l| {
                lists(l)
                    .filter(|e| {
                        e.get(1)
                            .and_then(Term::atom)
                            .is_some_and(|n| n.ends_with(".Cu"))
                    })
                    .count()
            })
        };
        let thickness = child(root, "general").and_then(|g| value(g, "thickness"));
        self.sheet.add(Thing {
            id: "0/outline".into(),
            label: "Board".into(),
            properties: facts([
                (
                    "Size",
                    format!(
                        "{} × {} mm",
                        figure(f64::from(high[0] - low[0])),
                        figure(f64::from(high[1] - low[1]))
                    ),
                ),
                (
                    "Outline",
                    format!("{} mm around", figure((long * 1000.).round() / 1000.)),
                ),
                ("Copper layers", of(child(root, "layers")).to_string()),
                (
                    "Thickness",
                    thickness.map_or(String::new(), |t| format!("{t} mm")),
                ),
            ]),
            marks,
            words: Vec::new(),
            layout: false,
        });
    }
}

fn or_none(net: &str) -> &str {
    if net.is_empty() {
        "without a net"
    } else {
        net
    }
}
fn size(list: &List) -> Option<f32> {
    let font = child(child(list, "effects")?, "font")?;
    number(child(font, "size")?, 1).map(|s| s as f32)
}
/// Text on the back is mirrored: what is left of it there is right of it as seen from the front.
fn anchor(list: &List) -> Flat {
    let justify = child(list, "effects")
        .and_then(|e| child(e, "justify"))
        .unwrap_or(&[]);
    let side = |low, high| {
        if has(justify, low) {
            0.
        } else if has(justify, high) {
            1.
        } else {
            0.5
        }
    };
    let (across, down) = (side("left", "right"), side("top", "bottom"));
    [
        if has(justify, "mirror") {
            1. - across
        } else {
            across
        },
        down,
    ]
}
fn close(mut line: Vec<Flat>, closed: bool) -> Vec<Flat> {
    if closed {
        line.extend(line.first().copied());
    }
    line
}

/// Rectangles, circles, ovals and rounded rectangles have the same outline with other corners.
fn rounded(w: f32, h: f32, r: f32) -> Vec<Flat> {
    let mut points = Vec::new();
    for (corner, [sx, sy]) in [[1., 1.], [-1., 1.], [-1., -1.], [1., -1.]]
        .into_iter()
        .enumerate()
    {
        if r <= 0. {
            points.push([sx * w / 2., sy * h / 2.]);
            continue;
        }
        for step in 0..=6 {
            let angle = (corner as f32 + step as f32 / 6.) * std::f32::consts::FRAC_PI_2;
            points.push([
                sx * (w / 2. - r) + r * angle.cos(),
                sy * (h / 2. - r) + r * angle.sin(),
            ]);
        }
    }
    points
}

/// The longest closed way along the edges. None when they do not close.
fn around(edges: &[Vec<Flat>]) -> Option<Vec<Flat>> {
    let near = |a: Flat, b: Flat| (a[0] - b[0]).hypot(a[1] - b[1]) < 0.02;
    if edges.len() > 2_000 {
        return None;
    }
    let mut left: Vec<Vec<Flat>> = edges.iter().filter(|e| e.len() > 1).cloned().collect();
    let mut best: Option<(f32, Vec<Flat>)> = None;
    while let Some(mut way) = left.pop() {
        while !near(way[0], way[way.len() - 1]) {
            let end = way[way.len() - 1];
            let next = left
                .iter()
                .position(|e| near(e[0], end) || near(e[e.len() - 1], end));
            let Some(next) = next else { break };
            let mut more = left.swap_remove(next);
            if !near(more[0], end) {
                more.reverse();
            }
            way.extend(more.into_iter().skip(1));
        }
        if way.len() > 2 && near(way[0], way[way.len() - 1]) {
            let area = way
                .windows(2)
                .map(|w| w[0][0] * w[1][1] - w[1][0] * w[0][1])
                .sum::<f32>()
                .abs();
            if best.as_ref().is_none_or(|(most, _)| area > *most) {
                best = Some((area, way));
            }
        }
    }
    best.map(|(_, way)| way)
}

/// The board, and how many things of it are not in the picture.
pub(super) fn read(root: &List) -> Result<(Scene, usize), String> {
    let mut board = Board {
        nets: BTreeMap::new(),
        sheet: Sheet::default(),
        edges: Vec::new(),
        width: 0.,
        left_out: 0,
    };
    for list in lists(root).filter(|l| tag(l) == "net") {
        if let (Some(number), Some(name)) = (
            list.get(1).and_then(Term::atom),
            list.get(2).and_then(Term::atom),
        ) {
            board.nets.insert(number, name);
        }
    }
    for list in lists(root) {
        if board.sheet.is_full() {
            return Err("This board has more parts than Trunk can draw. Open it in KiCad.".into());
        }
        match tag(list) {
            "footprint" | "module" => board.footprint(list),
            "segment" | "arc" => board.track(list),
            "via" => board.via(list),
            "zone" => board.zone(list),
            kind if kind.starts_with("gr_") => board.drawn(list),
            _ => {}
        }
    }
    board.outline(root);
    let left_out = board.left_out;
    Ok((board.sheet.finish(), left_out))
}
