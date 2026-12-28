//! One sheet of a KiCad schematic, drawn from the symbols that the file carries with it.
use super::{
    art::{arc, bezier, facts, figure, place, ring, Flat, Ink, Mark, Sheet, Thing, Words},
    scene::Scene,
    sexpr::{child, has, lists, number, tag, value, Term},
};
use std::collections::BTreeMap;

type List<'a> = [Term<'a>];

/// KiCad draws a line of width 0 as wide as this, in millimetres.
const THIN: f32 = 0.1524;

fn xy(list: &List, key: &str) -> Option<Flat> {
    pair(child(list, key)?)
}
fn pair(list: &List) -> Option<Flat> {
    Some([number(list, 1)? as f32, number(list, 2)? as f32])
}
fn at(list: &List) -> Option<(Flat, i32)> {
    let found = child(list, "at")?;
    let angle = number(found, 3).unwrap_or(0.).round() as i32;
    Some((pair(found)?, angle.rem_euclid(360)))
}
fn points(list: &List) -> Vec<Flat> {
    child(list, "pts")
        .into_iter()
        .flat_map(lists)
        .filter(|e| tag(e) == "xy")
        .filter_map(pair)
        .collect()
}
fn width(list: &List) -> f32 {
    let found = child(list, "stroke")
        .and_then(|s| child(s, "width"))
        .and_then(|w| number(w, 1))
        .unwrap_or(0.) as f32;
    if found > 0. {
        found
    } else {
        THIN
    }
}
fn id_of<'a>(list: &'a List) -> &'a str {
    value(list, "uuid").unwrap_or("")
}

/// How a symbol lies on the sheet: turned first, then mirrored. Its own drawing has y up, the sheet has it down.
#[derive(Clone, Copy)]
struct Pose {
    at: Flat,
    angle: i32,
    mirror_x: bool,
    mirror_y: bool,
}
impl Pose {
    fn put(self, [x, y]: Flat) -> Flat {
        let (x, y) = (x, -y);
        let (x, y) = match self.angle {
            90 => (y, -x),
            180 => (-x, -y),
            270 => (-y, x),
            _ => (x, y),
        };
        let x = if self.mirror_y { -x } else { x };
        let y = if self.mirror_x { -y } else { y };
        [self.at[0] + x, self.at[1] + y]
    }
    fn is_turned(self) -> bool {
        self.angle % 180 == 90
    }
    /// Which way something points on the sheet that points this way in the symbol.
    fn way(self, direction: Flat) -> Flat {
        let end = self.put(direction);
        [end[0] - self.at[0], end[1] - self.at[1]]
    }
}

/// Whether words run up, and which part of them is at their place. `along` is where they run to on the sheet and `above`
/// where the tops of their letters point. KiCad never writes from right to left or down: such words run the other way
/// from the same place.
fn lay(anchor: Flat, along: Flat, above: Flat) -> (bool, Flat) {
    let upright = along[1].abs() > along[0].abs();
    let (backwards, flipped) = if upright {
        (along[1] > 0., above[0] > 0.)
    } else {
        (along[0] < 0., above[1] > 0.)
    };
    let start = if backwards { 1. - anchor[0] } else { anchor[0] };
    let top = if flipped { 1. - anchor[1] } else { anchor[1] };
    (
        upright,
        if upright {
            [top, 1. - start]
        } else {
            [start, top]
        },
    )
}

/// The lines of one drawing instruction, and whether they come back to the start.
fn graphic(list: &List, prefix: &str) -> Option<(Vec<Flat>, bool)> {
    Some(match tag(list).strip_prefix(prefix)? {
        "polyline" => {
            let line = points(list);
            let closed = line.len() > 3 && line.first() == line.last();
            (line, closed)
        }
        "rectangle" => {
            let ([left, top], [right, bottom]) = (xy(list, "start")?, xy(list, "end")?);
            (
                vec![[left, top], [right, top], [right, bottom], [left, bottom]],
                true,
            )
        }
        "circle" => (
            ring(
                xy(list, "center")?,
                child(list, "radius").and_then(|r| number(r, 1))? as f32,
            ),
            true,
        ),
        "arc" => (
            arc([xy(list, "start")?, xy(list, "mid")?, xy(list, "end")?]),
            false,
        ),
        "bezier" => {
            let p = points(list);
            (
                bezier([*p.first()?, *p.get(1)?, *p.get(2)?, *p.get(3)?]),
                false,
            )
        }
        _ => return None,
    })
}

