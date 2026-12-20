use eframe::egui::{self, Color32, FontData, FontFamily, FontId, Frame, RichText, Stroke};

const INK: Color32 = Color32::from_rgb(23, 51, 31);
pub const SECONDARY: Color32 = Color32::from_rgb(83, 101, 82);
const EVERGREEN: Color32 = Color32::from_rgb(23, 107, 71);
const BORDER: Color32 = Color32::from_rgb(220, 230, 217);
const BRAND: Color32 = Color32::from_rgb(16, 38, 15);

fn display_family() -> FontFamily {
    FontFamily::Name("Podkova".into())
}

pub fn install(ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Podkova".into(),
        FontData::from_static(include_bytes!("../../../assets/brand/Podkova.ttf")).into(),
    );
    for family in [
        FontFamily::Proportional,
        FontFamily::Monospace,
        display_family(),
    ] {
        fonts.families.insert(family, vec!["Podkova".into()]);
    }
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    style.text_styles.insert(
        egui::TextStyle::Heading,
        FontId::new(25.0, display_family()),
    );
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Monospace, FontId::monospace(12.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, FontId::proportional(12.5));
    style.spacing.item_spacing = egui::vec2(10.0, 9.0);
    style.spacing.button_padding = egui::vec2(13.0, 7.0);
    style.spacing.interact_size.y = 33.0;
    style.visuals = egui::Visuals::light();
    let v = &mut style.visuals;
    v.panel_fill = Color32::from_rgb(239, 244, 234);
    v.window_fill = Color32::from_rgb(250, 252, 246);
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.window_corner_radius = 14.into();
    v.extreme_bg_color = Color32::from_rgb(248, 250, 245);
    v.faint_bg_color = Color32::from_rgb(238, 245, 234);
    v.hyperlink_color = EVERGREEN;
    v.selection.bg_fill = Color32::from_rgb(204, 230, 199);
    v.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(23, 79, 56));
    for (widget, fill, border, text) in [
        (
            &mut v.widgets.noninteractive,
            Color32::from_rgb(237, 242, 234),
            BORDER,
            INK,
        ),
        (
            &mut v.widgets.inactive,
            Color32::from_white_alpha(200),
            Color32::from_rgb(192, 210, 192),
            INK,
        ),
        (
            &mut v.widgets.hovered,
            Color32::from_rgb(230, 243, 226),
            Color32::from_rgb(116, 154, 121),
            INK,
        ),
        (
            &mut v.widgets.active,
            Color32::from_rgb(211, 233, 205),
            EVERGREEN,
            BRAND,
        ),
        (
            &mut v.widgets.open,
            Color32::from_rgb(219, 237, 213),
            Color32::from_rgb(137, 171, 140),
            INK,
        ),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1.0_f32, border);
        widget.fg_stroke = Stroke::new(1.5_f32, text);
        widget.corner_radius = 8.into();
        widget.expansion = 0.0;
    }
    ctx.set_style(style);

    let logo = logo()?;
    let size = [logo.width() as usize, logo.height() as usize];
    Some(ctx.load_texture(
        "Eng Academi lightbulb",
        egui::ColorImage::from_rgba_unmultiplied(size, logo.as_raw()),
        egui::TextureOptions::LINEAR,
    ))
}

fn logo() -> Option<image::RgbaImage> {
    Some(
        image::load_from_memory(include_bytes!("../../../assets/brand/mark.png"))
            .ok()?
            .into_rgba8(),
    )
}

pub fn icon() -> egui::IconData {
    let rgba = logo().expect("bundled brand mark");
    egui::IconData {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    }
}

pub fn display(text: &str, size: f32) -> RichText {
    RichText::new(text)
        .font(FontId::new(size, display_family()))
        .color(BRAND)
}

pub fn primary(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).color(Color32::WHITE))
        .fill(EVERGREEN)
        .stroke(Stroke::new(1.0_f32, EVERGREEN))
        .corner_radius(9)
}

pub fn glass() -> Frame {
    Frame::new()
        .inner_margin(egui::Margin::symmetric(16, 12))
        .fill(Color32::from_rgba_unmultiplied(254, 255, 250, 182))
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(206, 219, 204)))
        .corner_radius(9)
}

pub fn card(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    glass().show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        content(ui);
    });
}

/// The website uses blurred green orbs behind translucent panels. A small,
/// interpolated color mesh renders their diffuse light in native egui.
pub fn backdrop(ui: &egui::Ui) {
    let rect = ui.max_rect();
    let mut mesh = egui::Mesh::default();
    const X: u32 = 24;
    const Y: u32 = 16;
    for y in 0..=Y {
        for x in 0..=X {
            let u = x as f32 / X as f32;
            let v = y as f32 / Y as f32;
            let upper = (-8.0 * (u - 0.94).powi(2) - 11.0 * (v - 0.10).powi(2)).exp();
            let lower = (-9.0 * (u - 0.03).powi(2) - 10.0 * (v - 0.96).powi(2)).exp();
            let color = Color32::from_rgb(
                (247.0 - 16.0 * upper - 18.0 * lower) as u8,
                (248.0 - 11.0 * upper - 12.0 * lower) as u8,
                (242.0 - 19.0 * upper - 17.0 * lower) as u8,
            );
            mesh.colored_vertex(rect.lerp_inside(egui::vec2(u, v)), color);
            if x < X && y < Y {
                let a = y * (X + 1) + x;
                mesh.add_triangle(a, a + 1, a + X + 1);
                mesh.add_triangle(a + 1, a + X + 2, a + X + 1);
            }
        }
    }
    ui.painter().add(mesh);
}

pub fn brand(ui: &mut egui::Ui, mark: Option<&egui::TextureHandle>) {
    if let Some(mark) = mark {
        ui.add(egui::Image::new(mark).fit_to_exact_size(egui::vec2(24., 24.)));
    }
    ui.label(display("ENG ACADEMi", 18.).strong());
    let (divider, _) = ui.allocate_exact_size(egui::vec2(12., 18.), egui::Sense::hover());
    ui.painter().vline(
        divider.center().x,
        divider.y_range(),
        Stroke::new(1.0_f32, BORDER),
    );
    ui.label(display("Trunk", 18.));
}
