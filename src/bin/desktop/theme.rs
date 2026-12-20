use eframe::egui::{self, Color32, FontData, FontFamily, FontId, Frame, RichText, Stroke};

pub const INK: Color32 = Color32::from_rgb(23, 51, 31);
pub const SECONDARY: Color32 = Color32::from_rgb(83, 101, 82);
const EVERGREEN: Color32 = Color32::from_rgb(23, 107, 71);
pub const BORDER: Color32 = Color32::from_rgb(198, 213, 199);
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
    // Keep Podkova first for every text style. Use a bundled fallback for
    // mathematical symbols missing from the brand face (e.g. the change arrow).
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for family in [
        FontFamily::Proportional,
        FontFamily::Monospace,
        display_family(),
    ] {
        let stack = fonts
            .families
            .entry(family)
            .or_insert_with(|| fallback.clone());
        stack.insert(0, "Podkova".into());
        if !stack.iter().any(|name| name == "Hack") {
            stack.push("Hack".into());
        }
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

/// Compact toolbar actions share a pointer target, keyboard behavior and spoken name.
#[derive(Clone, Copy)]
pub enum Icon {
    ZoomIn,
    ZoomOut,
    Fit,
    Pull,
    Push,
    Refresh,
    External,
    Previous,
    Next,
    Close,
    Settings,
    Compare,
    Changes,
    Branches,
}

/// Search text, placeholder and caret share one inset. The leading glyph belongs to the input.
pub fn search_field(
    ui: &mut egui::Ui,
    text: &mut String,
    hint: &str,
    width: f32,
) -> egui::Response {
    let padding = egui::Margin {
        left: 36,
        right: 12,
        top: 8,
        bottom: 8,
    };
    let mut response = ui.add(
        egui::TextEdit::singleline(text)
            .hint_text(RichText::new(hint).color(SECONDARY))
            .margin(padding)
            .min_size(egui::vec2(0., 36.))
            .vertical_align(egui::Align::Center)
            .desired_width((width - padding.sum().x).max(24.))
            .char_limit(120),
    );
    // egui 0.31 returns the editable text rectangle; expand it to the painted frame.
    response.rect += padding;
    let lens = egui::pos2(response.rect.left() + 16., response.rect.center().y - 1.);
    let stroke = Stroke::new(1.5_f32, SECONDARY);
    let painter = ui.painter_at(response.rect);
    painter.circle_stroke(lens, 4.5, stroke);
    painter.line_segment(
        [lens + egui::vec2(3.4, 3.4), lens + egui::vec2(7., 7.)],
        stroke,
    );
    response
}

pub fn icon_button(ui: &mut egui::Ui, icon: Icon, label: &str) -> egui::Response {
    icon_action(ui, icon, label, None)
}

pub fn nav_button(
    ui: &mut egui::Ui,
    compact: bool,
    icon: Icon,
    label: &str,
    selected: bool,
) -> egui::Response {
    if compact {
        icon_action(ui, icon, label, Some(selected))
    } else {
        ui.selectable_label(selected, label)
    }
}

fn icon_action(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    selected: Option<bool>,
) -> egui::Response {
    let caption = match icon {
        Icon::Pull => Some("Pull"),
        Icon::Push => Some("Push"),
        _ => None,
    }
    .map(|text| {
        ui.painter().layout_no_wrap(
            text.into(),
            egui::TextStyle::Button.resolve(ui.style()),
            Color32::PLACEHOLDER,
        )
    });
    let padding = ui.spacing().button_padding.x;
    let icon_width = 14.;
    let gap = 7.;
    let width = caption
        .as_ref()
        .map_or(34., |text| padding * 2. + icon_width + gap + text.size().x);
    let response = ui.add(
        egui::Button::new("")
            .selected(selected.unwrap_or(false))
            .corner_radius(7)
            .min_size(egui::vec2(width, 32.)),
    );
    response.widget_info(|| {
        if let Some(active) = selected {
            egui::WidgetInfo::selected(
                egui::WidgetType::SelectableLabel,
                ui.is_enabled(),
                active,
                label,
            )
        } else {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        }
    });
    let painter = ui.painter();
    let color = ui.style().interact(&response).fg_stroke.color;
    let center = if let Some(text) = caption {
        let left = response.rect.left() + padding;
        let mid_y = response.rect.center().y;
        painter.galley(
            egui::pos2(left + icon_width + gap, mid_y - text.size().y / 2.),
            text,
            color,
        );
        egui::pos2(left + icon_width / 2., mid_y)
    } else {
        response.rect.center()
    }
    .round();
    let stroke = Stroke::new(1.6_f32, color);
    let at = |x, y| center + egui::vec2(x, y);
    let line = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(
            points.iter().map(|&(x, y)| at(x, y)).collect(),
            stroke,
        ));
    };
    match icon {
        Icon::ZoomIn | Icon::ZoomOut => {
            painter.circle_stroke(at(-1.5, -1.5), 5., stroke);
            line(&[(2., 2.), (6.5, 6.5)]);
            line(&[(-4., -1.5), (1., -1.5)]);
            if matches!(icon, Icon::ZoomIn) {
                line(&[(-1.5, -4.), (-1.5, 1.)]);
            }
        }
        Icon::Fit => {
            for (x, y) in [(-1., -1.), (-1., 1.), (1., -1.), (1., 1.)] {
                line(&[(x * 2., y * 6.), (x * 6., y * 6.), (x * 6., y * 2.)]);
            }
        }
        Icon::Pull | Icon::Push => {
            let y = if matches!(icon, Icon::Pull) { 1. } else { -1. };
            line(&[(0., -6. * y), (0., 4. * y)]);
            line(&[(-4., 0.), (0., 4. * y), (4., 0.)]);
            line(&[(-6., 5. * y), (-6., 7. * y), (6., 7. * y), (6., 5. * y)]);
        }
        Icon::Refresh => {
            // A clockwise arc ends at the tip of its arrow. Leave the right side open.
            let radius = 7.25;
            let start = 0.62;
            let end = std::f32::consts::TAU - 0.34;
            let rim = |angle: f32| at(radius * angle.cos(), radius * angle.sin());
            let arc = (0..=28)
                .map(|step| rim(start + (end - start) * step as f32 / 28.))
                .collect();
            let stroke = Stroke::new(1.8_f32, color);
            painter.add(egui::Shape::line(arc, stroke));
            let tip = rim(end);
            painter.add(egui::Shape::line(
                vec![tip - egui::vec2(0., 5.8), tip, tip + egui::vec2(-5.8, 0.)],
                stroke,
            ));
        }
        Icon::External => {
            line(&[(0., -4.), (-6., -4.), (-6., 6.), (4., 6.), (4., 0.)]);
            line(&[(-1., 1.), (6., -6.), (1., -6.)]);
            line(&[(6., -6.), (6., -1.)]);
        }
        Icon::Previous | Icon::Next => {
            let x = if matches!(icon, Icon::Next) { 1. } else { -1. };
            line(&[(-2. * x, -5.), (3. * x, 0.), (-2. * x, 5.)]);
        }
        Icon::Close => {
            line(&[(-5., -5.), (5., 5.)]);
            line(&[(-5., 5.), (5., -5.)]);
        }
        Icon::Settings => {
            for (y, x) in [(-4., -2.), (0., 3.), (4., -1.)] {
                line(&[(-7., y), (x - 2., y)]);
                line(&[(x + 2., y), (7., y)]);
                painter.circle_stroke(at(x, y), 1.8, stroke);
            }
        }
        Icon::Compare => {
            line(&[(-7., -5.), (7., -5.), (7., 5.), (-7., 5.), (-7., -5.)]);
            line(&[(0., -5.), (0., 5.)]);
        }
        Icon::Changes => {
            line(&[
                (-5., -7.),
                (1., -7.),
                (5., -3.),
                (5., 7.),
                (-5., 7.),
                (-5., -7.),
            ]);
            line(&[(-2., 0.), (2., 0.)]);
            line(&[(-2., 3.), (2., 3.)]);
        }
        Icon::Branches => {
            line(&[(-4., -4.), (-4., 4.)]);
            line(&[(-4., 2.), (0., 2.), (4., -2.)]);
            for (x, y) in [(-4., -6.), (-4., 6.), (5., -4.)] {
                painter.circle_stroke(at(x, y), 1.9, stroke);
            }
        }
    }
    response.on_hover_text(label)
}

