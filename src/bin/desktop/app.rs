//! The window: who is signed in, which project is open, and what is remembered.
use super::{
    background::Load,
    desk::{Ask, Desk, Page, Reach, Wish},
    notice::Toasts,
    pick,
    projects::{Choice, Projects},
    session::{self, Session},
    settings::{Copy, Keeper},
    theme::{self, Mark},
    words,
};
use eframe::egui::{self, vec2, Key, KeyboardShortcut, Modifiers};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use trunk::Kind;

pub struct App {
    mark: Mark,
    keeper: Keeper,
    session: Session,
    projects: Projects,
    desk: Option<Desk>,
    toasts: Toasts,
    help: bool,
    /// The card to sign in covers a project that is open.
    signing_in: bool,
    /// The person wants to work here without an account.
    without_account: bool,
    /// Looks up what a project is called, when only its address is known.
    naming: Load<Result<trunk::projects::Page, trunk::Error>>,
    named: Option<String>,
    /// The system's window for choosing a folder, while it is open.
    picking: Option<pick::Picked>,
    /// A newer Trunk, once the website told of one.
    update: Load<Option<trunk::update::Release>>,
    newer: Option<trunk::update::Release>,
    /// A folder that is no project yet, while the person says whether it becomes one.
    beginning: Option<PathBuf>,
    #[cfg(windows)]
    pub frame: Option<super::on_windows::Frame>,
}

impl App {
    pub fn new(ctx: &egui::Context, folder: Option<PathBuf>) -> Self {
        theme::install(ctx);
        let keeper = Keeper::load();
        if let Some(zoom) = keeper.now.window.zoom {
            ctx.set_zoom_factor(zoom.clamp(0.6, 3.));
        }
        let mut app = Self {
            mark: Mark::load(ctx),
            session: Session::default(),
            projects: Projects::default(),
            desk: None,
            toasts: Toasts::default(),
            help: false,
            signing_in: false,
            without_account: false,
            naming: Load::default(),
            named: None,
            picking: None,
            beginning: None,
            update: Load::default(),
            newer: None,
            keeper,
            #[cfg(windows)]
            frame: None,
        };
        app.update
            .start(ctx, || trunk::update::news(&trunk::Task::quiet()));
        match folder {
            Some(folder) => app.open_folder(ctx, &folder),
            None => {
                let last = app.keeper.now.last.clone();
                if let Some(copy) = last.and_then(|last| {
                    app.keeper
                        .now
                        .copies
                        .iter()
                        .find(|c| c.path == last)
                        .cloned()
                }) {
                    if super::settings::is_copy(&copy.path) {
                        app.open(ctx, copy);
                    }
                }
            }
        }
        app
    }

