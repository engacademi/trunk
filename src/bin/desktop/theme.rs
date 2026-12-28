//! The parts of the look that only the application needs.
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, Pos2, Rect, Response, Sense, Stroke, Ui, WidgetInfo,
    WidgetType,
};
use std::path::Path;
pub use trunk_viewer::{icons, theme::*};

/// The brand's mark, as a picture for the window and for the header.
pub struct Mark(Option<egui::TextureHandle>);

impl Mark {
    pub fn load(ctx: &egui::Context) -> Self {
        Self(picture().map(|picture| {
            let size = [picture.width() as usize, picture.height() as usize];
            let image = egui::ColorImage::from_rgba_unmultiplied(size, picture.as_raw());
            ctx.load_texture(
                "Eng Academi",
                image,
                egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)),
            )
        }))
    }
    pub fn paint(&self, ui: &Ui, square: Rect) {
        if let Some(texture) = &self.0 {
            let whole = Rect::from_min_max(Pos2::ZERO, pos2(1., 1.));
            ui.painter()
                .image(texture.id(), square, whole, Color32::WHITE);
        }
    }
}

/// The mark is a disc. The white corners of the file would show on any other background.
fn picture() -> Option<image::RgbaImage> {
    let bytes = include_bytes!("../../../assets/brand/mark.png");
    let mut picture = image::load_from_memory(bytes).ok()?.into_rgba8();
    let middle = picture.width().min(picture.height()) as f32 / 2.;
    for (x, y, pixel) in picture.enumerate_pixels_mut() {
        let beyond = (x as f32 + 0.5 - middle).hypot(y as f32 + 0.5 - middle) - (middle - 1.5);
        pixel[3] = (f32::from(pixel[3]) * (1. - beyond.clamp(0., 1.))) as u8;
    }
    Some(picture)
}

pub fn window_icon() -> egui::IconData {
    picture().map_or_else(egui::IconData::default, |picture| egui::IconData {
        width: picture.width(),
        height: picture.height(),
        rgba: picture.into_raw(),
    })
}

/// The website's background: cream with a breath of green in two corners.
pub fn backdrop(ui: &Ui, rect: Rect) {
    const STEPS: u32 = 16;
    let mut mesh = egui::Mesh::default();
    for y in 0..=STEPS {
        for x in 0..=STEPS {
            let (u, v) = (x as f32 / STEPS as f32, y as f32 / STEPS as f32);
            let glow = (-7. * (u - 1.).powi(2) - 9. * v.powi(2)).exp()
                + (-7. * u.powi(2) - 9. * (v - 1.).powi(2)).exp();
            let shade = |from: f32, by: f32| (from - by * glow) as u8;
            let color = Color32::from_rgb(shade(250., 14.), shade(252., 5.), shade(244., 18.));
            mesh.colored_vertex(rect.lerp_inside(vec2(u, v)), color);
            if x < STEPS && y < STEPS {
                let a = y * (STEPS + 1) + x;
                mesh.add_triangle(a, a + 1, a + STEPS + 1);
                mesh.add_triangle(a + 1, a + STEPS + 2, a + STEPS + 1);
            }
        }
    }
    ui.painter().add(mesh);
}

/// A person's initial in a circle. The same name has the same color as on the website.
pub fn face(ui: &Ui, center: Pos2, size: f32, name: &str) {
    const TONES: [(Color32, Color32); 5] = [
        (
            Color32::from_rgb(213, 232, 207),
            Color32::from_rgb(29, 84, 54),
        ),
        (
            Color32::from_rgb(246, 230, 189),
            Color32::from_rgb(107, 79, 5),
        ),
        (
            Color32::from_rgb(211, 230, 228),
            Color32::from_rgb(31, 83, 84),
        ),
        (
            Color32::from_rgb(228, 220, 243),
            Color32::from_rgb(82, 58, 120),
        ),
        (
            Color32::from_rgb(243, 220, 207),
            Color32::from_rgb(122, 63, 34),
        ),
    ];
    let tone = name
        .chars()
        .fold(7_u64, |sum, c| (sum * 31 + u64::from(c)) % 997)
        % 5;
    let (fill, ink) = TONES[tone as usize];
    let first = name
        .trim()
        .chars()
        .next()
        .map_or_else(|| "?".into(), |c| c.to_uppercase().to_string());
    ui.painter().circle_filled(center, size / 2., fill);
    ui.painter()
        .text(center, Align2::CENTER_CENTER, first, bold(size * 0.5), ink);
}

