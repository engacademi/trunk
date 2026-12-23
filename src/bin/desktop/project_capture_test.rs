use super::{capture_test::button_position, window_options, Desktop};
use eframe::{egui, App};
use std::{
    env,
    path::PathBuf,
    time::{Duration, Instant},
};
use winit::platform::windows::EventLoopBuilderExtWindows;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Home,
    Menu,
    OpenWebsite,
    BranchGraph,
    BranchFiles,
    Website,
    Open,
    Workspace,
    WorkspaceMenu,
    SignOut,
    SignedOut,
}

struct Capture {
    app: Desktop,
    start: Instant,
    directory: PathBuf,
    click: Option<egui::Pos2>,
    step: Step,
    saving: bool,
    settled_at: Option<Instant>,
}

impl Capture {
    fn capture_after_animation(&mut self, ctx: &egui::Context) {
        let until = self
            .settled_at
            .get_or_insert_with(|| Instant::now() + Duration::from_millis(400));
        if Instant::now() >= *until {
            self.settled_at = None;
            self.saving = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
    }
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
            self.start.elapsed() < Duration::from_secs(32),
            "Project home capture timed out in {:?}: {}",
            self.step,
            self.app.notice
        );
        if let Some(image) = ctx.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        }) {
            let name = match self.step {
                Step::Home => "native-projects.png",
                Step::Menu => "native-account.png",
                Step::Website => "native-website-workspace.png",
                Step::BranchFiles => "native-website-branches.png",
                Step::WorkspaceMenu => "native-workspace-account.png",
                Step::SignedOut => "native-welcome.png",
                _ => unreachable!(),
            };
            let data: Vec<_> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
            image::save_buffer(
                self.directory.join(name),
                &data,
                image.width() as u32,
                image.height() as u32,
                image::ColorType::Rgba8,
            )
            .unwrap();
            self.saving = false;
            match self.step {
                Step::Home => {
                    self.step = Step::Menu;
                    self.click = button_position(ctx, "ari.lin");
                    assert!(self.click.is_some());
                }
                Step::Menu => {
                    self.click = button_position(ctx, "ari.lin");
                    self.step = Step::OpenWebsite;
                }
                Step::Website => {
                    self.click = button_position(ctx, "My projects");
                    assert!(self.click.is_some());
                    self.step = Step::Open;
                }
                Step::BranchFiles => {
                    self.click = button_position(ctx, "Files");
                    assert!(self.click.is_some());
                    self.step = Step::Website;
                }
                Step::WorkspaceMenu => {
                    self.step = Step::SignOut;
                }
                Step::SignedOut => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
                _ => unreachable!(),
            }
        }
        let visible = |label| button_position(ctx, label).is_some();
        match self.step {
            Step::Home
                if visible("Power converter")
                    && visible("Mounting flange")
                    && visible("ari.lin")
                    && !self.saving =>
            {
                self.capture_after_animation(ctx);
            }
            Step::Menu if visible("Sign out") && visible("Open folder…") && !self.saving => {
                self.capture_after_animation(ctx);
            }
            Step::OpenWebsite if !visible("Sign out") && visible("Power converter") => {
                self.click = button_position(ctx, "Power converter");
                self.step = Step::BranchGraph;
            }
            Step::BranchGraph if visible("switching") && visible("main") => {
                self.click = button_position(ctx, "switching");
                self.step = Step::BranchFiles;
            }
            Step::BranchFiles if visible("switching.easim.json") && !self.saving => {
                self.capture_after_animation(ctx);
            }
            Step::Website
                if visible("Open website workspace")
                    && visible("sweep.csv")
                    && visible("Toolbox")
                    && !self.saving =>
            {
                assert!(self.app.root.is_none() && !self.app.ready);
                assert!(visible("Bench supply qualification"));
                self.capture_after_animation(ctx);
            }
            Step::Open if visible("Mounting flange") && visible("Open") => {
                self.click = button_position(ctx, "Open");
                assert!(self.click.is_some());
                self.step = Step::Workspace;
            }
            Step::Workspace if self.app.ready && self.app.reviewed && self.app.job.is_none() => {
                assert_eq!(self.app.site_title.as_deref(), Some("Mounting flange"));
                self.click = button_position(ctx, "ari.lin");
                assert!(self.click.is_some());
                self.step = Step::WorkspaceMenu;
            }
            Step::WorkspaceMenu
                if visible("My projects")
                    && visible("Sign out")
                    && visible("History")
                    && !self.saving =>
            {
                self.capture_after_animation(ctx);
            }
            Step::SignOut => {
                self.click = button_position(ctx, "Sign out");
                if self.click.is_some() {
                    self.step = Step::SignedOut;
                }
            }
            Step::SignedOut if !self.app.signed_in && visible("Sign up") && !self.saving => {
                assert!(!visible("Power converter") && !visible("ari.lin"));
                self.capture_after_animation(ctx);
            }
            _ => (),
        }
        ctx.request_repaint_after(Duration::from_millis(30));
    }
}

#[test]
#[ignore = "Requires Windows graphics. Run validation/capture_projects.py."]
fn signed_in_home_and_sign_out() {
    let directory = PathBuf::from(env::var_os("TRUNK_PROJECT_CAPTURE_DIR").unwrap());
    let mut options = window_options();
    options.event_loop_builder = Some(Box::new(|builder| {
        builder.with_any_thread(true);
    }));
    eframe::run_native(
        "Trunk",
        options,
        Box::new(move |cc| {
            Ok(Box::new(Capture {
                app: Desktop::start(&cc.egui_ctx, None),
                start: Instant::now(),
                directory,
                click: None,
                step: Step::Home,
                saving: false,
                settled_at: None,
            }))
        }),
    )
    .unwrap();
}