    fn open(&mut self, ctx: &egui::Context, copy: Copy) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
            "{} · Trunk",
            words::clean(&copy.title)
        )));
        self.desk = Some(Desk::new(copy.path.clone(), copy.title.clone()));
        self.keeper.now.opened(copy);
        self.signing_in = false;
    }

    /// Open the project around a folder. A folder that is none can become one.
    fn open_folder(&mut self, ctx: &egui::Context, folder: &Path) {
        match trunk::Project::open(folder) {
            Ok(project) => {
                let root = project.root().to_owned();
                let slug = project.linked_project().ok().flatten();
                let known = self.keeper.now.copies.iter().find(|c| c.path == root);
                let name = root.file_name().map(|n| n.to_string_lossy().into_owned());
                let title = known
                    .map(|c| c.title.clone())
                    .or(name)
                    .unwrap_or_else(|| "Project".into());
                self.open(
                    ctx,
                    Copy {
                        path: root,
                        title,
                        slug,
                    },
                );
            }
            Err(e) if e.kind() == Kind::NotFound && !folder.join(".git").exists() => {
                let everything =
                    folder.parent().is_none() || std::env::home_dir().as_deref() == Some(folder);
                if everything {
                    self.toasts.problem("Everything on this computer would belong to that project. Make a folder for it first.");
                } else {
                    self.beginning = Some(folder.to_owned());
                }
            }
            Err(e) => self.toasts.problem(session::in_window(&e)),
        }
    }

    /// A folder that is no project yet becomes one only when the person says so.
    fn ask_to_begin(&mut self, ctx: &egui::Context) {
        let Some(folder) = self.beginning.clone() else {
            return;
        };
        let name = folder.file_name().map_or_else(
            || "this folder".into(),
            |n| words::clean(&n.to_string_lossy()),
        );
        let text = "It is no project yet. Trunk will keep versions of everything in it, on this computer. You can connect it to the cloud afterwards.";
        match super::asking::question(
            ctx,
            &format!("Start a project in {name}?"),
            text,
            "Start a project",
            theme::Tone::Primary,
        ) {
            None => return,
            Some(super::asking::Answer::Yes) => self.begin(ctx, &folder),
            Some(super::asking::Answer::No) => {}
        }
        self.beginning = None;
    }

    fn begin(&mut self, ctx: &egui::Context, folder: &Path) {
        match trunk::Project::init(folder) {
            Ok(project) => {
                let root = project.root().to_owned();
                let title = root
                    .file_name()
                    .map_or_else(|| "Project".into(), |n| n.to_string_lossy().into_owned());
                self.open(
                    ctx,
                    Copy {
                        path: root,
                        title,
                        slug: None,
                    },
                );
                self.toasts
                    .say("Trunk keeps versions of this folder from now on.");
            }
            Err(e) => self.toasts.problem(session::in_window(&e)),
        }
    }

    fn pick_folder(&mut self, ctx: &egui::Context) {
        self.picking = Some(pick::folder(ctx, "Open a folder"));
    }

    fn open_picked(&mut self, ctx: &egui::Context) {
        if let Some(choice) = self.picking.as_mut().and_then(|picked| picked.take()) {
            self.picking = None;
            match choice {
                pick::Choice::Path(folder) => self.open_folder(ctx, &folder),
                pick::Choice::NoWindow => self.toasts.problem(pick::NO_WINDOW),
                pick::Choice::Nothing => {}
            }
        }
        // A folder can be dropped on the window, or a file of a project.
        let (over, dropped) = ctx.input(|i| {
            (
                !i.raw.hovered_files.is_empty(),
                i.raw.dropped_files.first().and_then(|f| f.path.clone()),
            )
        });
        if let Some(path) = dropped {
            let folder = if path.is_dir() {
                Some(path.as_path())
            } else {
                path.parent()
            };
            if let Some(folder) = folder {
                self.open_folder(ctx, folder);
            }
        } else if over {
            let front = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("drop"),
            ));
            front.rect_filled(
                ctx.screen_rect(),
                0,
                egui::Color32::from_rgba_unmultiplied(16, 40, 25, 120),
            );
            front.text(
                ctx.screen_rect().center(),
                egui::Align2::CENTER_CENTER,
                "Drop a folder to open it",
                theme::bold(22.),
                egui::Color32::WHITE,
            );
        }
    }

    fn leave(&mut self, ctx: &egui::Context) {
        self.desk = None;
        self.keeper.now.last = None;
        self.projects.cloud.refresh();
        ctx.send_viewport_cmd(egui::ViewportCommand::Title("Trunk".into()));
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let pressed = |modifiers, key| {
            ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(modifiers, key)))
        };
        if pressed(Modifiers::COMMAND, Key::O) {
            self.pick_folder(ctx);
        }
        if pressed(Modifiers::COMMAND, Key::P) && self.desk.is_some() {
            self.leave(ctx);
        }
        let typing = ctx.wants_keyboard_input();
        if !typing
            && ctx.input(|i| {
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Text(t) if t == "?"))
            })
        {
            self.help = !self.help;
        }
        if self.help && pressed(Modifiers::NONE, Key::Escape) {
            self.help = false;
        }
        let Some(desk) = &mut self.desk else { return };
        for (key, page) in [
            (Key::Num1, Page::Home),
            (Key::Num2, Page::History),
            (Key::Num3, Page::Branches),
        ] {
            if pressed(Modifiers::COMMAND, key) {
                desk.page = page;
            }
        }
        if pressed(Modifiers::COMMAND, Key::Enter) {
            desk.ask(Ask::Sync);
        }
        if pressed(Modifiers::NONE, Key::F5) || pressed(Modifiers::COMMAND, Key::R) {
            desk.ask(Ask::CheckNow);
        }
    }

    fn remember_window(&mut self, ctx: &egui::Context) {
        let window = &mut self.keeper.now.window;
        ctx.input(|i| {
            let view = i.viewport();
            let maximized = view.maximized.unwrap_or(false);
            window.maximized = maximized;
            if maximized || view.minimized.unwrap_or(false) || view.fullscreen.unwrap_or(false) {
                return;
            }
            if let Some(inner) = view.inner_rect {
                window.size = Some([inner.width().round(), inner.height().round()]);
            }
            if let Some(outer) = view.outer_rect {
                window.place = Some([outer.left().round(), outer.top().round()]);
            }
        });
        let zoom = ctx.zoom_factor();
        window.zoom = (zoom != 1.).then_some(zoom);
        self.keeper.update(ctx);
    }

    /// A copy that was opened by its folder gets the title that the project has on the website.
    fn name_project(&mut self, ctx: &egui::Context, session: &Arc<trunk::Session>) {
        let Some(desk) = &mut self.desk else { return };
        let Some(slug) = desk.seen.as_ref().and_then(|s| s.linked.clone()) else {
            return;
        };
        if let Some(Ok(page)) = self.naming.answer() {
            if let Some(found) = page.items.into_iter().find(|p| p.slug == slug) {
                desk.title = found.title.clone();
                self.keeper.now.opened(Copy {
                    path: desk.root.clone(),
                    title: found.title.clone(),
                    slug: Some(slug),
                });
                ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!(
                    "{} · Trunk",
                    words::clean(&found.title)
                )));
            }
            return;
        }
        let known = self
            .keeper
            .now
            .copies
            .iter()
            .any(|c| c.path == desk.root && c.slug.as_ref() == Some(&slug));
        let folder = desk
            .root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned());
        if known && folder.as_ref() != Some(&desk.title)
            || self.named.as_ref() == Some(&slug)
            || desk.reach != Reach::Fine
        {
            return;
        }
        self.named = Some(slug.clone());
        let session = session.clone();
        self.naming.start(ctx, move || {
            let quiet = trunk::Task::quiet();
            // Among the newest projects first, and then by the words that addresses are made of.
            let newest = trunk::projects::page(&session, "", false, None, &quiet)?;
            if newest.items.iter().any(|p| p.slug == slug) {
                return Ok(newest);
            }
            trunk::projects::page(&session, &slug.replace('-', " "), false, None, &quiet)
        });
    }

    fn grant(&mut self, ctx: &egui::Context, wish: Wish) {
        match wish {
            Wish::Projects => self.leave(ctx),
            Wish::SignIn => self.signing_in = true,
            Wish::SignOut => {
                self.session.sign_out(ctx);
                self.leave(ctx);
                self.without_account = false;
            }
            Wish::SessionEnded => {
                self.session.ended();
                self.toasts.problem(
                    "Your session has ended. Sign in again. Your work on this computer is safe.",
                );
            }
            Wish::OpenFolder => self.pick_folder(ctx),
            Wish::Help => self.help = true,
        }
    }

    /// The first screen: what Trunk is for, and signing in.
    fn welcome(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ctx, |ui| {
            theme::backdrop(ui, ui.max_rect());
            let area = ui.max_rect();
            let both = area.width() > 900.;
            let width = if both { 880. } else { 420.0_f32.min(area.width() - 32.) };
            let height = 400.0_f32.min(area.height() - 24.);
            let middle = egui::Rect::from_center_size(area.center(), vec2(width, height));
            let card = if both { egui::Rect::from_min_max(egui::pos2(middle.right() - 400., middle.top()), middle.max) } else { middle };
            if both {
                let mut left = super::home::place(ui, egui::Rect::from_min_max(middle.min, egui::pos2(card.left() - 56., middle.bottom())), "about");
                left.add_space(18.);
                left.horizontal(|ui| {
                    let (square, _) = ui.allocate_exact_size(vec2(36., 36.), egui::Sense::hover());
                    self.mark.paint(ui, square);
                    ui.label(theme::strong("Trunk", 30.));
                });
                left.add_space(4.);
                left.label(egui::RichText::new("Your designs on this computer and in the cloud, always comparable.").size(16.).color(theme::SECONDARY));
                left.add_space(10.);
                session::picture(&mut left);
                left.add_space(6.);
                left.label(theme::soft("Push sends your work to the cloud. Pull brings what others changed. Before either, Trunk shows you every difference in circuits, boards, 3D models and results."));
            }
            let mut ui = super::home::place(ui, card, "sign in");
            ui.vertical(|ui| {
                theme::panel().inner_margin(egui::Margin::symmetric(24, 22)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 9.;
                    self.session.card(ui);
                });
                ui.add_space(6.);
                ui.vertical_centered(|ui| {
                    if super::projects::link(ui, "Work on this computer without signing in").clicked() {
                        self.without_account = true;
                    }
                });
            });
        });
    }

    fn choose_project(&mut self, ctx: &egui::Context) {
        let session = self.session.account();
        let mut choice = None;
        egui::TopBottomPanel::top("brand")
            .exact_height(58.)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(egui::Color32::WHITE)
                    .inner_margin(egui::Margin::symmetric(16, 0)),
            )
            .show(ctx, |ui| {
                let line = ui.max_rect().expand2(vec2(16., 0.));
                ui.painter().hline(
                    line.x_range(),
                    line.bottom() - 0.5,
                    egui::Stroke::new(1.0_f32, theme::BORDER),
                );
                ui.horizontal_centered(|ui| {
                    let (square, _) = ui.allocate_exact_size(vec2(28., 28.), egui::Sense::hover());
                    self.mark.paint(ui, square);
                    ui.label(theme::strong("Trunk", 18.));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        match &session {
                            Some(session) => {
                                if theme::button(ui, theme::Tone::Plain, None, "Sign out").clicked()
                                {
                                    choice = Some(Choice::SignOut);
                                }
                                ui.label(theme::soft(words::clean(&session.username())));
                            }
                            None => {
                                if theme::button(ui, theme::Tone::Primary, None, "Sign in")
                                    .clicked()
                                {
                                    choice = Some(Choice::SignIn);
                                }
                            }
                        }
                    });
                });
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ctx, |ui| {
                theme::backdrop(ui, ui.max_rect());
                let side = ((ui.available_width() - 1080.) / 2.).max(16.) as i8;
                egui::Frame::new()
                    .inner_margin(egui::Margin {
                        left: side,
                        right: side,
                        top: 18,
                        bottom: 16,
                    })
                    .show(ui, |ui| {
                        if let Some(chosen) =
                            self.projects
                                .show(ui, session.as_ref(), &mut self.keeper.now)
                        {
                            choice = Some(chosen);
                        }
                    });
            });
        match choice {
            Some(Choice::Open(copy)) => self.open(ctx, copy),
            Some(Choice::OpenFolder) => self.pick_folder(ctx),
            Some(Choice::SignIn) => self.signing_in = true,
            Some(Choice::SignOut) => self.grant(ctx, Wish::SignOut),
            None => {}
        }
    }

    /// One quiet line at the bottom, once a day at most.
    fn tell_of_newer(&mut self, ctx: &egui::Context) {
        if let Some(Ok(newer)) = self.update.take() {
            self.newer = newer;
        }
        let Some(newer) = &self.newer else { return };
        let page = newer
            .notes
            .clone()
            .filter(|page| page.starts_with("https://"))
            .unwrap_or_else(|| "https://www.engacademi.org/trunk".into());
        let words = format!("Trunk {} is here.", words::clean(&newer.version));
        let frame = egui::Frame::new()
            .fill(theme::BAR)
            .inner_margin(egui::Margin::symmetric(16, 2));
        let mut close = false;
        egui::TopBottomPanel::bottom("newer")
            .frame(frame)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(theme::soft(words));
                    if super::projects::link(ui, "See what is new").clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(page));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        close = theme::quiet_icon(ui, theme::Icon::Close, "Not now").clicked();
                    });
                });
            });
        if close {
            self.newer = None;
        }
    }

    fn sign_in_card(&mut self, ctx: &egui::Context) {
        let shown = egui::Modal::new("sign in".into())
            .frame(
                theme::panel()
                    .inner_margin(egui::Margin::symmetric(24, 22))
                    .shadow(theme::shadow()),
            )
            .show(ctx, |ui| {
                ui.set_width(380.0_f32.min(ctx.screen_rect().width() - 60.));
                ui.spacing_mut().item_spacing.y = 9.;
                self.session.card(ui);
                theme::wide_button(ui, theme::Tone::Plain, None, "Not now").clicked()
            });
        if shown.inner || shown.should_close() {
            self.signing_in = false;
        }
    }
}

