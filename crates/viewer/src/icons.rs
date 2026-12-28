//! The website's own icons, from the same shapes: strokes on a 24 by 24 grid.
use egui::{epaint::PathShape, vec2, Color32, Painter, Pos2, Rect, Stroke, Vec2};
use std::{collections::HashMap, sync::OnceLock};

macro_rules! icons {
    ($($name:ident $shape:literal)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Icon { $($name),* }
        const SHAPES: &[(Icon, &str)] = &[$((Icon::$name, $shape)),*];
    };
}

icons! {
    Folder "M3 6.5A1.5 1.5 0 0 1 4.5 5h4.6l2 2.2h8.4A1.5 1.5 0 0 1 21 8.7v8.8a1.5 1.5 0 0 1-1.5 1.5h-15A1.5 1.5 0 0 1 3 17.5z"
    Text "M6 3h8l4 4v14H6zM14 3v4h4M9 12h6M9 16h6"
    Image "M4 4h16v16H4zM4 16l5-5 4 4 2.5-2.5L20 17M15.5 8.5h.01"
    Model "M12 3l8 4.5v9L12 21l-8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9"
    Circuit "M2 12h4l1.5-4 3 8 3-8 3 8 1.5-4h4"
    Board "M4 4h16v16H4zM9 9h6v6H9zM12 4v5M12 15v5M4 12h5M15 12h2.5v4.5"
    Drawing "M4 20V5l15 15zM8 16v-3.5l3.5 3.5zM4 9h2M4 13h1.5"
    Waveform "M2 16h4V8h5v8h5V8h3v8h3"
    Table "M4 5h16v14H4zM4 10h16M4 14.5h16M10 5v14"
    Document "M6 3h8l4 4v14H6zM14 3v4h4M9 11h6M9 14h6M9 17h3"
    Archive "M4 4h16v5H4zM5.5 9v11h13V9M10 13h4"
    Firmware "M7 7h10v10H7zM10 7V3M14 7V3M10 21v-4M14 21v-4M7 10H3M7 14H3M21 10h-4M21 14h-4"
    File "M6 3h8l4 4v14H6zM14 3v4h4"
    Computer "M5 5h14v10H5zM2 19h20M10 15v4M14 15v4"
    Cloud "M7 19a4.5 4.5 0 0 1-.6-8.96A6 6 0 0 1 18 11.2 3.95 3.95 0 0 1 17.5 19z"
    CloudOff "M8.2 5.9A6 6 0 0 1 18 11.2 3.95 3.95 0 0 1 20.2 17.6M15.6 19H7a4.5 4.5 0 0 1-.6-8.96M4 3l16.5 17.5"
    Website "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18M3 12h18M12 3c3 3 3.5 6 3.5 9s-.5 6-3.5 9c-3-3-3.5-6-3.5-9s.5-6 3.5-9"
    Branch "M6 8v9m0-4c8 0 12-3 12-5M6 3a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5m12 0a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5M6 17a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5"
    Merge "M7 8v8M7 3a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5M7 16a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5M17 11.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5M7 8c0 4 3 6 7.5 6"
    Commit "M12 16a4 4 0 1 0 0-8 4 4 0 0 0 0 8M12 2v6M12 16v6"
    Clock "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18M12 7v5l3 2"
    Check "m5 12 4 4L19 6"
    Down "m7 10 5 5 5-5"
    Right "m10 7 5 5-5 5"
    Left "m14 7-5 5 5 5"
    Back "m10 5-7 7 7 7M3 12h18"
    Push "M12 19V6m-5 5 5-5 5 5M5 21h14"
    Pull "M12 3v13m-5-5 5 5 5-5M5 21h14"
    Refresh "M20 11a8 8 0 0 0-14.3-3.9L3.5 9.5M3.5 4.5v5h5M4 13a8 8 0 0 0 14.3 3.9l2.2-2.4M20.5 19.5v-5h-5"
    Open "M14 4h6v6M20 4l-9 9M18 14v6H4V6h6"
    Copy "M9 9h11v11H9zM5 15H4V4h11v1"
    Save "M12 4v11m-5-5 5 5 5-5M5 20h14"
    Compare "M4 5h6v14H4zM14 5h6v14h-6zM12 2v20"
    Layers "M12 4l9 4.5-9 4.5-9-4.5zM4.5 12.5 12 16.3l7.5-3.8M4.5 16.2 12 20l7.5-3.8"
    ZoomIn "M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13M15.2 15.2 20.5 20.5M7.5 10.5h6M10.5 7.5v6"
    ZoomOut "M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13M15.2 15.2 20.5 20.5M7.5 10.5h6"
    Search "M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13M15.2 15.2 20.5 20.5"
    Fit "M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5"
    Close "M6 6l12 12M18 6 6 18"
    Settings "M4 7h9M19 7h1M4 17h1M11 17h9M16 4.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5M8 14.5a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5"
    Warning "M12 4 2.8 19.5h18.4zM12 10v4.5M12 17h.01"
    Undo "M8 5 3.5 9.5 8 14M3.5 9.5H14a5.25 5.25 0 0 1 0 10.5H9"
    Plus "M12 5v14M5 12h14"
    More "M5.5 12h.01M12 12h.01M18.5 12h.01"
    Help "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18M9.3 9.5a2.7 2.7 0 1 1 3.9 2.5c-.9.45-1.2.9-1.2 1.9M12 16.8h.01"
    Trash "M4 7h16M9.5 7V4h5v3M6 7l1 13h10l1-13M10 11v5M14 11v5"
    Key "M8 11.5a4 4 0 1 0 0 8 4 4 0 0 0 0-8M10.9 12.7 19.5 4M16 7.5l2.5 2.5"
}

