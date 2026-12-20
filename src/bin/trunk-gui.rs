#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

#[path = "desktop/preview.rs"]
mod preview;
#[path = "desktop/session.rs"]
mod session;
#[path = "desktop/theme.rs"]
mod theme;

use eframe::egui::{self, Color32, RichText};
use preview::{Branch, Change, Preview};
use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
    time::{Duration, Instant},
};

fn main() -> eframe::Result<()> {
    let initial = std::env::args_os().nth(1).map(PathBuf::from);
    eframe::run_native(
        "Trunk • Simulation version control",
        window_options(),
        Box::new(move |cc| Ok(Box::new(Desktop::start(&cc.egui_ctx, initial)))),
    )
}

fn window_options() -> eframe::NativeOptions {
    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_icon(theme::icon())
            .with_inner_size([1240.0, 720.0])
            .with_min_inner_size([720.0, 520.0]),
        ..Default::default()
    }
}

type Job = Result<Update, String>;
enum Update {
    Repository {
        message: String,
        root: PathBuf,
        status: String,
        refs: Vec<Branch>,
        linked: Option<String>,
        conflicts: Option<Vec<String>>,
        failed: bool,
    },
    Compare(Vec<Change>),
    Preview(Box<[Preview; 2]>),
}
enum View {
    Text(String),
    Image(egui::TextureHandle),
    Trace(preview::Trace),
}

fn chart(
    ui: &mut egui::Ui,
    trace: &preview::Trace,
    other: Option<&preview::Trace>,
    color: Color32,
) {
    let mut limits = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
    for point in trace
        .points
        .iter()
        .chain(other.into_iter().flat_map(|t| &t.points))
    {
        for axis in 0..2 {
            limits[axis][0] = limits[axis][0].min(point[axis]);
            limits[axis][1] = limits[axis][1].max(point[axis]);
        }
    }
    ui.label(format!(
        "{}  ({:.3e} … {:.3e})",
        trace.axes[1], limits[1][0], limits[1][1]
    ));
    let (rect, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), 130.0),
        egui::Sense::hover(),
    );
    let inset = rect.shrink(6.0);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, Color32::from_rgb(236, 243, 240));
    let normalize = |v: f64, range: [f64; 2]| {
        if range[0] == range[1] {
            return 0.5;
        }
        let span = range[1] - range[0];
        if span.is_finite() {
            ((v - range[0]) / span) as f32
        } else {
            ((v / 2.0 - range[0] / 2.0) / (range[1] / 2.0 - range[0] / 2.0)) as f32
        }
    };
    let points = trace
        .points
        .iter()
        .map(|p| {
            egui::pos2(
                inset.left() + normalize(p[0], limits[0]) * inset.width(),
                inset.bottom() - normalize(p[1], limits[1]) * inset.height(),
            )
        })
        .collect();
    painter.add(egui::Shape::line(points, egui::Stroke::new(2.0_f32, color)));
    ui.label(format!(
        "{}  ({:.3e} … {:.3e})",
        trace.axes[0], limits[0][0], limits[0][1]
    ));
}

#[derive(Default, PartialEq, Eq, Copy, Clone)]
enum Page {
    #[default]
    Compare,
    Worktree,
    Settings,
}

#[derive(Default)]
struct Desktop {
    brand_mark: Option<egui::TextureHandle>,
    root: Option<PathBuf>,
    pending_project: Option<PathBuf>,
    sample_project: Option<PathBuf>,
    signed_in: bool,
    linked: Option<String>,
    page: Page,
    ready: bool,
    job: Option<Receiver<Job>>,
    refs: Vec<Branch>,
    source: String,
    changes: Vec<Change>,
    selected: Option<usize>,
    reviewed: bool,
    previews: Vec<View>,
    status: String,
    notice: String,
    show_output: bool,
    notice_expires: Option<Instant>,
    error: bool,
    message: String,
    new_branch: String,
    author: String,
    email: String,
    api: String,
    session: session::Session,
    slug: String,
    simulator: Option<PathBuf>,
    arguments: String,
    confirm: bool,
    conflicts: Option<Vec<String>>,
    conflict_index: usize,
    confirm_abort: bool,
}

fn snapshot(path: &Path, message: String, auth: &trunk::remote::SessionCredential) -> Job {
    refresh_after(path, Ok(message), auth)
}

fn refresh_after(
    path: &Path,
    outcome: Result<String, String>,
    auth: &trunk::remote::SessionCredential,
) -> Job {
    let failed = outcome.is_err();
    let message = outcome.unwrap_or_else(|error| error);
    let root =
        trunk::local::project_root(path).map_err(|e| if failed { message.clone() } else { e })?;
    let status = trunk::execute_with_session(&root, &["status".into()], Some(auth))?;
    Ok(Update::Repository {
        message,
        status,
        refs: preview::branches(&root)?,
        linked: preview::linked_project(&root)?,
        conflicts: preview::unresolved(&root)?,
        root,
        failed,
    })
}