pub fn glass() -> Frame {
    Frame::new()
        .inner_margin(egui::Margin::symmetric(16, 12))
        .fill(Color32::from_rgba_unmultiplied(255, 255, 254, 180))
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(12)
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

#[cfg(test)]
mod search_checks {
    use super::*;
    #[test]
    fn search_text_and_hint_clear_the_icon_at_multiple_scales() {
        for ppp in [1., 1.5, 2.] {
            let ctx = egui::Context::default();
            install(&ctx);
            ctx.set_pixels_per_point(ppp);
            for value in ["", "flux"] {
                let mut query = value.to_string();
                let mut bounds = egui::Rect::NOTHING;
                let output = ctx.run(Default::default(), |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        bounds = search_field(ui, &mut query, "Find a branch", 260.).rect;
                    });
                });
                let expected = if value.is_empty() {
                    "Find a branch"
                } else {
                    value
                };
                let text = output
                    .shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.job.text == expected => Some(t),
                        _ => None,
                    })
                    .unwrap();
                let offset = text.pos.x - bounds.left();
                assert!(
                    (35.0..=37.).contains(&offset),
                    "{ppp}x {expected}: {offset}"
                );
                assert!(
                    (bounds.height() - 36.).abs() < 1.,
                    "{ppp}x {:?}",
                    bounds.size()
                );
                assert!((text.pos.y + text.galley.size().y / 2. - bounds.center().y).abs() < 1.6);
            }
        }
    }
}
