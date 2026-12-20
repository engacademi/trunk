#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

#[path = "desktop/branches.rs"]
mod branches;
#[path = "desktop/cad.rs"]
mod cad;
#[path = "desktop/cad_view.rs"]
mod cad_view;
#[path = "desktop/canvas.rs"]
mod canvas;
#[path = "desktop/electrical.rs"]
mod electrical;
#[path = "desktop/formats.rs"]
mod formats;
#[path = "desktop/formats_common.rs"]
mod formats_common;
#[path = "desktop/formats_electrical.rs"]
mod formats_electrical;
#[path = "desktop/formats_engineering.rs"]
mod formats_engineering;
#[path = "desktop/preview.rs"]
mod preview;
#[path = "desktop/projects.rs"]
mod projects;
#[path = "desktop/scene.rs"]
mod scene;
#[path = "desktop/schematic.rs"]
mod schematic;
#[path = "desktop/session.rs"]
mod session;
#[path = "desktop/sheets.rs"]
mod sheets;
#[path = "desktop/solid.rs"]
mod solid;
#[path = "desktop/theme.rs"]
mod theme;
#[path = "desktop/website_branches.rs"]
mod website_branches;
#[cfg(windows)]
#[path = "desktop/window.rs"]
mod window;
#[path = "desktop/working.rs"]
mod working;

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
    FormatReview(Box<formats::Review>),
    SavedFile(String),
    BranchMap(branches::LocalMap),
    Website(trunk::projects::Workspace),
    WebsiteFiles(projects::WebsiteFiles),
    Repository {
        message: String,
        root: PathBuf,
        status: Vec<working::File>,
        refs: Vec<Branch>,
        linked: Option<String>,
        conflicts: Option<Vec<String>>,
        failed: bool,
    },
    Inspection(String),
    Compare(Vec<Change>),
    Objects(Box<scene::Pair>),
    Sheets(Box<sheets::Workbook>),
    Cad(Box<cad_view::Review>),
    Preview(Box<[Preview; 2]>),
}
enum View {
    Text(String),
    Image(egui::TextureHandle),
}

#[derive(Default, PartialEq, Eq, Copy, Clone)]
enum Page {
    #[default]
    Compare,
    Branches,
    Worktree,
    Settings,
}