type Line = Vec<Pos2>;

fn lines(icon: Icon) -> &'static [Line] {
    static READ: OnceLock<HashMap<Icon, Vec<Line>>> = OnceLock::new();
    READ.get_or_init(|| {
        SHAPES
            .iter()
            .map(|(icon, shape)| (*icon, read(shape)))
            .collect()
    })
    .get(&icon)
    .map_or(&[], Vec::as_slice)
}

/// Draw an icon in a square, with strokes `width` points wide.
pub fn paint(painter: &Painter, square: Rect, icon: Icon, color: Color32, width: f32) {
    let scale = square.width() / 24.;
    let at = |p: &Pos2| square.min + p.to_vec2() * scale;
    for line in lines(icon) {
        let (first, last) = (line[0], line[line.len() - 1]);
        if line.len() == 2 && first.distance(last) < 0.1 {
            painter.circle_filled(at(&first), width * 0.75, color);
            continue;
        }
        let closed = line.len() > 2 && first.distance(last) < 0.01;
        let points: Vec<Pos2> = line[..line.len() - usize::from(closed)]
            .iter()
            .map(at)
            .collect();
        if !closed {
            // The website's strokes have round ends.
            for end in [points[0], points[points.len() - 1]] {
                painter.circle_filled(end, width * 0.45, color);
            }
        }
        painter.add(PathShape {
            points,
            closed,
            fill: Color32::TRANSPARENT,
            stroke: Stroke::new(width, color).into(),
        });
    }
}

/// What is left of a shape to read.
struct Reader<'a>(&'a str);

impl Reader<'_> {
    fn skip(&mut self) {
        self.0 = self.0.trim_start_matches([' ', ',']);
    }
    fn letter(&mut self) -> Option<char> {
        self.skip();
        let letter = self.0.chars().next().filter(char::is_ascii_alphabetic)?;
        self.0 = &self.0[1..];
        Some(letter)
    }
    /// Numbers may touch: `.5-6` and `4.5.5` are two each.
    fn number(&mut self) -> f32 {
        self.skip();
        let mut dots = 0;
        let end = self.0.char_indices().find(|&(i, c)| {
            dots += usize::from(c == '.');
            !(c.is_ascii_digit() || c == '.' && dots < 2 || c == '-' && i == 0)
        });
        let (value, rest) = self.0.split_at(end.map_or(self.0.len(), |(i, _)| i));
        self.0 = rest;
        value.parse().expect("a shape in this file")
    }
    fn pair(&mut self) -> Vec2 {
        vec2(self.number(), self.number())
    }
    /// The two flags of an arc are single digits and may touch what follows.
    fn flag(&mut self) -> bool {
        self.skip();
        let on = self.0.starts_with('1');
        self.0 = &self.0[1..];
        on
    }
}

