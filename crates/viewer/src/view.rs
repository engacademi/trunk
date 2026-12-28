//! One file, or two versions of it beside each other, whatever kind it is.
use super::{
    cad_view,
    canvas::Canvas,
    formats,
    preview::{decode, Preview},
    scene::{Kind, Pair, Scene},
    sheets,
    text::{self, Comparison},
    theme::{self, Names, Version},
};
use egui::{self, vec2, Rect, Sense, Ui};

pub struct File<'a> {
    pub name: &'a str,
    pub bytes: &'a [u8],
}

pub struct View {
    body: Body,
    present: [bool; 2],
}

enum Body {
    Drawing(Box<Canvas>),
    Cad(Box<cad_view::Review>),
    Facts(Box<Facts>),
    Sheets(Box<sheets::Workbook>),
    Text(Box<Comparison>),
    Pictures(Box<Pictures>),
    /// Neither version can be shown, and why.
    Words(Vec<String>),
}

/// What a program knows about a file, with the text of it when it is text.
struct Facts {
    review: formats::Review,
    text: Option<Comparison>,
    as_text: bool,
}

struct Pictures {
    images: [Option<egui::ColorImage>; 2],
    textures: [Option<egui::TextureHandle>; 2],
}

/// The largest picture of a side that a graphics card is asked to hold.
const TEXTURE: &str = "Trunk picture";

impl View {
    /// Read both versions. This can take a while, so it does not belong into the thread that draws.
    pub fn new(left: Option<File>, right: Option<File>) -> Self {
        let present = [left.is_some(), right.is_some()];
        let read = |file: &Option<File>| match file {
            None => Preview::Absent,
            Some(f) if f.bytes.is_empty() => Preview::Note("This file is empty.".into()),
            Some(f) => decode(f.name, &size(f.bytes.len()), f.bytes).unwrap_or_else(Preview::Note),
        };
        let texts = [&left, &right].map(|f| f.as_ref().and_then(|f| text::read(f.bytes)));
        let lines = || match (texts, present) {
            ([Some(a), Some(b)], _) => Some(Comparison::new(a, b)),
            ([Some(only), None], [true, false]) | ([None, Some(only)], [false, true]) => {
                Some(Comparison::alone(only))
            }
            _ => None,
        };
        let sides = [read(&left), read(&right)];
        let body = match sides {
            [Preview::Objects(a), Preview::Objects(b)] => drawing(a, b, present),
            [Preview::Objects(a), Preview::Absent] => alone(a, present),
            [Preview::Absent, Preview::Objects(b)] => alone(b, present),
            [Preview::Cad(a), Preview::Cad(b)] => Body::Cad(Box::new(cad_view::Review::new([
                Preview::Cad(a),
                Preview::Cad(b),
            ]))),
            [Preview::Cad(a), Preview::Absent] => Body::Cad(Box::new(cad_view::Review::new([
                Preview::Cad(a),
                Preview::Absent,
            ]))),
            [Preview::Absent, Preview::Cad(b)] => Body::Cad(Box::new(cad_view::Review::new([
                Preview::Absent,
                Preview::Cad(b),
            ]))),
            [a @ (Preview::Sheet(_) | Preview::Absent), b @ (Preview::Sheet(_) | Preview::Absent)]
                if present != [false, false] =>
            {
                Body::Sheets(Box::new(sheets::Workbook::new([a, b])))
            }
            [Preview::Pixels(a), Preview::Pixels(b)] => {
                Body::Pictures(Box::new(Pictures::new([Some(a), Some(b)])))
            }
            [Preview::Pixels(a), Preview::Absent] => {
                Body::Pictures(Box::new(Pictures::new([Some(a), None])))
            }
            [Preview::Absent, Preview::Pixels(b)] => {
                Body::Pictures(Box::new(Pictures::new([None, Some(b)])))
            }
            sides if sides.iter().any(|s| matches!(s, Preview::Document(_))) => {
                let review = formats::Review::new(sides);
                let text = lines();
                // Whoever wrote the text wants to see the lines. Traces and lists of facts say more about the rest.
                let as_text = text.is_some() && !review.has_traces();
                match text {
                    Some(text) if review.is_only_lines() => Body::Text(Box::new(text)),
                    text => Body::Facts(Box::new(Facts {
                        review,
                        text,
                        as_text,
                    })),
                }
            }
            sides => match lines() {
                Some(text) => Body::Text(Box::new(text)),
                None => Body::Words(words(sides, present)),
            },
        };
        Self { body, present }
    }