/// KiCad marks up its texts: `~{RST}` has a line above, `{slash}` is a sign that a name cannot have.
fn readable(text: &str) -> String {
    let mut plain = text
        .replace("{slash}", "/")
        .replace("{space}", " ")
        .replace("\\n", " ")
        .replace('\n', " ");
    for mark in ["~{", "_{", "^{"] {
        while let Some(start) = plain.find(mark) {
            let end = plain[start..].find('}').map(|end| start + end);
            if let Some(end) = end {
                plain.remove(end);
            }
            plain.replace_range(start..start + mark.len(), "");
        }
    }
    plain
}

struct Text {
    size: f32,
    /// 0 is the left, 1 the right, and the same from the top.
    anchor: Flat,
    hidden: bool,
}
fn look(list: &List) -> Text {
    let effects = child(list, "effects");
    let size = effects
        .and_then(|e| child(child(e, "font")?, "size"))
        .and_then(|s| number(s, 1))
        .unwrap_or(1.27);
    let mut anchor = [0.5, 0.5];
    for word in effects
        .and_then(|e| child(e, "justify"))
        .unwrap_or(&[])
        .iter()
        .filter_map(Term::atom)
    {
        match word {
            "left" => anchor[0] = 0.,
            "right" => anchor[0] = 1.,
            "top" => anchor[1] = 0.,
            "bottom" => anchor[1] = 1.,
            _ => {}
        }
    }
    Text {
        size: size as f32,
        anchor,
        hidden: has(list, "hide") || effects.is_some_and(|e| has(e, "hide")),
    }
}

struct Drawing<'a> {
    library: BTreeMap<&'a str, &'a List<'a>>,
    sheet: Sheet,
}

