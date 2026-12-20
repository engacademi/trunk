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
    saved: bool,
    click: Option<egui::Pos2>,
}

/// Look up the live button label and click its screen position.
pub(super) fn button_position(ctx: &egui::Context, label: &str) -> Option<egui::Pos2> {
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
                    (text.galley.job.text.trim() == label)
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
            if self.mode != "compare" {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
        }
        assert!(
            self.start.elapsed() < Duration::from_secs(35),
            "GUI did not reach capture state: {}",
            self.app.notice
        );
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
        let ready = if self.mode != "welcome" {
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
                    self.click = button_position(ctx, &format!("{}     {}", d.label, d.detail));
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
        if ready && !self.requested {
            self.requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
        ctx.request_repaint_after(Duration::from_millis(35));
    }
}

#[test]
#[ignore = "Requires a Windows graphics session. Run validation/capture_windows.py."]
fn native_frame() {
    let output = PathBuf::from(env::var_os("TRUNK_CAPTURE_FILE").expect("Capture destination"));
    let initial = PathBuf::from(env::var_os("TRUNK_CAPTURE_PROJECT").expect("Fixture path"));
    let mode = env::var("TRUNK_CAPTURE_VIEW").unwrap();
    let mut options = window_options();
    options.event_loop_builder = Some(Box::new(|builder| {
        builder.with_any_thread(true);
    }));
    eframe::run_native(
        "Trunk • Simulation version control",
        options,
        Box::new(move |cc| {
            Ok(Box::new(Capture {
                app: Desktop::start(&cc.egui_ctx, (mode == "welcome").then_some(initial)),
                output,
                mode,
                start: Instant::now(),
                requested: false,
                saved: false,
                click: None,
            }))
        }),
    )
    .unwrap();
}