#[derive(Clone, Copy, PartialEq)]
pub enum Hue {
    Green,
    Amber,
    Red,
    Grey,
}

impl Hue {
    pub fn colors(self) -> (Color32, Color32, Color32) {
        match self {
            Self::Green => (
                Color32::from_rgb(231, 243, 227),
                Color32::from_rgb(191, 215, 188),
                Color32::from_rgb(29, 84, 54),
            ),
            Self::Amber => (
                Color32::from_rgb(255, 246, 222),
                Color32::from_rgb(232, 211, 150),
                Color32::from_rgb(112, 80, 4),
            ),
            Self::Red => (
                Color32::from_rgb(252, 238, 231),
                Color32::from_rgb(235, 200, 182),
                Color32::from_rgb(150, 58, 24),
            ),
            Self::Grey => (Color32::from_rgb(244, 247, 241), LINE, SECONDARY),
        }
    }
}

const CHIP: f32 = 11.5;

pub fn chip_width(ui: &Ui, text: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), bold(CHIP), INK)
        .size()
        .x
        + 16.
}

/// A small word in a rounded box, with its right edge at `right`. Returns where it begins.
pub fn chip(ui: &Ui, right: Pos2, text: &str, hue: Hue) -> f32 {
    let (fill, edge, ink) = hue.colors();
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_owned(), bold(CHIP), ink);
    let rect = Rect::from_min_max(
        pos2(right.x - galley.size().x - 16., right.y - 10.),
        pos2(right.x, right.y + 10.),
    );
    ui.painter().rect(
        rect,
        10,
        fill,
        Stroke::new(1.0_f32, edge),
        egui::StrokeKind::Inside,
    );
    ui.painter()
        .galley(rect.center() - galley.size() / 2., galley, ink);
    rect.left()
}

/// The icon that tells what kind of file this is, as on the website.
pub fn kind_icon(name: &str) -> (Icon, bool) {
    let name = name.to_lowercase();
    let ending = Path::new(&name)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    let design = |icon| (icon, true);
    match ending {
        "kicad_sch" | "cir" | "net" | "asc" | "sp" | "spice" => design(Icon::Circuit),
        "kicad_pcb" | "gbr" | "drl" | "kicad_mod" => design(Icon::Board),
        "dxf" | "dwg" => design(Icon::Drawing),
        "step" | "stp" | "stl" | "obj" | "3mf" | "glb" | "sc" | "iges" | "igs" => {
            design(Icon::Model)
        }
        "vcd" | "raw" | "fst" => design(Icon::Waveform),
        "csv" | "tsv" | "xlsx" => (Icon::Table, false),
        "v" | "sv" | "vhd" | "vhdl" | "hex" | "ino" | "elf" | "bin" => design(Icon::Firmware),
        "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg" => (Icon::Image, false),
        "pdf" | "docx" | "pptx" => (Icon::Document, false),
        "zip" | "gz" | "xz" | "7z" | "tar" => (Icon::Archive, false),
        "json" if name.ends_with(".easim.json") => design(Icon::Circuit),
        "json" if name.ends_with(".eapcb.json") => design(Icon::Board),
        "json" if name.ends_with(".eacad.json") => design(Icon::Model),
        "json" if name.ends_with(".eawave.json") => design(Icon::Waveform),
        _ => (Icon::Text, false),
    }
}

pub fn paint_kind(ui: &Ui, center: Pos2, name: &str) {
    let (icon, design) = kind_icon(name);
    let color = if design {
        Color32::from_rgb(43, 122, 80)
    } else {
        Color32::from_rgb(125, 144, 128)
    };
    icons::paint(
        ui.painter(),
        Rect::from_center_size(center, vec2(18., 18.)),
        icon,
        color,
        1.35,
    );
}