impl Desktop {
    fn start(ctx: &egui::Context, initial: Option<PathBuf>) -> Self {
        Self {
            pending_project: initial,
            api: trunk::account::api_base()
                .map(|u| u.to_string())
                .unwrap_or_default(),
            brand_mark: theme::install(ctx),
            ..Self::default()
        }
    }

    fn spawn(&mut self, task: impl FnOnce(PathBuf) -> Job + Send + 'static) {
        if self.job.is_some() {
            return;
        }
        if let Some(path) = self.root.clone() {
            let (tx, rx) = mpsc::channel();
            self.job = Some(rx);
            std::thread::spawn(move || {
                let _ = tx.send(task(path));
            });
        }
    }
    fn clear_review(&mut self) {
        self.reviewed = false;
        self.confirm = false;
        self.changes.clear();
        self.previews.clear();
        self.selected = None;
    }
    fn choose_project(&mut self) {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            self.open(dir);
        }
    }

    fn open(&mut self, path: PathBuf) {
        self.root = Some(path);
        self.simulator = None;
        self.arguments.clear();
        self.linked = None;
        self.page = Page::Compare;
        self.ready = false;
        self.refs.clear();
        self.source.clear();
        self.status.clear();
        self.notice.clear();
        self.message.clear();
        self.slug.clear();
        self.new_branch.clear();
        self.clear_review();
        self.refresh();
    }
    fn refresh(&mut self) {
        self.clear_review();
        if let Some(auth) = self.session.credential() {
            self.spawn(move |p| snapshot(&p, String::new(), &auth));
        }
    }
    fn begin_compare(&mut self) {
        self.clear_review();
        let Some(base) = self.refs.iter().find(|b| b.current).map(|b| b.id.clone()) else {
            return;
        };
        let Some(head) = self
            .refs
            .iter()
            .find(|b| b.name == self.source)
            .map(|b| b.id.clone())
        else {
            return;
        };
        self.spawn(move |p| Ok(Update::Compare(preview::changes(&p, &base, &head)?)));
    }
    fn command(&mut self, args: Vec<OsString>) {
        self.show_output = args.first().is_some_and(|arg| arg == "log");
        self.clear_review();
        let Some(credential) = self.session.credential() else {
            return;
        };
        self.spawn(move |p| {
            let result = trunk::execute_with_session(&p, &args, Some(&credential));
            refresh_after(&p, result, &credential)
        });
    }
    fn run(&mut self, args: &[&str]) {
        self.command(args.iter().map(OsString::from).collect());
    }
    fn fetch_preview(&mut self, index: usize) {
        self.selected = Some(index);
        self.previews.clear();
        let change = self.changes[index].clone();
        self.spawn(move |p| Ok(Update::Preview(Box::new(preview::previews(&p, &change)))));
    }
    fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.job else { return };
        let update = match job.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(Duration::from_millis(60));
                return;
            }
            Err(_) => Err("Background operation stopped.".into()),
            Ok(value) => value,
        };
        self.job = None;
        match update {
            Err(message) => {
                self.error = true;
                self.notice = message;
                if !self.ready
                    && self.notice == "open an initialized Trunk project or use trunk init"
                {
                    self.error = false;
                    self.notice.clear();
                }
            }
            Ok(Update::Repository {
                message,
                root,
                status,
                refs,
                conflicts,
                linked,
                failed,
            }) => {
                self.root = Some(root);
                self.notice_expires = Some(Instant::now() + Duration::from_secs(7));
                self.linked = linked;
                self.error = failed;
                self.conflicts = conflicts;
                self.conflict_index = 0;
                self.confirm_abort = false;
                self.ready = true;
                self.notice = message;
                self.status = status;
                self.refs = refs;
                if !self
                    .refs
                    .iter()
                    .any(|b| b.name == self.source && !b.current)
                {
                    self.source = self
                        .refs
                        .iter()
                        .find(|b| !b.current)
                        .map(|b| b.name.clone())
                        .unwrap_or_default();
                }
                if self.conflicts.is_none() && self.page == Page::Compare {
                    self.begin_compare();
                }
            }
            Ok(Update::Compare(changes)) => {
                self.reviewed = true;
                self.changes = changes;
                if !self.changes.is_empty() {
                    let first = self
                        .changes
                        .iter()
                        .position(|c| {
                            matches!(
                                Path::new(&c.path).extension().and_then(|x| x.to_str()),
                                Some("png" | "jpg" | "jpeg")
                            )
                        })
                        .unwrap_or(0);
                    self.fetch_preview(first);
                }
            }
            Ok(Update::Preview(sides)) => {
                self.previews = (*sides)
                    .into_iter()
                    .enumerate()
                    .map(|(side, p)| match p {
                        Preview::Note(t) | Preview::Text(t) => View::Text(t),
                        Preview::Trace(t) => View::Trace(t),
                        Preview::Pixels(image) => View::Image(ctx.load_texture(
                            format!("revision-{side}"),
                            image,
                            Default::default(),
                        )),
                    })
                    .collect();
            }
        }
    }

    fn worktree(&mut self, ui: &mut egui::Ui) {
        ui.heading("Working tree");
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.message)
                    .hint_text("Describe this revision")
                    .desired_width(280.0),
            );
            if ui
                .add_enabled(
                    !self.message.trim().is_empty(),
                    theme::primary("Commit changes"),
                )
                .clicked()
            {
                self.command(vec![
                    "commit".into(),
                    "-m".into(),
                    self.message.clone().into(),
                ]);
            }
            if ui.button("Refresh").clicked() {
                self.clear_review();
                self.refresh();
            }
            if ui.button("History").clicked() {
                self.run(&["log"]);
            }
        });
        let changed = self
            .status
            .lines()
            .filter(|line| !line.starts_with("## "))
            .collect::<Vec<_>>();
        if changed.is_empty() {
            ui.label(RichText::new("No uncommitted changes").color(theme::SECONDARY));
        } else {
            let suffix = if changed.len() == 1 { "file" } else { "files" };
            ui.collapsing(format!("{} changed {suffix}", changed.len()), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("status")
                    .max_height(100.0)
                    .show(ui, |ui| {
                        for file in changed {
                            ui.monospace(file);
                        }
                    });
            });
        }
    }
    fn resolve_merge(&mut self, ui: &mut egui::Ui) {
        let Some(files) = &self.conflicts else { return };
        ui.heading("Resolve merge");
        let selected = if files.is_empty() {
            ui.label("All conflicts resolved.");
            None
        } else {
            ui.label(
                "Edit or replace the conflicting file in your project, then mark it resolved.",
            );
            egui::ComboBox::from_id_salt("conflicts")
                .selected_text(&files[self.conflict_index])
                .show_ui(ui, |ui| {
                    for (i, file) in files.iter().enumerate() {
                        ui.selectable_value(&mut self.conflict_index, i, file);
                    }
                });
            Some(files[self.conflict_index].clone())
        };
        ui.horizontal_wrapped(|ui| {
            if let Some(file) = selected {
                if ui.button("Mark resolved").clicked() {
                    self.command(vec!["resolve".into(), "--".into(), file.into()]);
                }
            } else if ui.button("Finish merge").clicked() {
                self.run(&["merge", "--continue"]);
            }
            if ui.button("Abort merge…").clicked() {
                self.confirm_abort = true;
            }
        });
        if self.confirm_abort {
            ui.horizontal_wrapped(|ui| {
                ui.label("Discard conflict edits and return to the previous revision?");
                if ui.button("Abort merge").clicked() {
                    self.run(&["merge", "--abort"]);
                }
                if ui.button("Keep editing").clicked() {
                    self.confirm_abort = false;
                }
            });
        }
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        ui.collapsing("Branches", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.new_branch)
                        .hint_text("Branch name")
                        .desired_width(180.0),
                );
                if ui.button("Create branch").clicked() {
                    self.command(vec!["branch".into(), self.new_branch.clone().into()]);
                }
                if self.source.starts_with("refs/remotes/trunk/")
                    && ui.button("Create from fetched source").clicked()
                {
                    self.command(vec![
                        "branch".into(),
                        self.new_branch.clone().into(),
                        self.source.clone().into(),
                    ]);
                }
                egui::ComboBox::from_id_salt("switch")
                    .selected_text("Switch to…")
                    .show_ui(ui, |ui| {
                        for b in self
                            .refs
                            .clone()
                            .into_iter()
                            .filter(|b| !b.current && !b.remote)
                        {
                            if ui.selectable_label(false, &b.name).clicked() {
                                self.command(vec!["switch".into(), b.name.into()]);
                            }
                        }
                    });
            });
        });
        ui.collapsing("Project connection", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.slug)
                        .hint_text("Project slug")
                        .desired_width(180.0),
                );
                if ui.button("Link project").clicked() {
                    self.command(vec![
                        "link".into(),
                        self.api.trim().into(),
                        self.slug.trim().into(),
                    ]);
                }
            });
        });
        ui.collapsing("Commit identity", |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.author)
                        .hint_text("Author name")
                        .desired_width(160.0),
                );
                ui.add(egui::TextEdit::singleline(&mut self.email).hint_text("Email"));
                if ui.button("Save identity").clicked() {
                    self.command(vec![
                        "identity".into(),
                        self.author.clone().into(),
                        self.email.clone().into(),
                    ]);
                }
            });
        });
        ui.collapsing("Run a simulator", |ui| {
            if ui.button("Choose executable…").clicked() {
                if let Some(p) = rfd::FileDialog::new().pick_file() {
                    self.simulator = Some(p);
                }
            }
            if let Some(path) = self.simulator.clone() {
                ui.label(path.display().to_string());
                ui.add(
                    egui::TextEdit::multiline(&mut self.arguments)
                        .hint_text("One argument per line")
                        .desired_rows(2),
                );
                if ui.button("Run in project folder").clicked() {
                    let mut args = vec!["run".into(), "--".into(), path.into_os_string()];
                    args.extend(self.arguments.lines().map(OsString::from));
                    self.command(args);
                }
            }
        });
    }
}

