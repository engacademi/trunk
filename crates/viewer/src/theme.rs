//! The Eng Academi look shared by the desktop application and the viewer: type, colors and small controls. The values
//! are those of the website's project pages.
pub use crate::icons::Icon;
use egui::{
    self, vec2, Color32, FontData, FontFamily, FontId, Pos2, Rect, Response, RichText, Sense,
    Stroke, Ui, WidgetInfo, WidgetType,
};

pub const INK: Color32 = Color32::from_rgb(31, 68, 49);
pub const SECONDARY: Color32 = Color32::from_rgb(85, 107, 94);
pub const EVERGREEN: Color32 = Color32::from_rgb(23, 107, 71);
pub const GREEN: Color32 = Color32::from_rgb(36, 107, 69);
pub const BORDER: Color32 = Color32::from_rgb(207, 220, 205);
pub const LINE: Color32 = Color32::from_rgb(223, 232, 219);
pub const BRAND: Color32 = Color32::from_rgb(23, 51, 31);
/// The bar at the top of a panel, a row under the pointer, and a row that was chosen.
pub const BAR: Color32 = Color32::from_rgb(237, 244, 233);
pub const HOVER: Color32 = Color32::from_rgb(245, 249, 242);
pub const CHOSEN: Color32 = Color32::from_rgb(226, 239, 220);
/// Before and after, or here and in the cloud, wherever two versions are side by side.
pub const BEFORE: Color32 = Color32::from_rgb(115, 73, 170);
pub const AFTER: Color32 = Color32::from_rgb(4, 116, 81);
pub const REMOVED: Color32 = Color32::from_rgb(165, 68, 31);
pub const CAUTION: Color32 = Color32::from_rgb(122, 90, 0);

/// Names and headings.
pub fn semibold() -> FontFamily {
    FontFamily::Name("Podkova SemiBold".into())
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, semibold())
}
pub fn plain(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn strong(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(bold(size)).color(INK)
}
pub fn soft(text: impl Into<String>) -> RichText {
    RichText::new(text).font(plain(12.5)).color(SECONDARY)
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, face) in [
        (
            "Podkova",
            &include_bytes!("../../../assets/brand/Podkova.ttf")[..],
        ),
        (
            "Podkova SemiBold",
            &include_bytes!("../../../assets/brand/Podkova-SemiBold.ttf")[..],
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), FontData::from_static(face).into());
    }
    // The faces that come with egui fill in for signs that the brand face lacks, such as arrows and mathematical
    // symbols. A program can be built without them.
    let known = |names: &[String]| -> Vec<String> {
        let mut found: Vec<String> = names
            .iter()
            .filter(|n| fonts.font_data.contains_key(*n))
            .cloned()
            .collect();
        found.dedup();
        found
    };
    let fallback = known(
        &[
            &fonts.families[&FontFamily::Proportional][..],
            &["Hack".to_owned()],
        ]
        .concat(),
    );
    let mut code = known(&fonts.families[&FontFamily::Monospace]);
    code.push("Podkova".into());
    fonts.families.insert(FontFamily::Monospace, code);
    for (family, first) in [
        (FontFamily::Proportional, "Podkova"),
        (semibold(), "Podkova SemiBold"),
    ] {
        let stack = std::iter::once(first.to_owned())
            .chain(fallback.iter().cloned())
            .collect();
        fonts.families.insert(family, stack);
    }
    ctx.set_fonts(fonts);

    let mut style = (*ctx.style()).clone();
    for (name, font) in [
        (egui::TextStyle::Heading, bold(21.)),
        (egui::TextStyle::Body, plain(14.)),
        (egui::TextStyle::Button, bold(13.5)),
        (egui::TextStyle::Monospace, FontId::monospace(12.)),
        (egui::TextStyle::Small, plain(12.5)),
    ] {
        style.text_styles.insert(name, font);
    }
    style.spacing.item_spacing = vec2(8., 8.);
    style.spacing.button_padding = vec2(12., 7.);
    style.spacing.interact_size.y = 32.;
    style.spacing.menu_margin = egui::Margin::same(7);
    style.spacing.scroll = egui::style::ScrollStyle {
        // Always there where a list goes on, and wider under the pointer.
        dormant_handle_opacity: 0.45,
        active_handle_opacity: 0.7,
        dormant_background_opacity: 0.,
        foreground_color: true,
        ..egui::style::ScrollStyle::thin()
    };
    style.visuals = egui::Visuals::light();
    let v = &mut style.visuals;
    v.panel_fill = Color32::from_rgb(248, 250, 245);
    v.window_fill = Color32::from_rgb(255, 254, 251);
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.window_corner_radius = 12.into();
    v.menu_corner_radius = 11.into();
    v.window_shadow = shadow();
    v.popup_shadow = shadow();
    v.extreme_bg_color = Color32::from_rgb(248, 250, 245);
    v.faint_bg_color = HOVER;
    v.hyperlink_color = GREEN;
    v.error_fg_color = REMOVED;
    v.warn_fg_color = CAUTION;
    v.selection.bg_fill = Color32::from_rgb(204, 230, 199);
    v.selection.stroke = Stroke::new(1.0_f32, Color32::from_rgb(23, 79, 56));
    v.striped = false;
    let edge = Color32::from_rgb(203, 220, 203);
    for (widget, fill, border, text) in [
        (
            &mut v.widgets.noninteractive,
            Color32::from_rgb(248, 250, 245),
            LINE,
            INK,
        ),
        (&mut v.widgets.inactive, Color32::WHITE, edge, INK),
        (
            &mut v.widgets.hovered,
            Color32::from_rgb(244, 249, 241),
            Color32::from_rgb(156, 188, 161),
            INK,
        ),
        (&mut v.widgets.active, CHOSEN, EVERGREEN, BRAND),
        (
            &mut v.widgets.open,
            BAR,
            Color32::from_rgb(156, 188, 161),
            INK,
        ),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = Stroke::new(1.0_f32, border);
        widget.fg_stroke = Stroke::new(1.5_f32, text);
        widget.corner_radius = 9.into();
        widget.expansion = 0.0;
    }
    ctx.set_style(style);
}