impl eframe::App for App {
    #[cfg(windows)]
    fn raw_input_hook(&mut self, _: &egui::Context, input: &mut egui::RawInput) {
        if let Some(frame) = &mut self.frame {
            frame.look(&input.events);
        }
    }
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.session.poll(ctx) {
            self.signing_in = false;
            self.projects.cloud.refresh();
        }
        if let Some(copy) = self.projects.poll() {
            self.open(ctx, copy);
        }
        self.open_picked(ctx);
        self.shortcuts(ctx);
        self.ask_to_begin(ctx);
        if self.help {
            super::asking::keys(ctx, &mut self.help);
        }
        self.tell_of_newer(ctx);
        let session = self.session.account();
        if let Some(desk) = &mut self.desk {
            desk.poll(ctx, session.as_ref(), &mut self.toasts);
            match desk.page {
                _ if desk.is_covered(ctx) || self.help || self.signing_in => {}
                Page::Home => desk.compare_keys(ctx),
                Page::History => desk.history_keys(ctx),
                Page::Branches => {}
            }
            desk.show(ctx, &self.mark, session.as_ref());
            desk.act(ctx, session.as_ref(), &mut self.toasts);
            if let Some(wish) = desk.wish.take() {
                self.grant(ctx, wish);
            }
            if let Some(session) = &session {
                self.name_project(ctx, session);
            }
        } else if session.is_none() && !self.without_account && !self.session.is_restoring() {
            self.welcome(ctx);
        } else {
            self.choose_project(ctx);
        }
        if self.signing_in {
            self.sign_in_card(ctx);
        }
        self.toasts.show(ctx);
        self.remember_window(ctx);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.keeper.write();
    }
}