impl<'a> Drawing<'a> {
    fn symbol(&mut self, list: &'a List<'a>) {
        let Some((origin, angle)) = at(list) else {
            return;
        };
        let mirror = value(list, "mirror").unwrap_or("");
        let pose = Pose {
            at: origin,
            angle,
            mirror_x: mirror == "x",
            mirror_y: mirror == "y",
        };
        let library = value(list, "lib_id").unwrap_or("");
        let drawn = value(list, "lib_name")
            .and_then(|name| self.library.get(name))
            .or_else(|| self.library.get(library));
        let unit = value(list, "unit").unwrap_or("1");
        let style = value(list, "body_style")
            .or_else(|| value(list, "convert"))
            .unwrap_or("1");
        let (mut marks, mut words) = (Vec::new(), Vec::new());
        if let Some(drawn) = drawn {
            let names = child(drawn, "pin_names");
            let hide_names = names.is_some_and(|n| has(n, "hide"));
            let hide_numbers = child(drawn, "pin_numbers").is_some_and(|n| has(n, "hide"));
            let offset = names
                .and_then(|n| child(n, "offset"))
                .and_then(|o| number(o, 1))
                .unwrap_or(0.508) as f32;
            for part in lists(drawn).filter(|p| tag(p) == "symbol") {
                // `Name_2_1` is the second unit in the first style. Zero belongs to all.
                let name = part.get(1).and_then(Term::atom).unwrap_or("");
                let mut tail = name.rsplitn(3, '_');
                let (its_style, its_unit) =
                    (tail.next().unwrap_or("0"), tail.next().unwrap_or("0"));
                if its_unit != "0" && its_unit != unit || its_style != "0" && its_style != style {
                    continue;
                }
                for entry in lists(part) {
                    if tag(entry) == "pin" {
                        pin(
                            entry,
                            pose,
                            offset,
                            hide_names,
                            hide_numbers,
                            &mut marks,
                            &mut words,
                        );
                    } else {
                        body(entry, pose, &mut marks, &mut words);
                    }
                }
            }
        }
        if marks.is_empty() {
            // The symbol itself is missing from the file.
            marks.push(Mark::outline(
                Ink::Symbol,
                [[-2.54, -2.54], [2.54, -2.54], [2.54, 2.54], [-2.54, 2.54]]
                    .map(|p| pose.put(p))
                    .to_vec(),
                THIN,
            ));
        }
        if has(list, "dnp") {
            for (a, b) in [([-3.8, -3.8], [3.8, 3.8]), ([-3.8, 3.8], [3.8, -3.8])] {
                marks.push(Mark::line(Ink::Symbol, vec![pose.put(a), pose.put(b)], 0.3));
            }
        }
        let mut properties = facts([
            ("Place on the sheet", place(origin)),
            ("Rotation", format!("{angle}°")),
            (
                "Mirrored",
                match mirror {
                    "x" => "top to bottom",
                    "y" => "left to right",
                    _ => "no",
                }
                .into(),
            ),
            (
                "Symbol",
                library.rsplit(':').next().unwrap_or(library).to_owned(),
            ),
            (
                "Placed on the board",
                if has(list, "dnp") { "no" } else { "yes" }.into(),
            ),
        ]);
        let (mut reference, mut shown) = ("", "");
        for field in lists(list).filter(|p| tag(p) == "property") {
            let (Some(name), Some(text)) = (
                field.get(1).and_then(Term::atom),
                field.get(2).and_then(Term::atom),
            ) else {
                continue;
            };
            match name {
                "Reference" => reference = text,
                "Value" => shown = text,
                _ => {}
            }
            if !text.is_empty() && !(name == "Reference" && text.starts_with('#')) {
                properties.push((name.to_owned(), readable(text)));
            }
            let look = look(field);
            if look.hidden || text.is_empty() || text == "~" {
                continue;
            }
            if let Some((spot, turned)) = at(field) {
                let (along, above) = if turned % 180 == 90 {
                    ([0., 1.], [-1., 0.])
                } else {
                    ([1., 0.], [0., 1.])
                };
                let (upright, anchor) = lay(look.anchor, pose.way(along), pose.way(above));
                words.push(Words {
                    ink: Ink::Field,
                    text: readable(text),
                    at: spot,
                    size: look.size,
                    upright,
                    anchor,
                });
            }
        }
        // Symbols for supplies and grounds count themselves with a reference nobody sees.
        let power = reference.starts_with('#') || reference.is_empty();
        self.sheet.add(Thing {
            id: format!("{}/{}", if power { 2 } else { 1 }, id_of(list)),
            label: if power {
                readable(shown)
            } else {
                reference.to_owned()
            },
            properties,
            marks,
            words,
            layout: false,
        });
    }

    fn wire(&mut self, list: &List, ink: Ink, label: &str) {
        let line = points(list);
        if line.len() < 2 {
            return;
        }
        let ends = facts([
            ("From", place(line[0])),
            ("To", place(line[line.len() - 1])),
        ]);
        let thick = if ink == Ink::Bus { 0.45 } else { 0.2 };
        self.sheet.add(Thing {
            id: format!("5/{}", id_of(list)),
            label: label.into(),
            properties: ends,
            marks: vec![Mark::line(ink, line, thick)],
            words: Vec::new(),
            layout: true,
        });
    }

