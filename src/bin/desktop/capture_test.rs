use super::{window_options, Desktop};
use eframe::{egui, App};
use std::{
    env,
    path::PathBuf,
    time::{Duration, Instant},
};
use winit::platform::windows::EventLoopBuilderExtWindows;

/// Observes the real native frame only after normal account and repository loading.
struct Capture {
    app: Desktop,
    output: PathBuf,
    mode: String,
    start: Instant,
    requested: bool,
    ready_since: Option<Instant>,
    saved: bool,
    click: Option<egui::Pos2>,
    corner_stage: u8,
}

/// Look up the live button label and click its screen position.
pub(super) fn button_position(ctx: &egui::Context, label: &str) -> Option<egui::Pos2> {
    matching_label(ctx, |text| text == label)
}

fn matching_label(ctx: &egui::Context, matches: impl Fn(&str) -> bool) -> Option<egui::Pos2> {
    let layers = ctx.memory(|memory| memory.layer_ids().collect::<Vec<_>>());
    ctx.graphics(|graphics| {
        layers
            .into_iter()
            .chain([egui::LayerId::background()])
            .find_map(|id| {
                graphics.get(id)?.all_entries().find_map(|entry| {
                    let egui::Shape::Text(text) = &entry.shape else {
                        return None;
                    };
                    matches(text.galley.job.text.trim())
                        .then(|| text.pos + text.galley.size() * 0.5)
                })
            })
    })
}