fn branch_label(name: &str) -> &str {
    name.strip_prefix("refs/remotes/").unwrap_or(name)
}

fn change_label(code: &str) -> &str {
    match code {
        "A" => "Added",
        "D" => "Deleted",
        "M" => "Modified",
        "T" => "Type changed",
        other => other,
    }
}

fn file_group(path: &str) -> &'static str {
    let extension = Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if path
        .split('/')
        .any(|p| matches!(p, "result" | "results" | "outputs"))
        || matches!(
            extension.as_str(),
            "csv" | "raw" | "vcd" | "msh" | "vtu" | "frd" | "xlsx"
        )
    {
        "Results"
    } else {
        "Designs"
    }
}

fn arrow(ui: &egui::Ui, center: egui::Pos2, direction: egui::Vec2, color: Color32) {
    let axis = direction * 5.;
    let tip = center + axis;
    let back = center + direction * 1.;
    let side = egui::vec2(-direction.y, direction.x) * 3.8;
    let stroke = egui::Stroke::new(1.5_f32, color);
    ui.painter().line_segment([center - axis, tip], stroke);
    ui.painter().line_segment([tip, back + side], stroke);
    ui.painter().line_segment([tip, back - side], stroke);
}

fn sync_button(ui: &mut egui::Ui, push: bool) -> egui::Response {
    let (label, dy) = if push { ("Push", -1.) } else { ("Pull", 1.) };
    let response = ui.button(format!("     {label}"));
    arrow(
        ui,
        response.rect.left_center() + egui::vec2(17., 0.),
        egui::vec2(0., dy),
        theme::SECONDARY,
    );
    response
}