/// A box to tick, drawn at a place of the caller's choice.
pub fn tick(ui: &mut Ui, id: egui::Id, center: Pos2, on: bool, label: &str) -> Response {
    let square = Rect::from_center_size(center, vec2(17., 17.));
    let response = ui.interact(square.expand(6.), id, Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, enabled, on, label));
    let (fill, edge) = match (on, response.hovered()) {
        (true, _) => (EVERGREEN, EVERGREEN),
        (false, true) => (HOVER, Color32::from_rgb(110, 150, 118)),
        (false, false) => (Color32::WHITE, Color32::from_rgb(160, 184, 163)),
    };
    ui.painter().rect(
        square,
        5,
        fill,
        Stroke::new(1.3_f32, edge),
        egui::StrokeKind::Inside,
    );
    if on {
        icons::paint(
            ui.painter(),
            square.shrink(1.5),
            Icon::Check,
            Color32::WHITE,
            2.,
        );
    }
    if response.has_focus() {
        ui.painter().rect_stroke(
            square.expand(2.),
            7,
            Stroke::new(2.0_f32, Color32::from_rgb(45, 124, 80)),
            egui::StrokeKind::Outside,
        );
    }
    response
}

/// A row that reacts to the pointer. `chosen` marks it the way the website marks where you are.
pub fn row(
    ui: &mut Ui,
    height: f32,
    id: impl std::hash::Hash,
    chosen: bool,
    label: &str,
) -> (Rect, Response) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let response = ui.interact(rect, ui.id().with(id), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(WidgetType::Button, enabled, chosen, label));
    if ui.is_rect_visible(rect) {
        if chosen {
            ui.painter().rect_filled(rect, 8, CHOSEN);
            let bar = Rect::from_min_size(rect.min + vec2(0., 8.), vec2(3., rect.height() - 16.));
            ui.painter().rect_filled(bar, 2, EVERGREEN);
        } else if response.hovered() {
            ui.painter().rect_filled(rect, 8, HOVER);
        }
        if response.has_focus() {
            ui.painter().rect_stroke(
                rect.shrink(1.),
                8,
                Stroke::new(2.0_f32, Color32::from_rgb(45, 124, 80)),
                egui::StrokeKind::Inside,
            );
        }
    }
    (rect, response)
}

/// Text, hint and caret share one inset. The leading glyph belongs to the field.
pub fn search_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let padding = egui::Margin {
        left: 34,
        right: 10,
        top: 8,
        bottom: 8,
    };
    let mut response = ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(egui::RichText::new(hint).color(SECONDARY))
            .margin(padding)
            .min_size(vec2(0., 36.))
            .vertical_align(egui::Align::Center)
            .desired_width((width - padding.sum().x).max(24.))
            .char_limit(120),
    );
    // egui 0.31 returns the editable text rectangle; expand it to the painted frame.
    response.rect += padding;
    call(ui, &response, hint);
    let lens = pos2(response.rect.left() + 18., response.rect.center().y);
    icons::paint(
        ui.painter(),
        Rect::from_center_size(lens, vec2(16., 16.)),
        Icon::Search,
        SECONDARY,
        1.4,
    );
    response
}

/// A field has a name for people who do not see the text beside or inside it.
pub fn call(ui: &Ui, field: &Response, name: &str) {
    ui.ctx()
        .accesskit_node_builder(field.id, |node| node.set_label(name));
}

pub fn field<'t>(text: &'t mut String, hint: &str) -> egui::TextEdit<'t> {
    egui::TextEdit::singleline(text)
        .hint_text(egui::RichText::new(hint).color(SECONDARY))
        .margin(egui::Margin::symmetric(11, 8))
        .min_size(vec2(0., 36.))
        .vertical_align(egui::Align::Center)
        .desired_width(f32::INFINITY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_text_and_hint_clear_the_icon_at_multiple_scales() {
        for scale in [1., 1.5, 2.] {
            let ctx = egui::Context::default();
            install(&ctx);
            ctx.set_pixels_per_point(scale);
            for value in ["", "flux"] {
                let (mut text, mut bounds) = (value.to_string(), Rect::NOTHING);
                let output = ctx.run(Default::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        bounds = search_field(ui, &mut text, "Find a branch", 260.).rect;
                    });
                });
                let expected = if value.is_empty() {
                    "Find a branch"
                } else {
                    value
                };
                let shown = output.shapes.iter().find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == expected => Some(t),
                    _ => None,
                });
                let shown = shown.expect("the text is drawn");
                let offset = shown.pos.x - bounds.left();
                assert!(
                    (33.0..=35.5).contains(&offset),
                    "{scale}x {expected}: {offset}"
                );
                assert!(
                    (bounds.height() - 36.).abs() < 1.5,
                    "{scale}x {:?}",
                    bounds.size()
                );
            }
        }
    }
}