    /// A circuit is drawn as KiCad shows it, and compared by what the design itself says about its parts.
    pub fn circuit(drawn: [Option<File>; 2], designs: [Option<File>; 2]) -> Self {
        let present = [drawn[0].is_some(), drawn[1].is_some()];
        let read = |files: &[Option<File>; 2]| {
            let [a, b] = [0, 1].map(|n| match &files[n] {
                None => Some(Scene::new(Kind::Circuit, Default::default())),
                Some(f) => match decode(f.name, "", f.bytes) {
                    Ok(Preview::Objects(scene)) => Some(scene),
                    _ => None,
                },
            });
            Some([a?, b?])
        };
        match (read(&drawn), read(&designs)) {
            (Some(pictures), Some(meanings)) => {
                let mut pair = Pair::new(pictures);
                super::canvas::point_at(&mut pair, Pair::new(meanings).deltas);
                Self {
                    body: Body::Drawing(Box::new(Canvas::of(pair, present))),
                    present,
                }
            }
            (Some([a, b]), None) => Self {
                body: Body::Drawing(Box::new(Canvas::of(Pair::new([a, b]), present))),
                present,
            },
            _ => {
                let [left, right] = designs;
                Self::new(left, right)
            }
        }
    }

    pub fn show(&mut self, ui: &mut Ui, names: &Names, height: f32) {
        match &mut self.body {
            Body::Drawing(canvas) => canvas.show(ui, names, height),
            Body::Cad(review) => review.show(ui, names, height),
            Body::Sheets(book) => book.show(ui, names, height),
            Body::Text(text) => text.show(ui, names.title, height),
            Body::Pictures(pictures) => pictures.show(ui, names, height),
            Body::Facts(facts) => facts.show(ui, names, height),
            Body::Words(lines) => {
                ui.add_space((height * 0.3).min(90.));
                ui.vertical_centered(|ui| {
                    for line in lines {
                        ui.label(theme::soft(line.as_str()));
                    }
                });
            }
        }
    }

    /// Let go of the difference that is looked at. False when none was.
    pub fn leave_focus(&mut self) -> bool {
        match &mut self.body {
            Body::Drawing(canvas) => {
                let was = canvas.selected.is_some();
                canvas.leave_focus();
                was
            }
            Body::Cad(review) => review.leave_focus(),
            _ => false,
        }
    }

    /// What changed from the left version to the right one, in words, the most important first. Empty when nothing can be
    /// said, and when there is only one version.
    pub fn says(&self) -> Vec<String> {
        if self.present != [true, true] {
            return Vec::new();
        }
        match &self.body {
            Body::Drawing(canvas) => canvas.pair.says(),
            Body::Cad(review) => review.says(),
            Body::Sheets(book) => book.says(),
            Body::Text(text) => text.says("line"),
            Body::Facts(facts) => match &facts.text {
                Some(text) if !facts.review.has_traces() => text.says("line"),
                _ => facts.review.says(),
            },
            Body::Pictures(pictures) => pictures.says(),
            Body::Words(_) => Vec::new(),
        }
    }
}

fn drawing(a: Scene, b: Scene, present: [bool; 2]) -> Body {
    if a.kind != b.kind {
        return Body::Words(vec![
            "One version is a flat drawing and the other a body, so they cannot be compared."
                .into(),
        ]);
    }
    Body::Drawing(Box::new(Canvas::of(Pair::new([a, b]), present)))
}
fn alone(scene: Scene, present: [bool; 2]) -> Body {
    let nothing = Scene::new(scene.kind, Default::default());
    let pair = if present[0] {
        [scene, nothing]
    } else {
        [nothing, scene]
    };
    Body::Drawing(Box::new(Canvas::of(Pair::new(pair), present)))
}