    fn label(&mut self, list: &List) {
        let (Some(text), Some((spot, angle))) = (list.get(1).and_then(Term::atom), at(list)) else {
            return;
        };
        let kind = tag(list);
        let (look, text) = (look(list), readable(text));
        let long = text.chars().count() as f32 * look.size * 0.72;
        let (dx, dy) = match angle {
            90 => (0., -1.),
            180 => (-1., 0.),
            270 => (0., 1.),
            _ => (1., 0.),
        };
        let upright = angle % 180 == 90;
        let mut marks = Vec::new();
        let mut from = spot;
        if kind != "label" {
            // A flag around the name: it goes to other sheets.
            let (half, tip) = (look.size * 0.85, look.size * 0.8);
            let along = |far: f32, side: f32| {
                [
                    spot[0] + dx * far - dy * side,
                    spot[1] + dy * far + dx * side,
                ]
            };
            let end = long + tip * 2.;
            marks.push(Mark::outline(
                Ink::Bus,
                vec![
                    along(0., 0.),
                    along(tip, -half),
                    along(end, -half),
                    along(end, half),
                    along(tip, half),
                ],
                THIN,
            ));
            from = along(tip * 1.3, 0.);
        }
        let first = matches!(angle, 0 | 90);
        let side = if kind == "label" { 1. } else { 0.5 };
        let anchor = if upright {
            [side, if first { 1. } else { 0. }]
        } else {
            [if first { 0. } else { 1. }, side]
        };
        self.sheet.add(Thing {
            id: format!("3/{}", id_of(list)),
            label: format!("Label {text}"),
            properties: facts([
                ("Name", text.clone()),
                ("Place on the sheet", place(spot)),
                ("Rotation", format!("{angle}°")),
            ]),
            marks,
            words: vec![Words {
                ink: if kind == "label" {
                    Ink::Label
                } else {
                    Ink::Bus
                },
                text,
                at: from,
                size: look.size,
                upright,
                anchor,
            }],
            layout: false,
        });
    }

    fn subsheet(&mut self, list: &List) {
        let (Some((corner, _)), Some([w, h])) = (at(list), xy(list, "size")) else {
            return;
        };
        let outline = vec![
            corner,
            [corner[0] + w, corner[1]],
            [corner[0] + w, corner[1] + h],
            [corner[0], corner[1] + h],
        ];
        let (mut words, mut properties) = (
            Vec::new(),
            facts([
                ("Place on the sheet", place(corner)),
                (
                    "Size",
                    format!("{} × {} mm", figure(f64::from(w)), figure(f64::from(h))),
                ),
            ]),
        );
        let mut name = String::new();
        for field in lists(list).filter(|p| tag(p) == "property") {
            let (Some(key), Some(text)) = (
                field.get(1).and_then(Term::atom),
                field.get(2).and_then(Term::atom),
            ) else {
                continue;
            };
            if key.starts_with("Sheet name") || key == "Sheetname" {
                name = readable(text);
            }
            properties.push((key.to_owned(), readable(text)));
            let look = look(field);
            if let Some((spot, _)) = at(field).filter(|_| !look.hidden) {
                words.push(Words {
                    ink: Ink::Bus,
                    text: readable(text),
                    at: spot,
                    size: look.size,
                    upright: false,
                    anchor: look.anchor,
                });
            }
        }
        for pin in lists(list).filter(|p| tag(p) == "pin") {
            if let (Some(text), Some((spot, angle))) = (pin.get(1).and_then(Term::atom), at(pin)) {
                properties.push((
                    format!("Connection {text}"),
                    pin.get(2).and_then(Term::atom).unwrap_or("").to_owned(),
                ));
                let inwards = if angle == 180 { 1. } else { -1. };
                words.push(Words {
                    ink: Ink::Bus,
                    text: readable(text),
                    at: [spot[0] + inwards, spot[1]],
                    size: look(pin).size,
                    upright: angle % 180 == 90,
                    anchor: [if angle == 180 { 0. } else { 1. }, 0.5],
                });
            }
        }
        self.sheet.add(Thing {
            id: format!("0/{}", id_of(list)),
            label: format!("Sheet {name}"),
            properties,
            marks: vec![
                Mark::area(Ink::Body, outline.clone()),
                Mark::outline(Ink::Bus, outline, 0.2),
            ],
            words,
            layout: false,
        });
    }