impl App for Capture {
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        self.app.clear_color(visuals)
    }

    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        if let Some(pos) = self.click.take() {
            input.events.push(egui::Event::PointerMoved(pos));
            for pressed in [true, false] {
                input.events.push(egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                });
            }
        }
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.app.update(ctx, frame);
        assert!(
            ctx.fonts(|fonts| fonts.has_glyph(&egui::FontId::proportional(13.), '→')),
            "The measurement change arrow must render."
        );
        if self.mode == "narrow" && self.app.reviewed {
            let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            match (self.corner_stage, maximized) {
                (0, false) => {
                    check_window_region(frame, true);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
                    self.corner_stage = 1;
                }
                (1, true) => {
                    check_window_region(frame, false);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                    self.corner_stage = 2;
                }
                (2, false) => {
                    check_window_region(frame, true);
                    self.corner_stage = 3;
                }
                _ => {}
            }
        }
        if let Some(image) = ctx.input(|i| {
            i.raw.events.iter().find_map(|event| match event {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        }) {
            let bytes = image
                .pixels
                .iter()
                .flat_map(|p| p.to_array())
                .collect::<Vec<_>>();
            image::save_buffer(
                &self.output,
                &bytes,
                image.width() as u32,
                image.height() as u32,
                image::ColorType::Rgba8,
            )
            .unwrap();
            self.saved = true;
            if self.mode == "branches" {
                self.click = button_position(ctx, "Compare with current");
            } else if self.mode != "compare" {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
        }
        assert!(
            self.start.elapsed() < Duration::from_secs(35),
            "GUI did not reach capture state: {}",
            self.app.notice
        );
        if self.mode == "branches" && self.saved {
            if self.app.page == super::Page::Compare && self.app.reviewed && self.app.job.is_none()
            {
                assert_eq!(self.app.source, "wide-bore");
                assert!(self
                    .app
                    .changes
                    .iter()
                    .any(|f| f.path == "designs/flange.obj"));
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint_after(Duration::from_millis(35));
            return;
        }
        if self.mode != "welcome" && self.app.signed_in && self.app.job.is_none() {
            if !self.app.ready {
                self.click = button_position(ctx, "Open sample project");
            } else if self.saved {
                if self.app.confirm {
                    self.click = button_position(ctx, "Merge branches");
                } else if self.app.reviewed && self.app.changes.is_empty() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                } else if self.app.reviewed {
                    self.click = button_position(ctx, "Review merge");
                }
            }
        }
        let ready = if matches!(
            self.mode.as_str(),
            "history" | "settings" | "merge-review" | "branches"
        ) {
            if !self.app.ready || self.app.job.is_some() {
                false
            } else {
                match self.mode.as_str() {
                    "branches" if self.app.page != super::Page::Branches => {
                        self.click = button_position(ctx, "Branches");
                        false
                    }
                    "branches" if self.app.branch_selection.as_deref() != Some("ref:wide-bore") => {
                        self.click = button_position(ctx, "wide-bore");
                        false
                    }
                    "branches" => button_position(ctx, "Compare with current").is_some(),
                    "history" if self.app.inspect_text.is_empty() => {
                        self.app.inspect(vec!["log".into()]);
                        false
                    }
                    "history" => button_position(ctx, "Revision history").is_some(),
                    "settings" => {
                        self.app.page = super::Page::Settings;
                        if button_position(ctx, "Save identity").is_some() {
                            true
                        } else {
                            self.click = button_position(ctx, "Commit identity");
                            false
                        }
                    }
                    _ if self.app.confirm => button_position(ctx, "Merge branches").is_some(),
                    _ => {
                        self.click = button_position(ctx, "Review merge");
                        false
                    }
                }
            }
        } else if self.mode == "format-board" {
            if self.app.ready && self.app.job.is_none() && self.app.format_review.is_none() {
                self.click = button_position(ctx, "filter.kicad_pcb");
            }
            let pad = matching_label(ctx, |text| {
                text.starts_with("V1 · Pad 1") && text.contains("→")
            });
            let track = matching_label(ctx, |text| {
                text.starts_with("Track ·") && text.contains("→")
            });
            let side = button_position(ctx, "Side by side");
            let detail = matching_label(ctx, |text| text.starts_with("Target  4.795, 11.855"));
            let blank = side.map(|pos| egui::pos2(ctx.screen_rect().right() - 42., pos.y + 82.));
            let visible = |pos: egui::Pos2| {
                button_position(ctx, "Review merge").is_some_and(|footer| pos.y < footer.y - 16.)
                    && ctx.screen_rect().shrink(12.).contains(pos)
            };
            if self.app.format_review.is_some() && button_position(ctx, "Board layout").is_some() {
                match self.corner_stage {
                    0 if pad.is_some_and(visible) && track.is_some_and(visible) => {
                        self.click = pad;
                        self.corner_stage = 1;
                    }
                    1 if detail.is_some() => {
                        self.click = blank;
                        self.corner_stage = 2;
                    }
                    2 if detail.is_none() && track.is_some_and(visible) => {
                        self.click = track;
                        self.corner_stage = 3;
                    }
                    3 if detail.is_some() => {
                        self.click = blank;
                        self.corner_stage = 4;
                    }
                    _ => {}
                }
            }
            self.corner_stage == 4
                && detail.is_none()
                && pad.is_some_and(visible)
                && track.is_some_and(visible)
        } else if self.mode == "format-vcd" {
            if self.app.format_review.is_some() {
                button_position(ctx, "Waveforms").is_some()
                    && button_position(ctx, "Value change dump").is_some()
            } else {
                if self.app.ready && self.app.job.is_none() {
                    self.click = button_position(ctx, "drive.vcd");
                }
                false
            }
        } else if self.mode.starts_with("cad-") {
            if self.app.cad_review.is_none() {
                if self.app.ready && self.app.job.is_none() {
                    self.click = button_position(ctx, "plate.eacad.json");
                }
                false
            } else if self.mode == "cad-drawing" && button_position(ctx, "Side by side").is_none() {
                self.click = button_position(ctx, "Locate in drawing")
                    .or_else(|| button_position(ctx, "CIRCLE B1 · Bore · Diameter"));
                false
            } else {
                button_position(
                    ctx,
                    if self.mode == "cad-drawing" {
                        "Overlay"
                    } else {
                        "Feature / field"
                    },
                )
                .is_some()
            }
        } else if self.mode.starts_with("csv-") {
            if let Some(book) = &self.app.workbook {
                let want_chart = self.mode == "csv-chart";
                if book.graph == want_chart {
                    true
                } else {
                    self.click = button_position(ctx, if want_chart { "Chart" } else { "Sheets" });
                    false
                }
            } else {
                if self.app.ready && self.app.job.is_none() {
                    self.click = button_position(ctx, "section.csv");
                }
                false
            }
        } else if self.mode != "welcome" {
            if let Some(canvas) = &self.app.canvas {
                let kind = canvas.pair.scenes[0].kind;
                if self.mode.starts_with("schematic") && kind != super::scene::Kind::Circuit {
                    self.click = button_position(ctx, "filter.easim.json");
                    false
                } else if matches!(self.mode.as_str(), "schematic" | "overlay") && !canvas.overlay {
                    self.click = button_position(ctx, "Overlay");
                    false
                } else if matches!(self.mode.as_str(), "schematic" | "overlay")
                    && canvas.selected.is_none()
                {
                    let d = canvas
                        .pair
                        .deltas
                        .first()
                        .expect("The sample must contain a visual difference");
                    self.click = button_position(ctx, &format!("{} · {}", d.label, d.detail));
                    false
                } else {
                    self.app.job.is_none() && self.app.reviewed
                }
            } else {
                false
            }
        } else {
            assert!(
                self.app.root.is_none()
                    && self.app.sample_project.is_none()
                    && self.app.refs.is_empty()
                    && self.app.job.is_none(),
                "Repository opened before authentication"
            );
            !self.app.signed_in && self.start.elapsed() > Duration::from_secs(2)
        };
        let stable = if ready {
            self.ready_since.get_or_insert_with(Instant::now).elapsed()
                >= Duration::from_millis(360)
        } else {
            self.ready_since = None;
            false
        };
        if stable && !self.requested && (self.mode != "narrow" || self.corner_stage == 3) {
            if let Some(canvas) = self
                .app
                .canvas
                .as_ref()
                .filter(|_| self.app.page == super::Page::Compare && !self.app.confirm)
            {
                let review = button_position(ctx, "Review merge").expect("Visible merge action");
                assert!(
                    ctx.screen_rect().shrink(12.).contains(review),
                    "Merge action clipped"
                );
                let diff =
                    button_position(ctx, &format!("Differences   {}", canvas.pair.deltas.len()))
                        .expect("Differences section");
                assert!(
                    diff.y < review.y - 20. && diff.y > 50.,
                    "Overlapping comparison sections"
                );
            }
            self.requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
        ctx.request_repaint_after(Duration::from_millis(35));
    }
}

fn check_window_region(frame: &eframe::Frame, rounded: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Gdi::{
        CreateRectRgn, DeleteObject, GetWindowRgn, PtInRegion,
    };
    let RawWindowHandle::Win32(handle) = frame.window_handle().unwrap().as_raw() else {
        panic!("Windows frame")
    };
    // Sample a copy of this test window's installed OS region, not the framebuffer.
    unsafe {
        let rgn = CreateRectRgn(0, 0, 0, 0);
        assert!(!rgn.is_null());
        let kind = GetWindowRgn(handle.hwnd.get() as _, rgn);
        let includes_corner = PtInRegion(rgn, 0, 0) != 0;
        let includes_content = PtInRegion(rgn, 24, 24) != 0;
        DeleteObject(rgn);
        if rounded {
            assert!(kind > 0 && !includes_corner && includes_content);
        } else {
            assert_eq!(
                kind, 0,
                "Maximized window still has a custom clipping region"
            );
        }
    }
}

#[test]
#[ignore = "Requires a Windows graphics session. Run validation/capture_windows.py."]
fn native_frame() {
    let output = PathBuf::from(env::var_os("TRUNK_CAPTURE_FILE").expect("Capture destination"));
    let initial = PathBuf::from(env::var_os("TRUNK_CAPTURE_PROJECT").expect("Fixture path"));
    let mode = env::var("TRUNK_CAPTURE_VIEW").unwrap();
    let mut options = window_options();
    if mode == "format-board" {
        options.viewport = options.viewport.with_inner_size([1240., 850.]);
    }
    if mode == "narrow" {
        options.viewport = options.viewport.with_inner_size([720., 520.]);
    }
    options.event_loop_builder = Some(Box::new(|builder| {
        builder.with_any_thread(true);
    }));
    eframe::run_native(
        "Trunk • Simulation version control",
        options,
        Box::new(move |cc| {
            Ok(Box::new(Capture {
                app: Desktop::start(
                    &cc.egui_ctx,
                    matches!(mode.as_str(), "welcome" | "format-board").then_some(initial),
                ),
                output,
                mode,
                start: Instant::now(),
                requested: false,
                ready_since: None,
                saved: false,
                click: None,
                corner_stage: 0,
            }))
        }),
    )
    .unwrap();
}