fn words(sides: [Preview; 2], present: [bool; 2]) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for side in sides {
        let line = match side {
            Preview::Note(text) => text,
            _ => continue,
        };
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    if lines.is_empty() {
        lines.push(
            if present == [false, false] {
                "This file is in neither version."
            } else {
                "This file cannot be shown here."
            }
            .into(),
        );
    }
    lines
}

fn size(bytes: usize) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{:.1} KB", bytes as f64 / 1e3),
        _ => format!("{:.1} MB", bytes as f64 / 1e6),
    }
}

impl Facts {
    fn show(&mut self, ui: &mut Ui, names: &Names, height: f32) {
        let mut left = height;
        if self.text.is_some() {
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
            let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(bar.shrink2(vec2(12., 6.))));
            let other = if self.review.has_traces() {
                "Traces"
            } else {
                "Facts"
            };
            theme::switch(
                &mut bar,
                &mut self.as_text,
                &[(false, other), (true, "Text")],
            );
            left -= 44.;
        }
        match &mut self.text {
            Some(text) if self.as_text => text.show(ui, names.title, left),
            _ => self.review.show(ui, names, left),
        }
    }
}

impl Pictures {
    fn new(images: [Option<egui::ColorImage>; 2]) -> Self {
        Self {
            images,
            textures: [None, None],
        }
    }
    fn says(&self) -> Vec<String> {
        let same =
            matches!(&self.images, [Some(a), Some(b)] if a.size == b.size && a.pixels == b.pixels);
        if same {
            Vec::new()
        } else {
            vec!["Looks different".into()]
        }
    }
    fn show(&mut self, ui: &mut Ui, names: &Names, height: f32) {
        for (image, texture) in self.images.iter_mut().zip(&mut self.textures) {
            if let Some(image) = image.take() {
                *texture = Some(ui.ctx().load_texture(
                    TEXTURE,
                    image,
                    egui::TextureOptions::LINEAR,
                ));
            }
        }
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let both = self.textures.iter().all(Option::is_some);
        let halves = if both {
            <[Rect; 2]>::from(area.split_left_right_at_x(area.center().x.round()))
        } else {
            [area, area]
        };
        for (n, texture) in self.textures.iter().enumerate() {
            let Some(texture) = texture else { continue };
            let mut field = halves[n];
            if both {
                let title = Rect::from_min_size(field.min, vec2(field.width(), 29.));
                theme::pane_title(
                    ui,
                    title,
                    [Version::Left, Version::Right][n],
                    names.title[n],
                );
                field.min.y = title.bottom();
            }
            let room = field.shrink(16.);
            let full = texture.size_vec2();
            let scale = (room.width() / full.x).min(room.height() / full.y).min(2.);
            let whole = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.));
            ui.painter().image(
                texture.id(),
                Rect::from_center_size(room.center(), full * scale),
                whole,
                egui::Color32::WHITE,
            );
            let spoken = ui.interact(room, ui.id().with(("picture", n)), Sense::hover());
            spoken.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::WidgetType::Image,
                    true,
                    format!(
                        "{}: picture of {} by {} points",
                        names.title[n], full.x, full.y
                    ),
                )
            });
        }
        if both {
            ui.painter().vline(
                halves[1].left(),
                area.y_range(),
                egui::Stroke::new(1.0_f32, theme::LINE),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kind(view: &View) -> &'static str {
        match view.body {
            Body::Drawing(_) => "drawing",
            Body::Cad(_) => "cad",
            Body::Facts(_) => "facts",
            Body::Sheets(_) => "sheets",
            Body::Text(_) => "text",
            Body::Pictures(_) => "pictures",
            Body::Words(_) => "words",
        }
    }

    #[test]
    fn every_kind_of_file_has_a_view_alone_and_compared() {
        let files: [(&str, &[u8], &str); 8] = [
            (
                "rlc.kicad_pcb",
                include_bytes!("../../files/tests/fixtures/rlc.kicad_pcb"),
                "drawing",
            ),
            (
                "rectifier.kicad_sch",
                include_bytes!("../../files/tests/fixtures/rectifier.saved.kicad_sch"),
                "drawing",
            ),
            (
                "filter.easim.json",
                include_bytes!("../../../examples/compare/main/filter.easim.json"),
                "drawing",
            ),
            (
                "flange.obj",
                include_bytes!("../../../examples/compare/main/flange.obj"),
                "drawing",
            ),
            (
                "drive.vcd",
                include_bytes!("../../../examples/compare/main/drive.vcd"),
                "facts",
            ),
            ("run.csv", b"t,v\n0,1\n1,2\n", "sheets"),
            ("notes.md", b"One\nTwo\n", "text"),
            ("odd.bin", b"\0\x01\x02", "facts"),
        ];
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let names = Names {
            title: ["Here", "Cloud"],
            only: ["Only here", "Only there"],
        };
        for (name, bytes, expected) in files {
            let file = || Some(File { name, bytes });
            for (left, right) in [(file(), None), (None, file()), (file(), file())] {
                let mut view = View::new(left, right);
                assert_eq!(kind(&view), expected, "{name}");
                for size in [vec2(420., 300.), vec2(1100., 700.)] {
                    let input = egui::RawInput {
                        screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, size)),
                        ..Default::default()
                    };
                    let _ = ctx.run(input, |ctx| {
                        egui::CentralPanel::default()
                            .show(ctx, |ui| view.show(ui, &names, size.y - 20.));
                    });
                }
            }
        }
    }

    #[test]
    fn what_changed_is_said_in_words() {
        let say = |name: &str, before: &[u8], after: &[u8]| {
            View::new(
                Some(File {
                    name,
                    bytes: before,
                }),
                Some(File { name, bytes: after }),
            )
            .says()
        };
        assert_eq!(
            say("a.c", b"one\ntwo\nthree\n", b"one\n2\nthree\nfour\nfive\n"),
            ["1 line changed, 2 added"]
        );
        assert_eq!(
            say(
                "parts.csv",
                b"Part,Count\nR1,2\nR2,4\nC1,1\n",
                b"Part,Count\nR1,2\nC1,1\n"
            ),
            ["1 row removed"]
        );
        assert_eq!(say("a.c", b"one\n", b"one\n"), Vec::<String>::new());
        let circuit = include_str!("../../../examples/compare/main/filter.easim.json");
        let other = include_str!("../../../examples/compare/wide-bore/flange.obj");
        let flange = include_str!("../../../examples/compare/main/flange.obj");
        assert!(say("filter.easim.json", circuit.as_bytes(), circuit.as_bytes()).is_empty());
        assert!(!say("flange.obj", flange.as_bytes(), other.as_bytes()).is_empty());
        assert!(
            View::new(
                None,
                Some(File {
                    name: "a.c",
                    bytes: b"one"
                })
            )
            .says()
            .is_empty(),
            "a new file has no changes"
        );
    }

    #[test]
    fn a_damaged_file_says_so_and_the_other_version_is_no_deletion() {
        let good = include_bytes!("../../files/tests/fixtures/rlc.kicad_pcb");
        let view = View::new(
            Some(File {
                name: "a.kicad_pcb",
                bytes: good,
            }),
            Some(File {
                name: "a.kicad_pcb",
                bytes: &good[..900],
            }),
        );
        assert_eq!(
            kind(&view),
            "text",
            "both are text, so their lines still compare"
        );
        let view = View::new(
            None,
            Some(File {
                name: "a.kicad_pcb",
                bytes: b"(kicad_pcb \0",
            }),
        );
        assert!(matches!(&view.body, Body::Words(lines) if !lines[0].is_empty()));
        assert!(
            matches!(&View::new(None, None).body, Body::Words(lines) if lines[0].contains("neither"))
        );
    }
}