/// The commands of an SVG path that the shapes above use, with curves as short straight lines.
fn read(shape: &str) -> Vec<Line> {
    let mut text = Reader(shape);
    let mut lines: Vec<Line> = Vec::new();
    let (mut at, mut control) = (Pos2::ZERO, Pos2::ZERO);
    let mut command = 'M';
    loop {
        match text.letter() {
            Some(letter) => command = letter,
            None if text.0.is_empty() => return lines,
            None => {}
        }
        let from = at;
        let base = if command.is_ascii_lowercase() {
            at
        } else {
            Pos2::ZERO
        };
        if command.eq_ignore_ascii_case(&'m') {
            at = base + text.pair();
            control = at;
            lines.push(vec![at]);
            // More points after a move are lines.
            command = if command == 'M' { 'L' } else { 'l' };
            continue;
        }
        let line = lines.last_mut().expect("starts with a move");
        match command.to_ascii_uppercase() {
            'L' => at = base + text.pair(),
            'H' => at.x = base.x + text.number(),
            'V' => at.y = base.y + text.number(),
            'Z' => at = line[0],
            'C' | 'S' => {
                let one = if command.eq_ignore_ascii_case(&'c') {
                    base + text.pair()
                } else {
                    from + (from - control)
                };
                let two = base + text.pair();
                at = base + text.pair();
                for step in 1..12 {
                    let t = step as f32 / 12.;
                    let u = 1. - t;
                    let sum = from.to_vec2() * (u * u * u)
                        + one.to_vec2() * (3. * u * u * t)
                        + two.to_vec2() * (3. * u * t * t)
                        + at.to_vec2() * (t * t * t);
                    line.push(sum.to_pos2());
                }
                line.push(at);
                control = two;
                continue;
            }
            'A' => {
                let (radius, _, _) = (text.number(), text.number(), text.number());
                let (large, sweep) = (text.flag(), text.flag());
                at = base + text.pair();
                arc(from, at, radius, large, sweep, line);
                control = at;
                continue;
            }
            other => unreachable!("{other} is in no shape here"),
        }
        control = at;
        line.push(at);
    }
}

fn arc(from: Pos2, to: Pos2, radius: f32, large: bool, sweep: bool, line: &mut Line) {
    let half = (to - from) / 2.;
    let radius = radius.max(half.length());
    let height = (radius * radius - half.length_sq()).max(0.).sqrt();
    let side = if large == sweep { 1. } else { -1. };
    let center = from + half + half.normalized().rot90() * height * side;
    let angle = |p: Pos2| (p - center).angle();
    let (begin, mut turn) = (angle(from), angle(to) - angle(from));
    if sweep && turn <= 0. {
        turn += std::f32::consts::TAU;
    } else if !sweep && turn >= 0. {
        turn -= std::f32::consts::TAU;
    }
    let steps = (turn.abs() / 0.26).ceil().max(1.) as usize;
    for step in 1..steps {
        let a = begin + turn * step as f32 / steps as f32;
        line.push(center + vec2(a.cos(), a.sin()) * radius);
    }
    line.push(to);
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    #[test]
    fn every_shape_can_be_read_and_stays_on_its_grid() {
        for (icon, _) in SHAPES {
            let lines = lines(*icon);
            assert!(!lines.is_empty(), "{icon:?}");
            for point in lines.iter().flatten() {
                assert!(
                    (1.0..=23.).contains(&point.x) && (1.0..=23.).contains(&point.y),
                    "{icon:?} leaves its square at {point:?}"
                );
            }
        }
    }

    #[test]
    fn an_arc_ends_where_it_should_and_bulges_the_right_way() {
        let circle = &lines(Icon::Clock)[0];
        for p in circle {
            assert!((p.distance(pos2(12., 12.)) - 9.).abs() < 0.05, "{p:?}");
        }
        let reach = |f: fn(f32, f32) -> f32, axis: fn(&Pos2) -> f32| {
            circle.iter().map(axis).reduce(f).unwrap()
        };
        assert!(reach(f32::min, |p| p.x) < 3.2 && reach(f32::max, |p| p.x) > 20.8);
    }
}
