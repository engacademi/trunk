//! Flat drawings as the program they come from shows them: strokes, filled areas and words, each with its ink.
use super::scene::{Bounds, Kind, Object, Scene, Shape};
use egui::Color32;
use std::collections::BTreeMap;

pub type Flat = [f32; 2];

/// What a mark is drawn with, the lowest first. The colors are close to those of KiCad, so people recognize them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Ink {
    Board,
    BackZone,
    BackCopper,
    BackPad,
    BackSilk,
    FrontZone,
    FrontCopper,
    FrontPad,
    Pad,
    Via,
    Hole,
    Edge,
    FrontSilk,
    Paper,
    Body,
    Symbol,
    Wire,
    Bus,
    Field,
    Label,
    Note,
}

/// Which side of a board is looked at.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sides {
    #[default]
    Both,
    Front,
    Back,
}

impl Ink {
    pub fn color(self) -> Color32 {
        match self {
            Self::Board => Color32::from_rgb(228, 238, 222),
            Self::BackZone => Color32::from_rgba_unmultiplied(77, 127, 196, 60),
            Self::BackCopper => Color32::from_rgb(77, 127, 196),
            Self::BackPad => Color32::from_rgb(58, 104, 168),
            Self::BackSilk => Color32::from_rgb(138, 146, 170),
            Self::FrontZone => Color32::from_rgba_unmultiplied(200, 62, 52, 52),
            Self::FrontCopper => Color32::from_rgb(204, 74, 62),
            Self::FrontPad => Color32::from_rgb(178, 44, 40),
            Self::Pad => Color32::from_rgb(190, 142, 38),
            Self::Via => Color32::from_rgb(126, 128, 104),
            Self::Hole => Color32::from_rgb(250, 252, 247),
            Self::Edge => Color32::from_rgb(52, 84, 62),
            Self::FrontSilk => Color32::from_rgb(92, 104, 98),
            Self::Paper => Color32::from_rgb(255, 255, 255),
            Self::Body => Color32::from_rgb(255, 250, 219),
            Self::Symbol => Color32::from_rgb(138, 38, 32),
            Self::Wire => Color32::from_rgb(20, 122, 62),
            Self::Bus => Color32::from_rgb(44, 66, 150),
            Self::Field => Color32::from_rgb(0, 92, 96),
            Self::Label => Color32::from_rgb(38, 44, 42),
            Self::Note => Color32::from_rgb(62, 76, 130),
        }
    }
    pub fn is_ground(self) -> bool {
        matches!(self, Self::Board | Self::Paper)
    }
    pub fn is_on(self, sides: Sides) -> bool {
        let back = matches!(
            self,
            Self::BackZone | Self::BackCopper | Self::BackPad | Self::BackSilk
        );
        let front = matches!(
            self,
            Self::FrontZone | Self::FrontCopper | Self::FrontPad | Self::FrontSilk
        );
        match sides {
            Sides::Both => true,
            Sides::Front => !back,
            Sides::Back => !front,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Form {
    Line,
    Loop,
    /// Filled. The numbers are corners of triangles between the points.
    Area(Vec<u32>),
}

#[derive(Clone, Debug)]
pub struct Mark {
    pub ink: Ink,
    pub form: Form,
    pub points: Vec<Flat>,
    /// In the units of the drawing. Zero is as thin as the screen can show.
    pub width: f32,
}

impl Mark {
    pub fn line(ink: Ink, points: Vec<Flat>, width: f32) -> Self {
        Self {
            ink,
            form: Form::Line,
            points,
            width,
        }
    }
    pub fn outline(ink: Ink, points: Vec<Flat>, width: f32) -> Self {
        Self {
            ink,
            form: Form::Loop,
            points,
            width,
        }
    }
    /// A filled shape of any form. One that crosses itself too much is only outlined.
    pub fn area(ink: Ink, mut points: Vec<Flat>) -> Self {
        points.dedup();
        if points.len() > 1 && points.first() == points.last() {
            points.pop();
        }
        let mut triangles = Vec::new();
        if points.len() <= AREA {
            earcut::Earcut::new().earcut(points.iter().copied(), &[], &mut triangles);
        }
        let form = if triangles.is_empty() {
            Form::Loop
        } else {
            Form::Area(triangles)
        };
        Self {
            ink,
            form,
            points,
            width: 0.,
        }
    }
    pub fn circle(ink: Ink, center: Flat, radius: f32) -> Self {
        Self::area(ink, ring(center, radius))
    }
}

/// Filling takes longer than in proportion to the corners. Copper areas have some thousands at most.
const AREA: usize = 30_000;

#[derive(Clone, Debug)]
pub struct Words {
    pub ink: Ink,
    pub text: String,
    pub at: Flat,
    /// Height of the letters in the units of the drawing.
    pub size: f32,
    /// Quarter turns against the clock: words run to the right, or up.
    pub upright: bool,
    /// Which part of the words is at `at`: 0 is the left or the top, 1 the right or the bottom.
    pub anchor: Flat,
}

#[derive(Default)]
pub struct Art {
    pub marks: Vec<Mark>,
    pub words: Vec<Words>,
    /// The marks from the lowest to the highest.
    pub order: Vec<u32>,
}

/// Collects the things of a drawing.
#[derive(Default)]
pub(super) struct Sheet {
    objects: BTreeMap<String, Object>,
    art: Art,
}

pub(super) struct Thing {
    /// Stays the same as long as it is the same thing. Things sort by it, the most important kind first.
    pub id: String,
    pub label: String,
    pub properties: Vec<(String, String)>,
    pub marks: Vec<Mark>,
    pub words: Vec<Words>,
    /// It says nothing about how the design works.
    pub layout: bool,
}

pub(super) fn facts<const N: usize>(list: [(&str, String); N]) -> Vec<(String, String)> {
    list.into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
}

/// More things than this cannot be told apart on a screen, and take too long to compare while somebody waits.
pub(super) const THINGS: usize = 60_000;

impl Sheet {
    pub fn is_full(&self) -> bool {
        self.objects.len() >= THINGS
    }
    pub fn add(&mut self, thing: Thing) {
        let mut bounds = Bounds::default();
        for mark in &thing.marks {
            for [x, y] in &mark.points {
                let half = mark.width / 2.;
                bounds.include([x - half, y - half, 0.]);
                bounds.include([x + half, y + half, 0.]);
            }
        }
        for words in &thing.words {
            let long = words.text.chars().count() as f32 * words.size * 0.75;
            let size = if words.upright {
                [words.size * 1.3, long]
            } else {
                [long, words.size * 1.3]
            };
            let from = [
                words.at[0] - size[0] * words.anchor[0],
                words.at[1] - size[1] * words.anchor[1],
            ];
            bounds.include([from[0], from[1], 0.]);
            bounds.include([from[0] + size[0], from[1] + size[1], 0.]);
        }
        if !bounds.min[0].is_finite() {
            bounds.include([0.; 3]);
        }
        let first = (self.art.marks.len() as u32, self.art.words.len() as u32);
        self.art.marks.extend(thing.marks);
        self.art.words.extend(thing.words);
        let shape = Shape::Flat {
            bounds,
            marks: first.0..self.art.marks.len() as u32,
            words: first.1..self.art.words.len() as u32,
        };
        // Files edited by hand may give one identifier twice.
        let mut id = thing.id;
        if self.objects.contains_key(&id) {
            id = (2..)
                .map(|n| format!("{id} {n}"))
                .find(|id| !self.objects.contains_key(id))
                .expect("numbers do not end");
        }
        let properties = thing.properties.into_iter().collect();
        self.objects.insert(
            id,
            Object {
                label: thing.label,
                shape,
                properties,
                layout: thing.layout,
            },
        );
    }
    pub fn finish(mut self) -> Scene {
        let mut order: Vec<u32> = (0..self.art.marks.len() as u32).collect();
        order.sort_by_key(|&n| self.art.marks[n as usize].ink);
        self.art.order = order;
        Scene {
            kind: Kind::Circuit,
            objects: self.objects,
            art: self.art,
        }
    }
}

pub(super) fn ring(center: Flat, radius: f32) -> Vec<Flat> {
    let steps = 28;
    let turn = |n: i32| n as f32 * std::f32::consts::TAU / steps as f32;
    (0..steps)
        .map(|n| {
            [
                center[0] + radius * turn(n).cos(),
                center[1] + radius * turn(n).sin(),
            ]
        })
        .collect()
}

/// The way of an arc from its start through its middle to its end, as short lines.
pub(super) fn arc([a, b, c]: [Flat; 3]) -> Vec<Flat> {
    let [(ax, ay), (bx, by), (cx, cy)] = [a, b, c].map(|p| (f64::from(p[0]), f64::from(p[1])));
    let d = 2. * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by));
    if d.abs() < 1e-9 {
        return vec![a, b, c];
    }
    let [a2, b2, c2] = [(ax, ay), (bx, by), (cx, cy)].map(|(x, y)| x * x + y * y);
    let center = (
        (a2 * (by - cy) + b2 * (cy - ay) + c2 * (ay - by)) / d,
        (a2 * (cx - bx) + b2 * (ax - cx) + c2 * (bx - ax)) / d,
    );
    let radius = (ax - center.0).hypot(ay - center.1);
    let angle = |x: f64, y: f64| (y - center.1).atan2(x - center.0);
    let (from, middle, to) = (angle(ax, ay), angle(bx, by), angle(cx, cy));
    let turn = std::f64::consts::TAU;
    let forward = (middle - from).rem_euclid(turn) <= (to - from).rem_euclid(turn);
    let sweep = if forward {
        (to - from).rem_euclid(turn)
    } else {
        (to - from).rem_euclid(turn) - turn
    };
    let steps = (sweep.abs() / 0.14).ceil().clamp(2., 64.) as i32;
    (0..=steps)
        .map(|n| {
            let at = from + sweep * f64::from(n) / f64::from(steps);
            [
                (center.0 + radius * at.cos()) as f32,
                (center.1 + radius * at.sin()) as f32,
            ]
        })
        .collect()
}

pub(super) fn bezier(p: [Flat; 4]) -> Vec<Flat> {
    (0..=16)
        .map(|n| {
            let (t, u) = (n as f32 / 16., 1. - n as f32 / 16.);
            let k = [u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t];
            [0, 1].map(|axis| (0..4).map(|i| k[i] * p[i][axis]).sum())
        })
        .collect()
}

/// Four decimals at most, without zeros at the end.
pub(super) fn figure(value: f64) -> String {
    let text = format!("{value:.4}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" {
        "0".into()
    } else {
        text.into()
    }
}
pub(super) fn place([x, y]: Flat) -> String {
    format!("{}, {} mm", figure(f64::from(x)), figure(f64::from(y)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arcs_go_through_their_middle_whichever_way_they_turn() {
        for middle in [[0., 1.], [0., -1.]] {
            let points = arc([[-1., 0.], middle, [1., 0.]]);
            assert!(points.iter().all(|p| (p[0].hypot(p[1]) - 1.).abs() < 1e-4));
            assert!(
                points.iter().any(|p| (p[1] - middle[1]).abs() < 0.02),
                "{points:?}"
            );
            assert!(points.iter().all(|p| p[1] * middle[1] > -1e-4));
        }
        assert_eq!(
            arc([[0., 0.], [1., 0.], [2., 0.]]).len(),
            3,
            "a straight one stays a line"
        );
    }

    #[test]
    fn a_hollow_shape_is_filled_without_its_notch() {
        // The letter L.
        let mark = Mark::area(
            Ink::Pad,
            vec![
                [0., 0.],
                [4., 0.],
                [4., 1.],
                [1., 1.],
                [1., 4.],
                [0., 4.],
                [0., 0.],
            ],
        );
        let Form::Area(corners) = &mark.form else {
            panic!("not filled")
        };
        let sum: f32 = corners
            .chunks(3)
            .map(|t| {
                let [a, b, c] = [t[0], t[1], t[2]].map(|n| mark.points[n as usize]);
                ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.
            })
            .sum();
        assert!((sum - 7.).abs() < 1e-4, "{sum}");
    }

    #[test]
    fn numbers_read_like_numbers() {
        assert_eq!(
            [figure(2.5), figure(-0.00001), figure(10.), figure(0.12345)],
            ["2.5", "0", "10", "0.1235"]
        );
    }
}