    fn note(&mut self, list: &List) {
        let kind = tag(list);
        let mut thing = Thing {
            id: format!("6/{}", id_of(list)),
            label: "Note".into(),
            properties: Vec::new(),
            marks: Vec::new(),
            words: Vec::new(),
            layout: true,
        };
        if matches!(kind, "text" | "text_box") {
            let (Some(text), Some((spot, angle))) = (list.get(1).and_then(Term::atom), at(list))
            else {
                return;
            };
            let look = look(list);
            thing.properties = facts([("Text", readable(text))]);
            // Several lines are several words, one below the other.
            let lines: Vec<&str> = text
                .split("\\n")
                .flat_map(|part| part.split('\n'))
                .collect();
            let below =
                |n: usize| (n as f32 - (lines.len() - 1) as f32 * look.anchor[1]) * look.size * 1.6;
            let (upright, anchor) = if angle % 180 == 90 {
                lay(look.anchor, [0., -1.], [-1., 0.])
            } else {
                (false, look.anchor)
            };
            thing.words = lines
                .iter()
                .enumerate()
                .map(|(n, line)| Words {
                    ink: Ink::Note,
                    text: readable(line),
                    at: if upright {
                        [spot[0] + below(n), spot[1]]
                    } else {
                        [spot[0], spot[1] + below(n)]
                    },
                    size: look.size,
                    upright,
                    anchor,
                })
                .collect();
        } else if let Some((line, closed)) = graphic(list, "") {
            thing.properties = facts([
                ("From", place(line[0])),
                ("To", place(line[line.len() - 1])),
            ]);
            thing.marks = vec![if closed {
                Mark::outline(Ink::Note, line, width(list))
            } else {
                Mark::line(Ink::Note, line, width(list))
            }];
        } else {
            return;
        }
        self.sheet.add(thing);
    }

    fn spot(&mut self, list: &List) {
        let Some((center, _)) = at(list) else { return };
        let (label, marks) = match tag(list) {
            "junction" => {
                let across = child(list, "diameter")
                    .and_then(|d| number(d, 1))
                    .filter(|d| *d > 0.)
                    .unwrap_or(0.9) as f32;
                (
                    "Junction",
                    vec![Mark::circle(Ink::Wire, center, across / 2.)],
                )
            }
            "no_connect" => {
                let line = |a: f32| {
                    Mark::line(
                        Ink::Bus,
                        vec![
                            [center[0] - 0.64, center[1] - a],
                            [center[0] + 0.64, center[1] + a],
                        ],
                        THIN,
                    )
                };
                ("Not connected", vec![line(0.64), line(-0.64)])
            }
            _ => {
                let [w, h] = xy(list, "size").unwrap_or([2.54, 2.54]);
                (
                    "Bus entry",
                    vec![Mark::line(
                        Ink::Wire,
                        vec![center, [center[0] + w, center[1] + h]],
                        0.2,
                    )],
                )
            }
        };
        self.sheet.add(Thing {
            id: format!("5/{}", id_of(list)),
            label: label.into(),
            properties: facts([("Place on the sheet", place(center))]),
            marks,
            words: Vec::new(),
            layout: true,
        });
    }
}

/// One drawing instruction of a symbol.
fn body(list: &List, pose: Pose, marks: &mut Vec<Mark>, words: &mut Vec<Words>) {
    if tag(list) == "text" {
        if let (Some(text), Some((spot, angle))) = (list.get(1).and_then(Term::atom), at(list)) {
            let look = look(list);
            // Texts inside symbols count their angle in tenths of a degree.
            let turned =
                angle % 180 == 90 || number(child(list, "at").unwrap_or(&[]), 3) == Some(900.);
            words.push(Words {
                ink: Ink::Symbol,
                text: readable(text),
                at: pose.put(spot),
                size: look.size,
                upright: turned != pose.is_turned(),
                anchor: look.anchor,
            });
        }
        return;
    }
    let Some((line, closed)) = graphic(list, "") else {
        return;
    };
    let line: Vec<Flat> = line.into_iter().map(|p| pose.put(p)).collect();
    let fill = child(list, "fill")
        .and_then(|f| value(f, "type"))
        .unwrap_or("none");
    match fill {
        "background" | "color" => marks.push(Mark::area(Ink::Body, line.clone())),
        "outline" => marks.push(Mark::area(Ink::Symbol, line.clone())),
        _ => {}
    }
    marks.push(if closed {
        Mark::outline(Ink::Symbol, line, width(list))
    } else {
        Mark::line(Ink::Symbol, line, width(list))
    });
}