fn file_icon(ui: &egui::Ui, rect: egui::Rect, name: &str, result: bool) {
    let painter = ui.painter_at(rect);
    let center = rect.left_center() + egui::vec2(18., 0.);
    let box_rect = egui::Rect::from_center_size(center, egui::vec2(13., 14.));
    let stroke = egui::Stroke::new(1.15_f32, theme::SECONDARY);
    painter.rect_stroke(box_rect, 2, stroke, egui::StrokeKind::Inside);
    let shape = if result {
        vec![
            (-4., 1.),
            (-2., -1.5),
            (0., -1.5),
            (1.5, 1.5),
            (3., 1.5),
            (4., 0.),
        ]
    } else if matches!(name.rsplit('.').next(), Some("png" | "jpeg" | "jpg")) {
        vec![(-4., 3.), (-1., -1.), (1., 1.), (2., 0.), (4., 3.)]
    } else {
        vec![(0., -3.5), (3.5, 0.), (0., 3.5), (-3.5, 0.), (0., -3.5)]
    };
    painter.add(egui::Shape::line(
        shape
            .into_iter()
            .map(|(x, y)| center + egui::vec2(x, y))
            .collect(),
        stroke,
    ));
}

/// Native decorations are replaced by the branded title bar, so hand edge drags
/// back to the OS for standard interactive resizing.
fn resize_edges(ctx: &egui::Context) {
    use egui::{CursorIcon as Cursor, ResizeDirection as Direction};
    let Some((point, pressed)) = ctx.input(|input| {
        if input.viewport().maximized.unwrap_or(false) {
            return None;
        }
        Some((input.pointer.hover_pos()?, input.pointer.primary_pressed()))
    }) else {
        return;
    };
    let bounds = ctx.screen_rect();
    let edge = |v: f32, lo: f32, hi: f32| {
        if v < lo + 5. {
            -1
        } else if v > hi - 5. {
            1
        } else {
            0
        }
    };
    let (direction, cursor) = match (
        edge(point.x, bounds.left(), bounds.right()),
        edge(point.y, bounds.top(), bounds.bottom()),
    ) {
        (-1, -1) => (Direction::NorthWest, Cursor::ResizeNwSe),
        (1, 1) => (Direction::SouthEast, Cursor::ResizeNwSe),
        (-1, 1) => (Direction::SouthWest, Cursor::ResizeNeSw),
        (1, -1) => (Direction::NorthEast, Cursor::ResizeNeSw),
        (-1, 0) => (Direction::West, Cursor::ResizeHorizontal),
        (1, 0) => (Direction::East, Cursor::ResizeHorizontal),
        (0, -1) => (Direction::North, Cursor::ResizeVertical),
        (0, 1) => (Direction::South, Cursor::ResizeVertical),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if pressed {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
    }
}

fn window_button(ui: &mut egui::Ui, label: &str, button: usize) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(44., 40.), egui::Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(
            rect,
            0,
            if button == 2 {
                Color32::from_rgb(245, 213, 208)
            } else {
                Color32::from_rgb(227, 237, 224)
            },
        );
    }
    let center = rect.center().round();
    let stroke = egui::Stroke::new(1.25_f32, Color32::from_rgb(53, 76, 64));
    let a = center - egui::vec2(4.5, 4.5);
    let b = center + egui::vec2(4.5, 4.5);
    match button {
        0 => {
            ui.painter().line_segment(
                [egui::pos2(a.x, center.y), egui::pos2(b.x, center.y)],
                stroke,
            );
        }
        1 => {
            ui.painter().rect_stroke(
                egui::Rect::from_min_max(a, b),
                0,
                stroke,
                egui::StrokeKind::Inside,
            );
        }
        _ => {
            ui.painter().line_segment([a, b], stroke);
            ui.painter()
                .line_segment([egui::pos2(a.x, b.y), egui::pos2(b.x, a.y)], stroke);
        }
    }
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    response.on_hover_text(label)
}