pub fn shadow() -> egui::Shadow {
    egui::Shadow {
        offset: [0, 8],
        blur: 22,
        spread: 0,
        color: Color32::from_rgba_unmultiplied(13, 41, 23, 30),
    }
}

/// A white panel, as on the website.
pub fn panel() -> egui::Frame {
    egui::Frame::new()
        .fill(Color32::WHITE)
        .stroke(Stroke::new(1.0_f32, BORDER))
        .corner_radius(12)
        .shadow(egui::Shadow {
            offset: [0, 5],
            blur: 12,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(13, 41, 23, 16),
        })
}

/// One line of text, cut off with an ellipsis where it would pass `width`. `at` is the middle of its left edge.
pub fn line(ui: &Ui, at: Pos2, width: f32, text: &str, font: FontId, color: Color32) -> Rect {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.));
    let galley = ui.painter().layout_job(job);
    let rect = Rect::from_min_size(at - vec2(0., galley.size().y / 2.), galley.size());
    ui.painter().galley(rect.min, galley, color);
    rect
}

pub fn icon(ui: &Ui, square: Rect, icon: Icon, color: Color32) {
    crate::icons::paint(
        ui.painter(),
        square,
        icon,
        color,
        (square.width() * 0.088).max(1.2),
    );
}

/// A ring around whatever the keyboard is on.
pub fn focus_ring(ui: &Ui, response: &Response, radius: u8) {
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.expand(1.),
            radius,
            Stroke::new(2.0_f32, Color32::from_rgb(45, 124, 80)),
            egui::StrokeKind::Outside,
        );
    }
}

/// A square button with an icon. `label` is what it says to people who point at it and to screen readers.
pub fn icon_button(ui: &mut Ui, icon: Icon, label: &str) -> Response {
    icon_choice(ui, icon, label, false)
}

pub fn icon_choice(ui: &mut Ui, icon: Icon, label: &str, chosen: bool) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(32., 32.), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(WidgetType::Button, enabled, chosen, label));
    if ui.is_rect_visible(rect) {
        let look = ui.style().interact_selectable(&response, chosen);
        ui.painter().rect(
            rect.shrink(0.5),
            9,
            look.weak_bg_fill,
            look.bg_stroke,
            egui::StrokeKind::Inside,
        );
        crate::icons::paint(
            ui.painter(),
            Rect::from_center_size(rect.center(), vec2(17., 17.)),
            icon,
            if enabled { INK } else { SECONDARY },
            1.4,
        );
        focus_ring(ui, &response, 10);
    }
    response.on_hover_text(label)
}