fn pin(
    list: &List,
    pose: Pose,
    offset: f32,
    hide_name: bool,
    hide_number: bool,
    marks: &mut Vec<Mark>,
    words: &mut Vec<Words>,
) {
    let Some((end, angle)) = at(list) else { return };
    if has(list, "hide") {
        return;
    }
    let long = child(list, "length")
        .and_then(|l| number(l, 1))
        .unwrap_or(2.54) as f32;
    let (dx, dy) = match angle {
        90 => (0., 1.),
        180 => (-1., 0.),
        270 => (0., -1.),
        _ => (1., 0.),
    };
    let along = |far: f32| [end[0] + dx * far, end[1] + dy * far];
    if long > 0. {
        marks.push(Mark::line(
            Ink::Symbol,
            vec![pose.put(end), pose.put(along(long))],
            THIN,
        ));
    }
    if list
        .get(2)
        .and_then(Term::atom)
        .is_some_and(|shape| shape.contains("inverted"))
    {
        marks.push(Mark::outline(
            Ink::Symbol,
            ring(pose.put(along(long - 0.6)), 0.6),
            THIN,
        ));
    }
    let (from, to) = (pose.put(end), pose.put(along(1.)));
    let (right, up) = (to[0] - from[0], from[1] - to[1]);
    let upright = up.abs() > 0.5;
    let text = |key: &str| {
        let found = child(list, key)?;
        let shown = found
            .get(1)
            .and_then(Term::atom)
            .filter(|t| !t.is_empty() && *t != "~")?;
        Some((readable(shown), look(found).size))
    };
    if let Some((name, size)) = text("name").filter(|_| !hide_name) {
        let start = pose.put(along(long + offset.max(0.2)));
        let anchor = if upright {
            [0.5, if up > 0. { 1. } else { 0. }]
        } else {
            [if right > 0. { 0. } else { 1. }, 0.5]
        };
        words.push(Words {
            ink: Ink::Field,
            text: name,
            at: start,
            size,
            upright,
            anchor,
        });
    }
    if let Some((name, size)) = text("number").filter(|_| !hide_number && long > 1.) {
        let middle = pose.put(along(long / 2.));
        let (at, anchor) = if upright {
            ([middle[0] - 0.2, middle[1]], [1., 0.5])
        } else {
            ([middle[0], middle[1] - 0.2], [0.5, 1.])
        };
        words.push(Words {
            ink: Ink::Symbol,
            text: name,
            at,
            size: size * 0.85,
            upright,
            anchor,
        });
    }
}

pub(super) fn read(root: &List) -> Result<Scene, String> {
    let library = child(root, "lib_symbols")
        .into_iter()
        .flat_map(lists)
        .filter(|s| tag(s) == "symbol");
    let mut drawing = Drawing {
        library: library
            .filter_map(|s| Some((s.get(1)?.atom()?, s)))
            .collect(),
        sheet: Sheet::default(),
    };
    for list in lists(root) {
        if drawing.sheet.is_full() {
            return Err("This sheet has more parts than Trunk can draw. Open it in KiCad.".into());
        }
        match tag(list) {
            "symbol" => drawing.symbol(list),
            "wire" => drawing.wire(list, Ink::Wire, "Wire"),
            "bus" => drawing.wire(list, Ink::Bus, "Bus"),
            "label" | "global_label" | "hierarchical_label" => drawing.label(list),
            "sheet" => drawing.subsheet(list),
            "junction" | "no_connect" | "bus_entry" => drawing.spot(list),
            "text" | "text_box" | "polyline" | "rectangle" | "circle" | "arc" | "bezier" => {
                drawing.note(list)
            }
            _ => {}
        }
    }
    Ok(drawing.sheet.finish())
}