impl Desktop {
    fn titlebar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("window-title")
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(249, 251, 245))
                    .inner_margin(egui::Margin::symmetric(12, 0)),
            )
            .exact_height(44.)
            .show(ctx, |ui| {
                let drag = ui.interact(
                    ui.max_rect(),
                    ui.id().with("window-drag"),
                    egui::Sense::click_and_drag(),
                );
                let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                if drag.double_clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                }
                if drag.drag_started_by(egui::PointerButton::Primary) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                ui.horizontal_centered(|ui| {
                    ui.add_space(5.);
                    theme::brand(ui, self.brand_mark.as_ref());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 0.;
                        if window_button(ui, "Close", 2).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if window_button(ui, if maximized { "Restore" } else { "Maximize" }, 1)
                            .clicked()
                        {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                        }
                        if window_button(ui, "Minimize", 0).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }
                    });
                });
            });
    }

    fn sidebar(&mut self, ctx: &egui::Context, busy: bool) {
        let w = (ctx.screen_rect().width() * 0.19).clamp(178., 250.);
        egui::SidePanel::left("project-files")
            .resizable(false)
            .exact_width(w)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(235, 242, 229))
                    .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(208, 219, 205)))
                    .inner_margin(egui::Margin::symmetric(18, 20)),
            )
            .show(ctx, |ui| {
                let root = self.root.as_deref();
                let project = root
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str())
                    .unwrap_or("Projects");
                ui.add(egui::Label::new(theme::display(project, 24.)).truncate());
                if let Some(path) = root {
                    let raw = path.display().to_string();
                    let full = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
                    let visible = if full.chars().count() > 36 {
                        let first = full.split(std::path::MAIN_SEPARATOR).next().unwrap_or("");
                        format!(
                            "{first}{sep}…{sep}{project}",
                            sep = std::path::MAIN_SEPARATOR
                        )
                    } else {
                        full.to_owned()
                    };
                    ui.add(
                        egui::Label::new(RichText::new(visible).small().color(theme::SECONDARY))
                            .truncate(),
                    )
                    .on_hover_text(full);
                }
                ui.add_space(12.);
                ui.separator();
                ui.add_space(8.);
                ui.horizontal(|ui| {
                    ui.strong("Changed files");
                    ui.label(
                        RichText::new(self.changes.len().to_string())
                            .small()
                            .color(theme::SECONDARY),
                    );
                });
                let max_height = (ui.available_height() - 137.).max(48.);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, true])
                    .id_salt("file-list")
                    .max_height(max_height)
                    .show(ui, |ui| {
                        for group in ["Designs", "Results"] {
                            if !self.changes.iter().any(|c| file_group(&c.path) == group) {
                                continue;
                            }
                            ui.add_space(6.);
                            ui.label(RichText::new(group).small().color(theme::SECONDARY));
                            let mut select = None;
                            for (i, c) in self
                                .changes
                                .iter()
                                .enumerate()
                                .filter(|(_, c)| file_group(&c.path) == group)
                            {
                                let selected = self.selected == Some(i);
                                let file = Path::new(&c.path)
                                    .file_name()
                                    .and_then(|x| x.to_str())
                                    .unwrap_or(&c.path);
                                let b = egui::Button::new(format!("       {file}"))
                                    .truncate()
                                    .fill(if selected {
                                        Color32::from_rgb(222, 237, 216)
                                    } else {
                                        Color32::TRANSPARENT
                                    })
                                    .stroke(egui::Stroke::new(
                                        1.0_f32,
                                        if selected {
                                            Color32::from_rgb(185, 206, 181)
                                        } else {
                                            Color32::TRANSPARENT
                                        },
                                    ))
                                    .min_size(egui::vec2(ui.available_width(), 32.));
                                let resp = ui.add_enabled(!busy, b).on_hover_text(format!(
                                    "{} · {}",
                                    c.path,
                                    change_label(&c.kind)
                                ));
                                file_icon(ui, resp.rect, file, group == "Results");
                                if selected {
                                    ui.painter().rect_filled(
                                        egui::Rect::from_min_size(
                                            resp.rect.left_top() + egui::vec2(1., 6.),
                                            egui::vec2(3., 20.),
                                        ),
                                        2,
                                        Color32::from_rgb(27, 112, 75),
                                    );
                                }
                                if resp.clicked() {
                                    select = Some(i);
                                }
                            }
                            if let Some(i) = select {
                                self.page = Page::Compare;
                                self.fetch_preview(i);
                            }
                        }
                    });
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    let label = self
                        .linked
                        .as_ref()
                        .map(|s| format!("Linked · {s}"))
                        .unwrap_or_else(|| "Local working copy".to_owned());
                    ui.add(
                        egui::Label::new(RichText::new(label).small().color(theme::SECONDARY))
                            .truncate(),
                    );
                    ui.add_enabled_ui(!busy, |ui| {
                        ui.menu_button("Project menu", |ui| {
                            if ui.button("Open project…").clicked() {
                                ui.close_menu();
                                self.choose_project();
                            }
                            if self.ready {
                                for (label, page) in [
                                    ("Compare branches", Page::Compare),
                                    ("Working changes", Page::Worktree),
                                    ("Branches and settings", Page::Settings),
                                ] {
                                    if ui.button(label).clicked() {
                                        ui.close_menu();
                                        self.page = page;
                                        if page == Page::Compare {
                                            self.refresh();
                                        }
                                    }
                                }
                                if ui.button("Fetch branches").clicked() {
                                    ui.close_menu();
                                    self.run(&["fetch"]);
                                }
                                if ui.button("History").clicked() {
                                    ui.close_menu();
                                    self.run(&["log"]);
                                }
                            }
                            ui.separator();
                            if let Some(account) = self.session.credential() {
                                ui.small(account.username());
                            }
                            if ui.button("Sign out").clicked() {
                                ui.close_menu();
                                self.session.sign_out();
                            }
                        });
                    });
                });
            });
    }

    fn transform_source(&mut self, ui: &mut egui::Ui, target: &str) {
        theme::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.small("Checked-out target");
                ui.strong(target);
                let (icon, _) = ui.allocate_exact_size(egui::vec2(22., 20.), egui::Sense::hover());
                arrow(ui, icon.center(), egui::vec2(-1., 0.), theme::SECONDARY);
                ui.small("Compare with");
                let old = self.source.clone();
                egui::ComboBox::from_id_salt("source")
                    .width(175.)
                    .selected_text(if self.source.is_empty() {
                        "Choose branch"
                    } else {
                        branch_label(&self.source)
                    })
                    .show_ui(ui, |ui| {
                        for b in self.refs.iter().filter(|b| !b.current) {
                            ui.selectable_value(
                                &mut self.source,
                                b.name.clone(),
                                branch_label(&b.name),
                            );
                        }
                    });
                if self.source != old {
                    self.begin_compare();
                }
            });
        });
    }

    fn panes(&self, ui: &mut egui::Ui, base: &Branch, source: &Branch, height: f32) {
        let w = (ui.available_width() - 1.) * 0.5;
        let (row, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), height),
            egui::Sense::hover(),
        );
        for (i, branch) in [base, source].iter().enumerate() {
            let x = row.left() + i as f32 * (w + 1.);
            let rect = egui::Rect::from_min_size(egui::pos2(x, row.top()), egui::vec2(w, height));
            let bar = egui::Rect::from_min_size(rect.min, egui::vec2(w, 34.));
            let field = egui::Rect::from_min_max(egui::pos2(x, bar.bottom()), rect.max);
            let paint = ui.painter_at(rect);
            paint.rect_filled(bar, 0, Color32::from_rgb(226, 236, 222));
            paint.rect_filled(field, 0, Color32::from_rgb(246, 249, 243));
            let marker = if i == 0 {
                Color32::from_rgb(132, 121, 174)
            } else {
                Color32::from_rgb(92, 143, 90)
            };
            paint.rect_filled(
                egui::Rect::from_min_size(
                    bar.left_center() + egui::vec2(14., -3.),
                    egui::vec2(7., 7.),
                ),
                1,
                marker,
            );
            let mut labels = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(bar.shrink2(egui::vec2(29., 0.)))
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            labels.small(&branch.id[..8]);
            labels.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(
                    egui::Label::new(RichText::new(branch_label(&branch.name)).strong()).truncate(),
                );
            });
            let inner = field.shrink(12.);
            match self.previews.get(i) {
                Some(View::Image(texture)) => {
                    let mut x = field.left() + 10.;
                    while x < field.right() {
                        let mut y = field.top() + 10.;
                        while y < field.bottom() {
                            paint.circle_filled(
                                egui::pos2(x, y),
                                0.65,
                                Color32::from_rgb(212, 223, 210),
                            );
                            y += 18.;
                        }
                        x += 18.;
                    }
                    let image = texture.size_vec2();
                    let scale = (inner.width() / image.x).min(inner.height() / image.y);
                    paint.image(
                        texture.id(),
                        egui::Rect::from_center_size(inner.center(), image * scale),
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1., 1.)),
                        Color32::WHITE,
                    );
                }
                Some(view) => {
                    let mut body =
                        ui.new_child(egui::UiBuilder::new().id_salt(("side", i)).max_rect(inner));
                    body.set_clip_rect(inner.intersect(ui.clip_rect()));
                    match view {
                        View::Text(t) => {
                            egui::ScrollArea::both().max_height(inner.height()).show(
                                &mut body,
                                |ui| {
                                    ui.monospace(t);
                                },
                            );
                        }
                        View::Trace(t) => {
                            let other = match self.previews.get(1 - i) {
                                Some(View::Trace(o)) if o.axes == t.axes => Some(o),
                                _ => None,
                            };
                            chart(&mut body, t, other, marker);
                        }
                        View::Image(_) => unreachable!(),
                    }
                }
                None => {
                    paint.text(
                        field.center(),
                        egui::Align2::CENTER_CENTER,
                        "Loading preview…",
                        egui::FontId::proportional(14.),
                        theme::SECONDARY,
                    );
                }
            }
        }
    }

    fn compare(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(theme::display("Compare branches", 34.).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if sync_button(ui, true).clicked() {
                    self.run(&["push"]);
                }
                if sync_button(ui, false).clicked() {
                    self.run(&["pull"]);
                }
            });
        });
        ui.add_space(6.);
        let base = self.refs.iter().find(|b| b.current).cloned();
        self.transform_source(ui, base.as_ref().map_or("No revision", |b| &b.name));
        ui.add_space(8.);
        let source = self.refs.iter().find(|b| b.name == self.source).cloned();
        if let (Some(base), Some(head), Some(index)) = (&base, &source, self.selected) {
            let file = &self.changes[index];
            let name = Path::new(&file.path)
                .file_stem()
                .and_then(|x| x.to_str())
                .unwrap_or("Artifact");
            let mut heading = name.chars();
            let headline = heading
                .next()
                .map(|c| c.to_uppercase().to_string() + heading.as_str())
                .unwrap_or_default();
            egui::Frame::NONE
                .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(192, 208, 188)))
                .fill(Color32::from_rgb(254, 255, 252))
                .corner_radius(10)
                .inner_margin(egui::Margin::symmetric(1, 1))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    egui::Frame::NONE
                        .inner_margin(egui::Margin::symmetric(15, 11))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.strong(format!("{headline} preview"));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&file.path)
                                                    .small()
                                                    .color(theme::SECONDARY),
                                            )
                                            .truncate(),
                                        );
                                    },
                                );
                            });
                        });
                    let h = (ui.available_height() - 116.).clamp(150., 640.);
                    self.panes(ui, base, head, h);
                    egui::Frame::NONE
                        .inner_margin(egui::Margin::symmetric(15, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.small(change_label(&file.kind));
                                if let [View::Image(left), View::Image(right)] =
                                    self.previews.as_slice()
                                {
                                    let [lw, lh] = left.size();
                                    let [rw, rh] = right.size();
                                    let size = if left.size() == right.size() {
                                        format!("{lw} × {lh} px")
                                    } else {
                                        format!("{lw} × {lh} to {rw} × {rh} px")
                                    };
                                    ui.small(size);
                                }
                            });
                        });
                });
        } else {
            let msg = if self.job.is_some() {
                "Reading revisions…"
            } else if self.reviewed {
                "Both revisions contain the same files."
            } else if base.is_none() {
                "Commit a revision to begin comparing."
            } else {
                "Create or fetch a second branch to compare."
            };
            theme::card(ui, |ui| {
                ui.label(msg);
            });
        }
        if base.is_some() && source.is_some() {
            ui.add_space(8.);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::TOP), |ui| {
                let review = ui.add_enabled(self.reviewed, theme::primary("Review merge       "));
                arrow(
                    ui,
                    review.rect.right_center() - egui::vec2(17., 0.),
                    egui::vec2(1., 0.),
                    Color32::WHITE,
                );
                if review.clicked() {
                    self.confirm = true;
                }
            });
        }
    }

    fn merge_dialog(&mut self, ctx: &egui::Context) {
        if !self.confirm {
            return;
        }
        let Some(base) = self.refs.iter().find(|b| b.current).cloned() else {
            return;
        };
        let Some(head) = self.refs.iter().find(|b| b.name == self.source).cloned() else {
            return;
        };
        egui::Modal::new(egui::Id::new("merge-confirm")).show(ctx, |ui| {
            ui.set_max_width(410.);
            ui.heading(format!("Merge into {}?", base.name));
            ui.label(format!(
                "{} ({}) into {} ({})",
                branch_label(&head.name),
                &head.id[..8],
                base.name,
                &base.id[..8]
            ));
            ui.horizontal(|ui| {
                if ui.button("Cancel").clicked() {
                    self.confirm = false;
                }
                if ui.add(theme::primary("Merge branches")).clicked() {
                    self.command(vec![
                        "merge".into(),
                        "--reviewed".into(),
                        base.name.into(),
                        base.id.into(),
                        head.name.into(),
                        head.id.into(),
                    ]);
                }
            });
        });
    }

    fn center_card(&mut self, ui: &mut egui::Ui, signed_in: bool) {
        ui.add_space((ui.available_height() * 0.18).clamp(16., 120.));
        ui.vertical_centered(|ui| {
            theme::glass().show(ui, |ui| {
                ui.set_width(415.0_f32.min(ui.available_width()));
                ui.vertical(|ui| {
                    if !signed_in {
                        ui.label(theme::display("Sign in to Eng Academi", 27.).strong());
                        self.session.draw(ui, &self.api);
                    } else {
                        ui.heading(if self.root.is_some() {
                            "Initialize a project"
                        } else {
                            "Open a project"
                        });
                        if let Some(p) = &self.root {
                            ui.label(p.display().to_string());
                        }
                        ui.horizontal(|ui| {
                            if self.root.is_some()
                                && !self.error
                                && ui.add(theme::primary("Initialize folder")).clicked()
                            {
                                self.run(&["init"]);
                            }
                            if ui.button("Choose folder…").clicked() {
                                self.choose_project();
                            }
                            if let Some(sample) = self.sample_project.clone() {
                                if ui.button("Open sample project").clicked() {
                                    self.open(sample);
                                }
                            }
                            if ui.link("Sign out").clicked() {
                                self.session.sign_out();
                            }
                        });
                    }
                });
            });
        });
    }

    fn notice(&mut self, ctx: &egui::Context) {
        if self.notice.trim().is_empty() {
            return;
        }
        if !self.error && !self.show_output {
            if let Some(remaining) = self
                .notice_expires
                .and_then(|expiry| expiry.checked_duration_since(Instant::now()))
            {
                egui::Area::new("command-status".into())
                    .anchor(egui::Align2::CENTER_BOTTOM, [0., -12.])
                    .show(ctx, |ui| {
                        theme::glass().show(ui, |ui| {
                            ui.set_max_width(420.);
                            ui.add(
                                egui::Label::new(
                                    self.notice.trim().lines().next().unwrap_or_default(),
                                )
                                .truncate(),
                            )
                            .on_hover_text(self.notice.trim());
                        });
                    });
                ctx.request_repaint_after(remaining);
            }
            return;
        }
        egui::Window::new(if self.error {
            "Action needs attention"
        } else {
            "Command output"
        })
        .id("command-message".into())
        .anchor(egui::Align2::RIGHT_BOTTOM, [-15., -15.])
        .collapsible(false)
        .show(ctx, |ui| {
            ui.set_max_width(470.);
            egui::ScrollArea::vertical()
                .max_height(160.)
                .show(ui, |ui| {
                    ui.label(self.notice.trim());
                });
            if ui.button("Dismiss").clicked() {
                self.notice.clear();
            }
        });
    }
}
impl eframe::App for Desktop {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::from(Color32::from_rgb(207, 219, 203)).to_array()
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.session.poll(ctx);
        let signed = self.session.credential().is_some();
        if !signed && self.signed_in {
            let session = std::mem::take(&mut self.session);
            let mark = self.brand_mark.take();
            let api = self.api.clone();
            *self = Self {
                session,
                brand_mark: mark,
                api,
                ..Self::default()
            };
        }
        if signed && !self.signed_in {
            self.sample_project = std::env::current_exe()
                .ok()
                .and_then(|exe| Some(exe.parent()?.join("examples").join("Mounting flange")))
                .filter(|path| path.join(".git").is_dir());
        }
        self.signed_in = signed;
        if signed {
            if let Some(path) = self.pending_project.take() {
                self.open(path);
            }
        }
        self.poll(ctx);
        let busy = self.job.is_some();
        self.titlebar(ctx);
        if signed {
            if self.ready {
                self.sidebar(ctx, busy);
            }
            if self.session.credential().is_none() {
                ctx.request_repaint();
                return;
            }
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE)
            .show(ctx, |ui| {
                theme::backdrop(ui);
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(24, 24))
                    .show(ui, |ui| {
                        if !signed || !self.ready {
                            ui.add_enabled_ui(!busy, |ui| self.center_card(ui, signed));
                        } else {
                            ui.add_enabled_ui(!busy, |ui| {
                                if self.conflicts.is_some() {
                                    self.resolve_merge(ui);
                                } else {
                                    match self.page {
                                        Page::Compare => self.compare(ui),
                                        Page::Worktree => {
                                            self.worktree(ui);
                                        }
                                        Page::Settings => {
                                            ui.heading("Project settings");
                                            egui::ScrollArea::vertical()
                                                .show(ui, |ui| self.settings(ui));
                                        }
                                    }
                                }
                            });
                        }
                    });
            });
        if signed {
            self.notice(ctx);
            self.merge_dialog(ctx);
        }
        resize_edges(ctx);
        if self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }
}

#[cfg(all(test, windows, feature = "development-api"))]
#[path = "desktop/capture_test.rs"]
mod capture_test;