/// A button without a frame until somebody points at it: for lists and headings.
pub fn quiet_icon(ui: &mut Ui, icon: Icon, label: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(28., 28.), Sense::click());
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    if ui.is_rect_visible(rect) {
        if response.hovered() || response.is_pointer_button_down_on() {
            ui.painter()
                .rect_filled(rect, 7, Color32::from_rgb(226, 237, 222));
        }
        crate::icons::paint(
            ui.painter(),
            Rect::from_center_size(rect.center(), vec2(16., 16.)),
            icon,
            if response.hovered() { INK } else { SECONDARY },
            1.35,
        );
        focus_ring(ui, &response, 8);
    }
    response.on_hover_text(label)
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Plain,
    Primary,
    /// For what cannot be taken back.
    Danger,
}

/// A button with an icon and words.
pub fn button(ui: &mut Ui, tone: Tone, icon: Option<Icon>, text: &str) -> Response {
    let width = button_width(ui, icon, text);
    let (_, response) = ui.allocate_exact_size(vec2(width, 34.), Sense::click());
    paint_button(ui, response, tone, icon, text)
}

/// The same as wide as the place it is in.
pub fn wide_button(ui: &mut Ui, tone: Tone, icon: Option<Icon>, text: &str) -> Response {
    let (_, response) = ui.allocate_exact_size(vec2(ui.available_width(), 38.), Sense::click());
    paint_button(ui, response, tone, icon, text)
}

pub fn button_width(ui: &Ui, icon: Option<Icon>, text: &str) -> f32 {
    let words = ui
        .painter()
        .layout_no_wrap(text.to_owned(), bold(13.5), INK);
    words.size().x + if icon.is_some() { 49. } else { 26. }
}

fn paint_button(
    ui: &Ui,
    response: Response,
    tone: Tone,
    icon: Option<Icon>,
    text: &str,
) -> Response {
    let rect = response.rect;
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, text));
    if ui.is_rect_visible(rect) {
        let look = ui.style().interact(&response);
        let color = if tone == Tone::Plain {
            INK
        } else {
            Color32::WHITE
        };
        let (fill, edge) = match tone {
            Tone::Plain => (look.weak_bg_fill, look.bg_stroke.color),
            Tone::Primary if response.is_pointer_button_down_on() => {
                (Color32::from_rgb(17, 82, 54), BRAND)
            }
            Tone::Primary if response.hovered() => {
                (Color32::from_rgb(20, 95, 63), Color32::from_rgb(17, 82, 54))
            }
            Tone::Primary => (EVERGREEN, EVERGREEN),
            Tone::Danger if response.hovered() => (
                Color32::from_rgb(138, 52, 20),
                Color32::from_rgb(122, 44, 16),
            ),
            Tone::Danger => (REMOVED, REMOVED),
        };
        ui.painter().rect(
            rect.shrink(0.5),
            9,
            fill,
            Stroke::new(1.0_f32, edge),
            egui::StrokeKind::Inside,
        );
        let space = if icon.is_some() { 23. } else { 0. };
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), bold(13.5), color);
        job.wrap =
            egui::text::TextWrapping::truncate_at_width((rect.width() - space - 20.).max(0.));
        let galley = ui.painter().layout_job(job);
        let mut left = rect.center().x - (galley.size().x + space) / 2.;
        if let Some(icon) = icon {
            let square =
                Rect::from_center_size(Pos2::new(left + 8., rect.center().y), vec2(16., 16.));
            crate::icons::paint(ui.painter(), square, icon, color, 1.5);
            left += space;
        }
        ui.painter().galley(
            Pos2::new(left, rect.center().y - galley.size().y / 2.),
            galley,
            color,
        );
        focus_ring(ui, &response, 10);
    }
    response
}

/// The two versions of something that is compared: what is on the left, and what is on the right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Version {
    Left,
    Right,
}

impl Version {
    pub fn ink(self) -> Color32 {
        [Color32::from_rgb(84, 50, 130), Color32::from_rgb(6, 88, 60)][self as usize]
    }
    pub fn line(self) -> Color32 {
        [BEFORE, AFTER][self as usize]
    }
    pub fn pale(self) -> Color32 {
        [
            Color32::from_rgb(245, 240, 251),
            Color32::from_rgb(233, 246, 236),
        ][self as usize]
    }
    pub fn strong(self) -> Color32 {
        [
            Color32::from_rgb(223, 209, 241),
            Color32::from_rgb(196, 229, 204),
        ][self as usize]
    }
}