#[derive(Default)]
struct Desktop {
    #[cfg(windows)]
    corners: window::Corners,
    brand_mark: Option<egui::TextureHandle>,
    root: Option<PathBuf>,
    pending_project: Option<PathBuf>,
    sample_project: Option<PathBuf>,
    signed_in: bool,
    home: projects::Projects,
    website: Option<trunk::projects::Workspace>,
    website_branches: website_branches::WebsiteBranches,
    website_files: Option<projects::WebsiteFiles>,
    site_title: Option<String>,
    linked: Option<String>,
    page: Page,
    ready: bool,
    job: Option<Receiver<Job>>,
    refs: Vec<Branch>,
    branch_map: Option<branches::LocalMap>,
    branch_selection: Option<String>,
    site_branch_tab: bool,
    source: String,
    changes: Vec<Change>,
    selected: Option<usize>,
    reviewed: bool,
    previews: Vec<View>,
    canvas: Option<canvas::Canvas>,
    workbook: Option<Box<sheets::Workbook>>,
    format_review: Option<Box<formats::Review>>,
    cad_review: Option<Box<cad_view::Review>>,
    status: Vec<working::File>,
    notice: String,
    show_output: bool,
    notice_expires: Option<Instant>,
    error: bool,
    message: String,
    inspect_text: String,
    history_list: bool,
    inspected_commit: Option<String>,
    discard_path: Option<OsString>,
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
    auth.validate()?;
    let status = working::files(&root)?;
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
        self.canvas = None;
        self.workbook = None;
        self.cad_review = None;
        self.format_review = None;
        self.selected = None;
    }
    fn choose_project(&mut self) {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            self.open(dir);
        }
    }

    fn show_my_projects(&mut self) {
        *self = Self {
            session: std::mem::take(&mut self.session),
            brand_mark: self.brand_mark.take(),
            api: std::mem::take(&mut self.api),
            sample_project: self.sample_project.take(),
            signed_in: true,
            ..Self::default()
        };
    }

    fn open_site_project(&mut self, item: trunk::projects::Project) {
        let Some(auth) = self.session.credential() else {
            return;
        };
        self.site_title = Some(item.title);
        self.website_branches = Default::default();
        self.website = None;
        self.website_files = None;
        let slug = item.slug;
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        self.notice.clear();
        std::thread::spawn(move || {
            let result = trunk::projects::open(&auth, &slug).and_then(|opened| match opened {
                trunk::projects::OpenProject::Local(path) => snapshot(&path, String::new(), &auth),
                trunk::projects::OpenProject::Website(space) => Ok(Update::Website(space)),
            });
            let _ = tx.send(result);
        });
    }

    fn account_menu(&mut self, ui: &mut egui::Ui, busy: bool) {
        let Some(account) = self.session.credential() else {
            return;
        };
        let username = account.username();
        let width = ui.available_width().clamp(120., 209.);
        let response = ui
            .add_sized([width, 38.], egui::Button::new(""))
            .on_hover_text(format!("Account menu · {username}"));
        response.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::WidgetType::Button,
                true,
                format!("Account menu · {username}"),
            )
        });
        let ink = ui.style().interact(&response).fg_stroke.color;
        let mut label = egui::text::LayoutJob::simple_singleline(
            username.to_owned(),
            egui::TextStyle::Button.resolve(ui.style()),
            ink,
        );
        label.wrap = egui::text::TextWrapping::truncate_at_width(response.rect.width() - 68.);
        let galley = ui.painter().layout_job(label);
        let pos = response.rect.left_center() + egui::vec2(42., -galley.size().y / 2.);
        ui.painter().galley(pos, galley, ink);
        let center = response.rect.left_center() + egui::vec2(20., 0.);
        ui.painter()
            .circle_filled(center, 13., Color32::from_rgb(34, 105, 75));
        ui.painter().text(
            center,
            egui::Align2::CENTER_CENTER,
            projects::initials(username),
            egui::FontId::proportional(13.),
            Color32::WHITE,
        );
        let chevron = response.rect.right_center() - egui::vec2(13., 0.);
        ui.painter().add(egui::Shape::line(
            vec![
                chevron + egui::vec2(-3., 1.5),
                chevron - egui::vec2(0., 1.5),
                chevron + egui::vec2(3., 1.5),
            ],
            egui::Stroke::new(1.3_f32, theme::SECONDARY),
        ));
        let id = ui.make_persistent_id("signed-in-account-menu");
        if response.clicked() {
            ui.memory_mut(|m| m.toggle_popup(id));
        }
        egui::popup_above_or_below_widget(
            ui,
            id,
            &response,
            egui::AboveOrBelow::Above,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                ui.set_min_width(width - 12.);
                ui.add_enabled_ui(!busy, |ui| {
                    if ui.button("My projects").clicked() {
                        self.show_my_projects();
                    }
                    if ui.button("Open folder…").clicked() {
                        self.choose_project();
                    }
                    if self.ready {
                        ui.separator();
                        for (label, page) in [
                            ("Compare branches", Page::Compare),
                            ("Working changes", Page::Worktree),
                            ("Branches and settings", Page::Settings),
                        ] {
                            if ui.button(label).clicked() {
                                self.page = page;
                                if page == Page::Compare {
                                    self.refresh();
                                }
                            }
                        }
                        if ui.button("Fetch branches").clicked() {
                            self.run(&["fetch"]);
                        }
                        if ui.button("History").clicked() {
                            self.inspect(vec!["log".into()]);
                        }
                    }
                });
                ui.separator();
                if ui.button("Sign out").clicked() {
                    self.session.sign_out();
                    ui.ctx().request_repaint();
                }
            },
        );
    }

    fn open(&mut self, path: PathBuf) {
        self.website = None;
        self.site_title =
            (Some(&path) == self.sample_project.as_ref()).then(|| "Mounting flange".to_owned());
        self.root = Some(path);
        self.simulator = None;
        self.arguments.clear();
        self.linked = None;
        self.page = Page::Compare;
        self.ready = false;
        self.refs.clear();
        self.branch_selection = None;
        self.branch_map = None;
        self.site_branch_tab = false;
        self.source.clear();
        self.status.clear();
        self.discard_path = None;
        self.inspect_text.clear();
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
        self.canvas = None;
        self.workbook = None;
        self.cad_review = None;
        self.format_review = None;
        let change = self.changes[index].clone();
        self.spawn(move |p| {
            let sides = preview::previews(&p, &change);
            if cad::supported(&change.path) {
                return Ok(Update::Cad(Box::new(cad_view::Review::new(sides))));
            }
            if sides
                .iter()
                .any(|side| matches!(side, Preview::Document(_)))
            {
                return Ok(Update::FormatReview(Box::new(formats::Review::new(sides))));
            }
            if preview::table_format(&change.path) {
                return Ok(Update::Sheets(Box::new(sheets::Workbook::new(sides))));
            }
            let scenes = match sides {
                [Preview::Objects(a), Preview::Objects(b)] => [a, b],
                [Preview::Absent, Preview::Objects(b)] => [
                    scene::Scene {
                        kind: b.kind,
                        objects: Default::default(),
                    },
                    b,
                ],
                [Preview::Objects(a), Preview::Absent] => {
                    let kind = a.kind;
                    [
                        a,
                        scene::Scene {
                            kind,
                            objects: Default::default(),
                        },
                    ]
                }
                rest => return Ok(Update::Preview(Box::new(rest))),
            };
            Ok(Update::Objects(Box::new(scene::Pair::new(scenes))))
        });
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
            Ok(Update::BranchMap(map)) => {
                self.branch_selection = map.initial_selection(self.branch_selection.as_ref());
                self.branch_map = Some(map);
            }
            Ok(Update::Inspection(value)) => {
                self.inspect_text = if value.trim().is_empty() {
                    "No entries.".into()
                } else {
                    value
                };
            }
            Ok(Update::Website(space)) => {
                self.website = Some(space);
                self.error = false;
                self.notice.clear();
            }
            Ok(Update::WebsiteFiles(files)) => {
                self.website_files = Some(files);
                self.error = false;
                self.notice.clear();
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
                self.website = None;
                self.notice_expires = Some(Instant::now() + Duration::from_secs(7));
                self.linked = linked;
                self.error = failed;
                self.conflicts = conflicts;
                self.conflict_index = 0;
                self.confirm_abort = false;
                self.ready = true;
                self.notice = message;
                self.status = status;
                self.branch_map = None;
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
                } else if self.page == Page::Branches && !self.site_branch_tab {
                    self.load_branch_map();
                }
            }
            Ok(Update::Compare(changes)) => {
                self.reviewed = true;
                self.changes = changes;
                if !self.changes.is_empty() {
                    let first = self
                        .changes
                        .iter()
                        .enumerate()
                        .min_by_key(|(_, file)| scene::priority(&file.path))
                        .map(|(i, _)| i)
                        .unwrap_or(0);
                    self.fetch_preview(first);
                }
            }
            Ok(Update::FormatReview(review)) => self.format_review = Some(review),
            Ok(Update::SavedFile(message)) => {
                self.error = false;
                self.notice = message;
                self.notice_expires = Some(Instant::now() + Duration::from_secs(6));
            }
            Ok(Update::Objects(pair)) => self.canvas = Some(canvas::Canvas::new(*pair)),
            Ok(Update::Cad(review)) => self.cad_review = Some(review),
            Ok(Update::Sheets(book)) => {
                self.workbook = Some(book);
            }
            Ok(Update::Preview(sides)) => {
                self.previews = (*sides)
                    .into_iter()
                    .enumerate()
                    .map(|(side, p)| match p {
                        Preview::Note(t) | Preview::Text(t) => View::Text(t),
                        Preview::Absent => View::Text("File absent at this revision".into()),
                        Preview::Objects(_) => View::Text("The other revision could not be displayed as a model. See its error message.".into()),
                        Preview::Document(_) => unreachable!("Format report has its own viewer"),
                        Preview::Cad(_) => unreachable!("CAD pair uses its own viewer"),
                        Preview::Sheet(_) => unreachable!("CSV pair uses its own viewer"),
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

    fn resolve_merge(&mut self, ui: &mut egui::Ui) {
        let Some(files) = &self.conflicts else { return };
        ui.heading("Resolve merge");
        ui.separator();
        let selected = if files.is_empty() {
            ui.label("All conflicts resolved.");
            None
        } else {
            ui.strong(format!("{} unresolved", files.len()));
            ui.label("Edit the file in your project folder, then mark it resolved.");
            egui::ComboBox::from_id_salt("conflicts")
                .width(ui.available_width().clamp(140., 460.))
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
                if ui.add(theme::primary("Mark resolved")).clicked() {
                    self.command(vec!["resolve".into(), "--".into(), file.into()]);
                }
            } else if ui.add(theme::primary("Finish merge")).clicked() {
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
        ui.add_space(3.);
        theme::glass().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.collapsing("Branches", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_branch)
                            .hint_text("Branch name")
                            .desired_width(180.0),
                    );
                    if ui
                        .add_enabled(
                            !self.new_branch.trim().is_empty(),
                            egui::Button::new("Create branch"),
                        )
                        .clicked()
                    {
                        self.command(vec!["branch".into(), self.new_branch.clone().into()]);
                    }
                    if self.source.starts_with("refs/remotes/trunk/")
                        && ui
                            .add_enabled(
                                !self.new_branch.trim().is_empty(),
                                egui::Button::new("Create from fetched source"),
                            )
                            .clicked()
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
            ui.separator();
            ui.collapsing("Project connection", |ui| {
                if let Some(workspace) = self
                    .linked
                    .as_deref()
                    .and_then(trunk::projects::workspace_url)
                {
                    ui.horizontal_wrapped(|ui| {
                        ui.hyperlink_to("Workspace", &workspace);
                        ui.hyperlink_to("Team", format!("{workspace}/team"));
                        ui.hyperlink_to("Activity", format!("{workspace}/activity"));
                    });
                    return;
                }
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.slug)
                            .hint_text("Project slug")
                            .desired_width(180.0),
                    );
                    if ui
                        .add_enabled(
                            !self.slug.trim().is_empty(),
                            egui::Button::new("Link project"),
                        )
                        .clicked()
                    {
                        self.command(vec![
                            "link".into(),
                            self.api.trim().into(),
                            self.slug.trim().into(),
                        ]);
                    }
                });
            });
            ui.separator();
            ui.collapsing("Commit identity", |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.author)
                            .hint_text("Author name")
                            .desired_width(160.0),
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.email)
                            .hint_text("Email")
                            .desired_width(200.),
                    );
                    if ui
                        .add_enabled(
                            !self.author.trim().is_empty() && !self.email.trim().is_empty(),
                            egui::Button::new("Save identity"),
                        )
                        .clicked()
                    {
                        self.command(vec![
                            "identity".into(),
                            self.author.clone().into(),
                            self.email.clone().into(),
                        ]);
                    }
                });
            });
            ui.separator();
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
    if push {
        theme::icon_button(ui, theme::Icon::Push, "Push branch")
    } else {
        theme::icon_button(ui, theme::Icon::Pull, "Pull branch")
    }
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
        1 if label == "Restore" => {
            ui.painter().rect_stroke(
                egui::Rect::from_min_max(a + egui::vec2(2., -1.), b - egui::vec2(0., 2.)),
                0,
                stroke,
                egui::StrokeKind::Inside,
            );
            ui.painter().rect(
                egui::Rect::from_min_max(a + egui::vec2(-1., 2.), b - egui::vec2(2., -1.)),
                0,
                Color32::from_rgb(248, 251, 246),
                stroke,
                egui::StrokeKind::Inside,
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
                ui.painter().hline(
                    ui.max_rect().x_range(),
                    ui.max_rect().bottom(),
                    egui::Stroke::new(1.0_f32, theme::BORDER),
                );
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
        let w = (ctx.screen_rect().width() * 0.19).clamp(172., 244.);
        egui::SidePanel::left("project-files")
            .resizable(false)
            .exact_width(w)
            .show_separator_line(false)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgba_unmultiplied(243, 249, 237, 210))
                    .inner_margin(egui::Margin::symmetric(14, 16)),
            )
            .show(ctx, |ui| {
                let rail = ui.max_rect().expand2(egui::vec2(14., 16.));
                ui.painter().vline(
                    rail.right() - 0.5,
                    rail.y_range(),
                    egui::Stroke::new(1.0_f32, theme::BORDER),
                );
                let root = self.root.as_deref();
                let project = root
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str())
                    .unwrap_or("Projects");
                ui.add(
                    egui::Label::new(theme::display(
                        self.site_title.as_deref().unwrap_or(project),
                        24.,
                    ))
                    .truncate(),
                );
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
                ui.add_space(4.);
                ui.separator();
                ui.add_enabled_ui(!busy, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 3.;
                        ui.spacing_mut().button_padding.x = 4.;
                        let compact = ui.available_width() < 200.;
                        for (page, icon, name) in [
                            (Page::Compare, theme::Icon::Compare, "Compare"),
                            (Page::Worktree, theme::Icon::Changes, "Changes"),
                            (Page::Branches, theme::Icon::Branches, "Branches"),
                        ] {
                            if theme::nav_button(ui, compact, icon, name, self.page == page)
                                .clicked()
                                && self.page != page
                            {
                                if page == Page::Branches {
                                    self.show_branches();
                                } else {
                                    self.page = page;
                                    self.refresh();
                                }
                            }
                        }
                    });
                });
                ui.separator();
                if self.page == Page::Compare {
                    ui.horizontal(|ui| {
                        ui.strong("Changed files");
                        ui.label(
                            RichText::new(self.changes.len().to_string())
                                .small()
                                .color(theme::SECONDARY),
                        );
                    });
                    let max_height = (ui.available_height() - 84.).max(48.);
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, true])
                        .id_salt("file-list")
                        .max_height(max_height)
                        .show(ui, |ui| {
                            for group in ["Designs", "Results"] {
                                if !self.changes.iter().any(|c| file_group(&c.path) == group) {
                                    continue;
                                }
                                ui.add_space(3.);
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
                                    let b = egui::Button::new("")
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
                                    resp.widget_info(|| {
                                        egui::WidgetInfo::labeled(
                                            egui::WidgetType::Button,
                                            !busy,
                                            file,
                                        )
                                    });
                                    let text_rect = egui::Rect::from_min_max(
                                        resp.rect.left_top() + egui::vec2(34., 0.),
                                        resp.rect.right_bottom() - egui::vec2(8., 0.),
                                    );
                                    ui.painter_at(text_rect).text(
                                        text_rect.left_center(),
                                        egui::Align2::LEFT_CENTER,
                                        file,
                                        egui::FontId::proportional(14.),
                                        theme::INK,
                                    );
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
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    let label = self
                        .linked
                        .as_ref()
                        .map(|s| format!("Linked · {s}"))
                        .unwrap_or_else(|| "Local copy".to_owned());
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.;
                        ui.add_enabled_ui(!busy, |ui| {
                            if theme::icon_button(ui, theme::Icon::Settings, "Project settings")
                                .clicked()
                            {
                                self.page = Page::Settings;
                            }
                        });
                        ui.add(
                            egui::Label::new(RichText::new(&label).small().color(theme::SECONDARY))
                                .truncate(),
                        )
                        .on_hover_text(label);
                    });
                    self.account_menu(ui, busy);
                });
            });
    }

    fn transform_source(&mut self, ui: &mut egui::Ui, target: &str) {
        theme::glass()
            .inner_margin(egui::Margin::symmetric(14, 6))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.small("Target");
                    ui.add(egui::Label::new(RichText::new(target).strong()).truncate())
                        .on_hover_text(target);
                    let (icon, _) =
                        ui.allocate_exact_size(egui::vec2(22., 20.), egui::Sense::hover());
                    arrow(ui, icon.center(), egui::vec2(-1., 0.), theme::SECONDARY);
                    ui.small("Source");
                    let old = self.source.clone();
                    egui::ComboBox::from_id_salt("source")
                        .width(ui.available_width().clamp(110., 175.))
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
        let bounds = ui.available_rect_before_wrap();
        let base = self.refs.iter().find(|b| b.current).cloned();
        let source = self.refs.iter().find(|b| b.name == self.source).cloned();
        let mut body = bounds;
        if base.is_some() && source.is_some() {
            let footer = egui::Rect::from_min_max(
                egui::pos2(bounds.left(), bounds.bottom() - 40.),
                bounds.max,
            );
            body.max.y = footer.top() - 8.;
            let mut actions = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(footer)
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            actions.painter().hline(
                footer.x_range(),
                footer.top() - 1.,
                egui::Stroke::new(1.0_f32, theme::BORDER),
            );
            if actions
                .add_enabled(self.reviewed, theme::primary("Review merge"))
                .clicked()
            {
                self.confirm = true;
            }
        }
        let mut content = ui.new_child(egui::UiBuilder::new().max_rect(body));
        egui::ScrollArea::vertical()
            .auto_shrink([false, true])
            .id_salt("compare-workspace")
            .show(&mut content, |ui| {
                ui.spacing_mut().item_spacing.y = 7.;
                ui.horizontal(|ui| {
                    ui.label(
                        theme::display(
                            "Compare branches",
                            if ui.available_width() < 580. {
                                26.
                            } else {
                                32.
                            },
                        )
                        .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if sync_button(ui, true).clicked() {
                            self.run(&["push"]);
                        }
                        if sync_button(ui, false).clicked() {
                            self.run(&["pull"]);
                        }
                    });
                });
                self.transform_source(ui, base.as_ref().map_or("No revision", |b| &b.name));
                if let (Some(base), Some(head), Some(index)) = (&base, &source, self.selected) {
                    let file = self.changes[index].clone();
                    let name = Path::new(&file.path)
                        .file_stem()
                        .and_then(|x| x.to_str())
                        .unwrap_or("Artifact");
                    let name = name
                        .strip_suffix(".eacad")
                        .or_else(|| name.strip_suffix(".eadesign"))
                        .or_else(|| name.strip_suffix(".easim"))
                        .unwrap_or(name);
                    let mut heading = name.chars();
                    let headline = heading
                        .next()
                        .map(|c| c.to_uppercase().to_string() + heading.as_str())
                        .unwrap_or_default();
                    theme::glass()
                        .inner_margin(egui::Margin::symmetric(1, 1))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.;
                            egui::Frame::NONE
                                .inner_margin(egui::Margin::symmetric(14, 5))
                                .show(ui, |ui| {
                                    ui.spacing_mut().interact_size.y = 20.;
                                    ui.horizontal(|ui| {
                                        ui.strong(format!("{headline} preview"));
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.menu_button("Save revision…", |ui| {
                                                    for (branch, blob) in
                                                        [(base, &file.before), (head, &file.after)]
                                                    {
                                                        if blob.bytes().all(|b| b == b'0') {
                                                            continue;
                                                        }
                                                        if ui
                                                            .button(branch_label(&branch.name))
                                                            .clicked()
                                                        {
                                                            ui.close_menu();
                                                            let filename = Path::new(&file.path)
                                                                .file_name()
                                                                .unwrap_or_default()
                                                                .to_string_lossy();
                                                            if let Some(dest) =
                                                                rfd::FileDialog::new()
                                                                    .set_file_name(
                                                                        filename.as_ref(),
                                                                    )
                                                                    .save_file()
                                                            {
                                                                let args = vec![
                                                                    "export-file".into(),
                                                                    branch.id.clone().into(),
                                                                    file.path.clone().into(),
                                                                    "--output".into(),
                                                                    dest.into_os_string(),
                                                                ];
                                                                if let Some(auth) =
                                                                    self.session.credential()
                                                                {
                                                                    self.spawn(move |root| {
                                                                        trunk::execute_with_session(
                                                                            &root,
                                                                            &args,
                                                                            Some(&auth),
                                                                        )
                                                                        .map(Update::SavedFile)
                                                                    });
                                                                }
                                                            }
                                                        }
                                                    }
                                                });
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
                            ui.separator();
                            let remaining = body.bottom() - ui.next_widget_position().y;
                            if let Some(review) = &mut self.cad_review {
                                review.show(
                                    ui,
                                    [
                                        (branch_label(&base.name), &base.id),
                                        (branch_label(&head.name), &head.id),
                                    ],
                                    remaining,
                                );
                                return;
                            }
                            if let Some(report) = &mut self.format_review {
                                report.show(
                                    ui,
                                    [
                                        (branch_label(&base.name), &base.id),
                                        (branch_label(&head.name), &head.id),
                                    ],
                                    (remaining - 130.).clamp(100., 500.),
                                );
                                return;
                            }
                            if let Some(book) = &mut self.workbook {
                                let height = remaining.clamp(240., 720.);
                                book.show(
                                    ui,
                                    [
                                        (branch_label(&base.name), &base.id),
                                        (branch_label(&head.name), &head.id),
                                    ],
                                    height,
                                );
                                return;
                            }
                            if let Some(canvas) = &mut self.canvas {
                                let height = (remaining - 132.).clamp(112., 640.);
                                canvas.show(
                                    ui,
                                    [
                                        (branch_label(&base.name), &base.id),
                                        (branch_label(&head.name), &head.id),
                                    ],
                                    height,
                                );
                                return;
                            }
                            let h = (remaining - 40.).clamp(100., 640.);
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
            });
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
            ui.separator();
            egui::Grid::new("merge-tips")
                .spacing([16., 8.])
                .show(ui, |ui| {
                    for (label, name, revision) in [
                        ("Source", branch_label(&head.name), &head.id),
                        ("Target", base.name.as_str(), &base.id),
                    ] {
                        ui.colored_label(theme::SECONDARY, label);
                        ui.strong(name);
                        ui.monospace(revision.chars().take(8).collect::<String>());
                        ui.end_row();
                    }
                });
            ui.separator();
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
        if signed_in && self.root.is_none() {
            ui.add_space((ui.available_height() * 0.045).clamp(8., 30.));
            ui.vertical_centered(|ui| {
                theme::glass().show(ui, |ui| {
                    let width: f32 = if self.website.is_some() { 820. } else { 640. };
                    ui.set_width(width.min(ui.available_width()));
                    ui.vertical(|ui| {
                        if self.website.is_some() {
                            egui::ScrollArea::vertical()
                                .id_salt("website-overview")
                                .max_height((ui.available_height() - 30.).max(180.))
                                .show(ui, |ui| {
                                    let Some(space) = &self.website else { return };
                                    if ui.link("My projects").clicked() {
                                        self.website = None;
                                        self.website_files = None;
                                        return;
                                    }
                                    match projects::website_workspace(
                                        ui,
                                        space,
                                        self.website_files.as_ref(),
                                    ) {
                                        projects::WebsiteAction::None => (),
                                        projects::WebsiteAction::Branches => {
                                            self.website_files = None
                                        }
                                        projects::WebsiteAction::Retry => {
                                            self.open_site_project(space.project.clone())
                                        }
                                        projects::WebsiteAction::Files(cursors) => {
                                            let Some(account) = self.session.credential() else {
                                                return;
                                            };
                                            let slug = space.project.slug.clone();
                                            let (tx, rx) = mpsc::channel();
                                            self.job = Some(rx);
                                            self.notice.clear();
                                            std::thread::spawn(move || {
                                                let result = trunk::projects::files(
                                                    &account,
                                                    &slug,
                                                    None,
                                                    cursors.last().copied(),
                                                )
                                                .map(|page| {
                                                    Update::WebsiteFiles(projects::WebsiteFiles {
                                                        page,
                                                        cursors,
                                                    })
                                                });
                                                let _ = tx.send(result);
                                            });
                                        }
                                    }
                                    if self.job.is_some() {
                                        ui.spinner();
                                    }
                                    if self.website_files.is_none() {
                                        if let (Some(space), Some(auth)) =
                                            (&self.website, self.session.credential())
                                        {
                                            ui.separator();
                                            self.website_branches.show(
                                                ui,
                                                auth,
                                                &space.project.slug,
                                            );
                                        }
                                    }
                                });
                            return;
                        }
                        if let Some(auth) = self.session.credential() {
                            if let Some(project) = self.home.draw(ui, auth) {
                                self.open_site_project(project);
                            }
                        }
                        ui.separator();
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Open local folder…").clicked() {
                                self.choose_project();
                            }
                            if let Some(sample) = self.sample_project.clone() {
                                if ui.button("Open sample project").clicked() {
                                    self.open(sample);
                                }
                            }
                            if self.job.is_some() {
                                ui.spinner();
                                ui.label("Opening project…");
                            }
                        });
                    });
                });
            });
            return;
        }
        ui.add_space((ui.available_height() * 0.18).clamp(16., 120.));
        ui.vertical_centered(|ui| {
            theme::glass().show(ui, |ui| {
                ui.set_width(415.0_f32.min(ui.available_width()));
                ui.vertical(|ui| {
                    if !signed_in {
                        ui.label(theme::display("Sign in to Eng Academi", 27.).strong());
                        ui.add_space(3.);
                        self.session.draw(ui, &self.api);
                    } else {
                        ui.heading("Initialize a project");
                        if let Some(p) = &self.root {
                            ui.label(p.display().to_string());
                        }
                        ui.horizontal(|ui| {
                            if !self.error && ui.add(theme::primary("Initialize folder")).clicked()
                            {
                                self.run(&["init"]);
                            }
                            if ui.button("Choose folder…").clicked() {
                                self.choose_project();
                            }
                            if ui.link("My projects").clicked() {
                                self.show_my_projects();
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
        .default_width(360.)
        .resizable(false)
        .collapsible(false)
        .show(ctx, |ui| {
            ui.set_max_width((ctx.screen_rect().width() - 60.).clamp(150., 440.));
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

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        #[cfg(windows)]
        self.corners.update(
            _frame,
            ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)),
        );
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
                .and_then(|exe| Some(exe.parent()?.join("examples").join(trunk::SAMPLE_PROJECT)))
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
                let background = ui.interact(
                    ui.max_rect(),
                    ui.id().with("workspace-background"),
                    egui::Sense::click(),
                );
                egui::Frame::NONE
                    .inner_margin(if ui.available_width() < 640. {
                        egui::Margin::symmetric(14, 12)
                    } else {
                        egui::Margin::symmetric(22, 17)
                    })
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
                                        Page::Branches => self.branch_page(ui),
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
                if background.clicked() && self.page == Page::Compare && !self.confirm {
                    if let Some(review) = &mut self.format_review {
                        review.leave_focus();
                    }
                    if let Some(canvas) = &mut self.canvas {
                        canvas.leave_focus();
                    }
                    if let Some(review) = &mut self.cad_review {
                        review.leave_focus();
                    }
                }
            });
        if signed {
            if !self.ready {
                egui::Area::new("home-account-control".into())
                    .anchor(egui::Align2::LEFT_BOTTOM, [16., -12.])
                    .show(ctx, |ui| self.account_menu(ui, busy));
            }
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

#[cfg(all(test, windows, feature = "development-api"))]
#[path = "desktop/project_capture_test.rs"]
mod project_capture_test;

#[cfg(all(test, windows, feature = "development-api"))]
#[path = "desktop/working_test.rs"]
mod working_test;

#[cfg(test)]
#[path = "../../validation/search_interaction.rs"]
mod search_interaction;

#[cfg(test)]
#[test]
fn toolbar_keeps_both_labeled_sync_icons_visible() {
    for width in [720., 1240.] {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut app = Desktop::default();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 520.),
            )),
            ..Default::default()
        };
        let out = ctx.run(input, |ctx| {
            app.sidebar(ctx, false);
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(22, 17)))
                .show(ctx, |ui| app.compare(ui));
        });
        let bounds = |name: &str| {
            out.shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == name => {
                        let rect = egui::Rect::from_min_size(t.pos, t.galley.size());
                        assert!(
                            s.clip_rect.contains_rect(rect),
                            "{name} clipped at width {width}"
                        );
                        Some(rect)
                    }
                    _ => None,
                })
                .unwrap_or_else(|| panic!("{name} missing at width {width}"))
        };
        let title = bounds("Compare branches");
        let pull = bounds("Pull");
        let push = bounds("Push");
        assert!(title.right() < pull.left() && pull.right() < push.left());
        for (caption, direction) in [(pull, 1.), (push, -1.)] {
            assert!(
                out.shapes.iter().any(|s| {
                    let egui::Shape::Path(path) = &s.shape else {
                        return false;
                    };
                    let [left, tip, right] = path.points.as_slice() else {
                        return false;
                    };
                    let gap = caption.left() - right.x;
                    (5. ..=16.).contains(&gap)
                        && left.x < tip.x
                        && tip.x < right.x
                        && (tip.y - right.y) * direction > 0.
                        && (tip.y - caption.center().y).abs() < 8.
                        && path.points.iter().all(|&p| s.clip_rect.contains(p))
                }),
                "Visible {caption:?} arrow missing at width {width}"
            );
        }
    }
}