/// What the two versions are called.
#[derive(Clone, Copy, Debug)]
pub struct Names<'a> {
    pub title: [&'a str; 2],
    /// What to say about something that only one of them has.
    pub only: [&'a str; 2],
}

/// The names of the two versions above their halves of a comparison.
pub fn pane_titles(ui: &Ui, bar: Rect, names: [&str; 2]) {
    let (left, right) = bar.split_left_right_at_x(bar.center().x);
    for (half, version, name) in [
        (left, Version::Left, names[0]),
        (right, Version::Right, names[1]),
    ] {
        pane_title(ui, half, version, name);
    }
}

pub fn pane_title(ui: &Ui, bar: Rect, version: Version, name: &str) {
    ui.painter().rect_filled(bar, 0, version.pale());
    let dot = Rect::from_center_size(Pos2::new(bar.left() + 16., bar.center().y), vec2(8., 8.));
    ui.painter().rect_filled(dot, 2, version.line());
    line(
        ui,
        Pos2::new(dot.right() + 8., bar.center().y),
        bar.width() - 40.,
        name,
        bold(13.),
        version.ink(),
    );
}

/// A switch at the right end of a row that reacts to clicks.
pub fn toggle(ui: &Ui, row: &Response, on: bool, label: &str) {
    let enabled = ui.is_enabled();
    row.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, enabled, on, label));
    let track = Rect::from_center_size(
        Pos2::new(row.rect.right() - 20., row.rect.center().y),
        vec2(36., 20.),
    );
    let (fill, edge) = if on {
        (EVERGREEN, EVERGREEN)
    } else {
        (
            Color32::from_rgb(214, 224, 212),
            Color32::from_rgb(186, 202, 186),
        )
    };
    ui.painter().rect(
        track,
        10,
        fill,
        Stroke::new(1.0_f32, edge),
        egui::StrokeKind::Inside,
    );
    let knob = if on {
        track.right() - 10.
    } else {
        track.left() + 10.
    };
    ui.painter()
        .circle_filled(Pos2::new(knob, track.center().y), 7., Color32::WHITE);
    focus_ring(ui, row, 8);
}

/// Two or more ways to look at the same thing, one of them chosen.
pub fn switch<T: PartialEq + Copy>(ui: &mut Ui, now: &mut T, choices: &[(T, &str)]) -> bool {
    let galleys: Vec<_> = choices
        .iter()
        .map(|(_, text)| {
            ui.painter()
                .layout_no_wrap((*text).to_owned(), bold(13.), INK)
        })
        .collect();
    let width: f32 = galleys.iter().map(|g| g.size().x + 24.).sum::<f32>() + 6.;
    let (rect, _) = ui.allocate_exact_size(vec2(width, 32.), Sense::hover());
    ui.painter().rect(
        rect.shrink(0.5),
        9,
        BAR,
        Stroke::new(1.0_f32, BORDER),
        egui::StrokeKind::Inside,
    );
    let (mut left, mut changed) = (rect.left() + 3., false);
    for (galley, (value, text)) in galleys.into_iter().zip(choices) {
        let part = Rect::from_min_size(
            Pos2::new(left, rect.top() + 3.),
            vec2(galley.size().x + 24., 26.),
        );
        left = part.right();
        let response = ui.interact(part, ui.id().with(("switch", *text)), Sense::click());
        let (enabled, chosen) = (ui.is_enabled(), now == value);
        response.widget_info(|| {
            WidgetInfo::selected(WidgetType::SelectableLabel, enabled, chosen, *text)
        });
        if chosen {
            ui.painter().rect(
                part,
                7,
                Color32::WHITE,
                Stroke::new(1.0_f32, BORDER),
                egui::StrokeKind::Inside,
            );
        }
        let color = if chosen || response.hovered() {
            INK
        } else {
            SECONDARY
        };
        ui.painter().galley_with_override_text_color(
            part.center() - galley.size() / 2.,
            galley,
            color,
        );
        focus_ring(ui, &response, 8);
        if response.clicked() && !chosen {
            (*now, changed) = (*value, true);
        }
    }
    changed
}
