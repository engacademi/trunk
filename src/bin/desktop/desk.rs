//! One project on the screen: looking at it, asking the cloud, and carrying out what the person wants.
use super::{
    background::{Load, Operation, BRIEF, PATIENT},
    branches::Branches,
    compare::Compare,
    file_types::{self, TypesCard},
    history::{Followed, History},
    home::{place, Home},
    notice::{self, Toasts},
    open, pick,
    plan::Plan,
    sayings::Sayings,
    seen::Seen,
    session::in_window,
    sharing::{self, Commit, Done, Order, Step},
    theme::{self, Hue, Icon, Tone},
    watch::{Connection, Now, Watch},
    words,
};
use eframe::egui::{self, pos2, vec2, Color32, Rect, Sense, Stroke, Ui};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use trunk::{cloud, Error, Kind, Project, Session};

/// How often the folder is looked at while the window is in front, and while it is not.
const LOOK: Duration = Duration::from_millis(1_800);
const GLANCE: Duration = Duration::from_secs(8);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Home,
    History,
    Branches,
}

/// Something the person asked for. It happens after the screen was drawn.
#[derive(Clone, Debug)]
pub enum Ask {
    /// What the button says.
    Sync,
    SyncAccepting,
    Commit,
    CommitAll,
    Undo,
    AbortMerge,
    CheckNow,
    ShowFolder(Option<PathBuf>),
    OpenFile(PathBuf),
    /// Look at one commit.
    History(String),
    /// The commits that changed one file.
    FileHistory(Followed),
    /// Save the cloud's version of a file somewhere else.
    SaveCloud(PathBuf),
    /// Save the version that a file had in a commit somewhere else.
    SaveVersion(String, PathBuf),
    /// Put the version that a file had in a commit into the folder.
    Restore(String, PathBuf),
    /// Make a commit that takes another one back.
    Revert(String),
    Discard(Vec<PathBuf>),
    NewBranch(String),
    Change(Step),
    /// Commit everything, and then change the branch.
    CommitAndChange(Step),
    RenameBranch(String, String),
    DeleteBranch(String),
    ChooseProject,
    Connect(trunk::projects::Project),
    /// Write kinds of design as other files, here or in all projects.
    FileTypes(Vec<(trunk_files::Kind, &'static str)>, bool),
    /// Get the program that turns 3D models into STEP files.
    GetConverter,
}

/// Something that cannot be taken back, waiting for a yes.
#[derive(Clone, Debug)]
pub enum Confirm {
    Discard(Vec<PathBuf>),
    Restore(String, PathBuf),
    CommitFirst(Step),
    DeleteBranch(String),
}

/// What only the application can do for the project.
#[derive(Clone, Debug, PartialEq)]
pub enum Wish {
    Projects,
    SignIn,
    SignOut,
    SessionEnded,
    OpenFolder,
    Help,
}

/// How the last question to the cloud went.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Reach {
    #[default]
    Unknown,
    Fine,
    Offline,
    Busy,
    /// The project cannot be used any more, and why.
    Refused(String),
}

/// A version of a file that is saved somewhere else: of a commit, or the cloud's newest.
struct Version {
    revision: Option<String>,
    path: PathBuf,
}

/// One sentence with one button.
pub struct Strip {
    pub text: String,
    pub button: Option<(&'static str, Ask)>,
}

pub struct Desk {
    pub root: PathBuf,
    pub title: String,
    pub seen: Option<Arc<Seen>>,
    /// Why the folder cannot be read.
    broken: Option<String>,
    look: Load<Result<Option<Seen>, Error>>,
    look_at: Instant,
    ask_cloud: Load<Result<Option<Error>, Error>>,
    watch: Watch,
    /// The person wants to know what is new, and the answer is not here yet.
    asked: bool,
    pub reach: Reach,
    pub work: Option<Operation<Done>>,
    /// What an operation did, until the page shows it too.
    settling: Option<String>,
    strip: Option<Strip>,
    pub page: Page,
    sayings: Sayings,
    pub home: Home,
    pub compare: Compare,
    pub history: History,
    pub branches: Branches,
    pub confirm: Option<Confirm>,
    /// Where to save a version of a file, while the person chooses.
    saving: Option<(Version, pick::Picked)>,
    asks: Vec<Ask>,
    pub wish: Option<Wish>,
    /// The card that connects this folder to a project is open.
    pub connecting: bool,
    pub cloud: super::projects::CloudList,
    pub types: TypesCard,
    /// The time that every "ago" on the screen is counted from.
    pub now: i64,
    was_focused: bool,
}

impl Desk {
    pub fn new(root: PathBuf, title: String) -> Self {
        let now = Instant::now();
        Self {
            root,
            title,
            seen: None,
            broken: None,
            look: Load::default(),
            look_at: now,
            ask_cloud: Load::default(),
            watch: Watch::default(),
            asked: false,
            reach: Reach::Unknown,
            work: None,
            settling: None,
            strip: None,
            page: Page::Home,
            sayings: Sayings::default(),
            home: Home::default(),
            compare: Compare::default(),
            history: History::default(),
            branches: Branches::default(),
            confirm: None,
            saving: None,
            asks: Vec::new(),
            wish: None,
            connecting: false,
            cloud: super::projects::CloudList::default(),
            types: TypesCard::default(),
            now: trunk::time::now(),
            was_focused: false,
        }
    }

    /// Something is in front of the page, so keys are not meant for the page.
    pub fn is_covered(&self, ctx: &egui::Context) -> bool {
        self.confirm.is_some()
            || self.types.open
            || self.connecting
            || ctx.memory(|m| m.any_popup_open())
    }

    pub fn ask(&mut self, ask: Ask) {
        self.asks.push(ask);
    }

    pub fn poll(
        &mut self,
        ctx: &egui::Context,
        session: Option<&Arc<Session>>,
        toasts: &mut Toasts,
    ) {
        self.now = trunk::time::now();
        let focused = ctx.input(|i| i.focused);
        if focused && !self.was_focused {
            // Back from KiCad or the browser: show the change now, and not with the next look.
            self.look_at = Instant::now();
        }
        self.was_focused = focused;
        let look = self.look.answer();
        let new = matches!(look, Some(Ok(Some(_))));
        if look.is_some() {
            // The page shows what the last operation did, so its words can go with it.
            if let Some(words) = self.settling.take() {
                toasts.say(words);
            }
        }
        match look {
            Some(Ok(Some(seen))) => {
                self.home.follow(&seen);
                self.broken = None;
                self.seen = Some(Arc::new(seen));
            }
            Some(Err(e)) => self.broken = Some(in_window(&e)),
            Some(Ok(None)) | None => {}
        }
        if let Some(seen) = &mut self.seen {
            self.sayings.follow(ctx, &self.root, seen, new);
        }
        if let Some(answer) = self.ask_cloud.answer() {
            self.heard(answer);
        }
        if let Some(answer) = self.work.as_mut().and_then(Operation::answer) {
            let notes = self
                .work
                .take()
                .map(|work| work.notes())
                .unwrap_or_default();
            self.finished(answer, notes, toasts);
        }
        self.save_picked(ctx, toasts);
        if self.work.is_none() {
            self.keep_looking(ctx, session, focused);
        }
    }

    fn keep_looking(&mut self, ctx: &egui::Context, session: Option<&Arc<Session>>, focused: bool) {
        let now = Instant::now();
        if !self.look.running() && now >= self.look_at {
            let (root, known) = (self.root.clone(), self.seen.as_ref().map(|s| s.mark()));
            self.look.start(ctx, move || Seen::read(&root, known));
            self.look_at = now + if focused { LOOK } else { GLANCE };
        }
        let linked = self.seen.as_ref().is_some_and(|s| s.linked.is_some());
        let state = Now {
            root: &self.root,
            session: session.filter(|_| linked),
            focused,
            shown: self
                .seen
                .as_ref()
                .and_then(|s| Some(s.beside.as_ref()?.version)),
        };
        if self.settling.is_none() && !self.ask_cloud.running() && self.watch.tick(ctx, &state) {
            if let Some(session) = state.session.cloned() {
                let root = self.root.clone();
                self.ask_cloud.start(ctx, move || {
                    cloud::refresh(&Project::open(&root)?, Ok(&session), &trunk::Task::quiet())
                });
            }
        }
        ctx.request_repaint_after(self.look_at.saturating_duration_since(now));
    }

    fn heard(&mut self, answer: Result<Option<Error>, Error>) {
        let error = match answer {
            Ok(None) => None,
            Ok(Some(e)) | Err(e) => Some(e),
        };
        self.reach = match error {
            None => Reach::Fine,
            Some(e) => match e.kind() {
                Kind::Offline => Reach::Offline,
                Kind::Busy => Reach::Busy,
                Kind::SignIn => {
                    self.wish = Some(Wish::SessionEnded);
                    Reach::Unknown
                }
                _ => Reach::Refused(in_window(&e)),
            },
        };
        self.watch
            .asked(!matches!(self.reach, Reach::Offline | Reach::Busy));
        self.asked = false;
        self.look_at = Instant::now();
    }

    fn finished(&mut self, answer: Result<Done, Error>, notes: Vec<String>, toasts: &mut Toasts) {
        // An older look would show the page as it was before.
        (self.look, self.look_at) = (Load::default(), Instant::now());
        self.types.stale = true;
        for note in notes {
            toasts.say(note);
        }
        match answer {
            Ok(Done {
                refused: Some(step),
                ..
            }) => self.confirm = Some(Confirm::CommitFirst(step)),
            Ok(done) => {
                match done.cloud {
                    Some(true) => self.reach = Reach::Fine,
                    Some(false) => self.reach = Reach::Offline,
                    None => {}
                }
                self.strip = None;
                self.home.message.clear();
                self.home.left_out.clear();
                if done.undecided {
                    (self.page, self.compare.path) = (Page::Home, None);
                } else {
                    self.home.keep.clear();
                }
                self.settling = Some(done.words);
            }
            Err(e) => self.trouble(&e, toasts),
        }
    }

    /// Say what went wrong in one sentence, with the one button that helps.
    fn trouble(&mut self, e: &Error, toasts: &mut Toasts) {
        let text = in_window(e);
        let button = match e.kind() {
            Kind::Cancelled => return toasts.say("Stopped."),
            _ if self.types.open => {
                let next = if e.kind() == Kind::Conflict {
                    " Commit your changes first, and then choose again."
                } else {
                    ""
                };
                self.types.problem = Some(text + next);
                return;
            }
            Kind::Offline => {
                self.reach = Reach::Offline;
                return toasts.problem(
                    "The cloud cannot be reached. Your work waits here until you are online.",
                );
            }
            Kind::SignIn => {
                self.wish = Some(Wish::SessionEnded);
                return;
            }
            Kind::Conflict if e.code() == Some("gives_up") => {
                Some(("Go on anyway", Ask::SyncAccepting))
            }
            Kind::Conflict if !e.files().is_empty() => Some(("Commit everything", Ask::CommitAll)),
            Kind::Forbidden | Kind::NeedsGit | Kind::Usage => None,
            _ => Some(("Try again", Ask::Sync)),
        };
        self.strip = Some(Strip { text, button });
    }

    /// Do what was asked for while the screen was drawn.
    pub fn act(
        &mut self,
        ctx: &egui::Context,
        session: Option<&Arc<Session>>,
        toasts: &mut Toasts,
    ) {
        for ask in std::mem::take(&mut self.asks) {
            let done = match ask {
                Ask::Sync => self.sync(ctx, session, false),
                Ask::SyncAccepting => self.sync(ctx, session, true),
                Ask::Commit => self.commit(ctx),
                Ask::CommitAll => {
                    self.home.left_out.clear();
                    self.commit(ctx)
                }
                Ask::Undo => self.change(ctx, "Taking the commit back", |project, task| {
                    let last = project.undo(task)?;
                    let rest = if last.kept {
                        "Its files are not committed any more."
                    } else {
                        "The files are as they were before."
                    };
                    Ok(format!(
                        "Took back \u{201c}{}\u{201d}. {rest}",
                        words::clean(&last.subject)
                    ))
                }),
                Ask::AbortMerge => self.change(ctx, "Going back", |project, _| {
                    project.abort_merge()?;
                    Ok("Everything is as it was before the pull.".into())
                }),
                Ask::CheckNow => {
                    self.watch.hurry();
                    self.asked = session.is_some();
                    self.reach = Reach::Unknown;
                    self.look_at = Instant::now();
                    Ok(())
                }
                Ask::ShowFolder(path) => open::folder(&self.root, path.as_deref()),
                Ask::OpenFile(path) => open::file(&self.root, &path),
                Ask::History(commit) => {
                    self.history.look_at(commit);
                    self.page = Page::History;
                    Ok(())
                }
                Ask::FileHistory(file) => {
                    self.history.follow_file(file);
                    self.page = Page::History;
                    Ok(())
                }
                Ask::SaveCloud(path) => self.save_as(
                    ctx,
                    Version {
                        revision: None,
                        path,
                    },
                ),
                Ask::SaveVersion(revision, path) => self.save_as(
                    ctx,
                    Version {
                        revision: Some(revision),
                        path,
                    },
                ),
                Ask::Restore(revision, path) => self.change(ctx, "Restoring", move |project, _| {
                    let (name, _) = words::split(&path);
                    let before = project.contents(&path, cloud::Which::Working)?;
                    project.restore(Some(&revision), std::slice::from_ref(&path))?;
                    let same = before == project.contents(&path, cloud::Which::Working)?;
                    Ok(if same {
                        format!("{name} is like this already.")
                    } else {
                        format!("{name} is as it was then. Commit it to keep it that way.")
                    })
                }),
                Ask::Revert(revision) => {
                    self.change(ctx, "Reversing the commit", move |project, task| {
                        let done = project.revert(&revision, task)?;
                        Ok(format!(
                            "Reversed \u{201c}{}\u{201d} with a new commit.",
                            words::subject(&done.subject)
                        ))
                    })
                }
                Ask::NewBranch(name) => {
                    self.change(ctx, "Making the branch", move |project, task| {
                        project.create_branch(&name, None)?;
                        project.switch(&name, task)?;
                        Ok(format!(
                            "You are on {} now. Your next commits go there.",
                            words::clean(&name)
                        ))
                    })
                }
                Ask::RenameBranch(old, new) => {
                    self.change(ctx, "Renaming the branch", move |project, _| {
                        project.rename_branch(&old, &new)?;
                        Ok(format!(
                            "{} is called {} now.",
                            words::clean(&old),
                            words::clean(&new)
                        ))
                    })
                }
                Ask::DeleteBranch(name) => {
                    self.change(ctx, "Deleting the branch", move |project, _| {
                        project.delete_branch(&name)?;
                        Ok(format!(
                            "Deleted {} from this computer.",
                            words::clean(&name)
                        ))
                    })
                }
                Ask::ChooseProject => {
                    self.connecting = true;
                    if session.is_none() {
                        self.wish = Some(Wish::SignIn);
                    }
                    Ok(())
                }
                Ask::Connect(wanted) => match session.cloned() {
                    None => Ok(()),
                    Some(session) => self.change(ctx, "Connecting", move |project, task| {
                        trunk::sync::connect(project.root(), &session, &wanted.slug, task)?;
                        Ok(format!("Connected to {}.", words::clean(&wanted.title)))
                    }),
                },
                Ask::FileTypes(picked, everywhere) => {
                    self.change(ctx, "Writing files", move |project, task| {
                        for (kind, id) in picked {
                            project.choose_file_type(kind, id, everywhere, task)?;
                        }
                        Ok(String::new())
                    })
                }
                Ask::GetConverter => {
                    self.change(ctx, "Getting the 3D converter", |project, task| {
                        let made = project.fetch_engine(task)?;
                        Ok(format!(
                            "{} written for other 3D programs.",
                            words::capital(&words::count(made.len(), "model"))
                        ))
                    })
                }
                Ask::Change(step) => self.change_branch(ctx, step),
                Ask::CommitAndChange(step) => {
                    self.home.left_out.clear();
                    let wanted = self
                        .seen
                        .clone()
                        .and_then(|seen| self.order(&seen, session).commit);
                    self.start(ctx, "Committing", move |project, task| {
                        if let Some(wanted) = &wanted {
                            sharing::commit(project, wanted)?;
                        }
                        sharing::change_branch(project, &step, task)
                    })
                }
                Ask::Discard(paths) => self.change(ctx, "Discarding", move |project, _| {
                    let (new, known) = split_new(project, paths)?;
                    if !known.is_empty() {
                        project.unstage(&known)?;
                        project.restore(None, &known)?;
                    }
                    for path in &new {
                        std::fs::remove_file(project.root().join(path))?;
                    }
                    Ok(format!(
                        "Discarded your changes in {}.",
                        words::count(new.len() + known.len(), "file")
                    ))
                }),
            };
            if let Err(words) = done {
                toasts.problem(words);
            }
        }
    }

    /// Change something in the project, and say what happened.
    pub fn change(
        &mut self,
        ctx: &egui::Context,
        title: &str,
        work: impl FnOnce(&Project, &trunk::Task) -> Result<String, Error> + Send + 'static,
    ) -> Result<(), String> {
        self.start(ctx, title, move |project, task| {
            Ok(Done::said(work(project, task)?))
        })
    }

    /// Somebody who knows that they are offline does not want to watch Trunk trying.
    fn patience(&self) -> Duration {
        if self.reach == Reach::Offline {
            BRIEF
        } else {
            PATIENT
        }
    }

    /// One thing is changed at a time.
    fn start(
        &mut self,
        ctx: &egui::Context,
        title: &str,
        work: impl FnOnce(&Project, &trunk::Task) -> Result<Done, Error> + Send + 'static,
    ) -> Result<(), String> {
        if self.work.is_some() {
            return Err("Trunk is still busy with this project. Try again in a moment.".into());
        }
        let root = self.root.clone();
        self.strip = None;
        self.work = Some(Operation::start(ctx, title, self.patience(), move |task| {
            work(&Project::open(&root)?, task)
        }));
        Ok(())
    }

    /// Edits that are not committed would be in the way, unless the other branch is where this one is.
    fn change_branch(&mut self, ctx: &egui::Context, step: Step) -> Result<(), String> {
        let Some(seen) = &self.seen else {
            return Ok(());
        };
        let end = |name: &str| {
            seen.branches
                .iter()
                .chain(&seen.shared)
                .find(|b| b.name == name)
                .map(|b| &b.commit)
        };
        let here = seen.branches.iter().find(|b| b.current).map(|b| &b.commit);
        let stays = matches!(&step, Step::Switch(name) if end(name) == here);
        if !stays && seen.uncommitted().next().is_some() {
            self.confirm = Some(Confirm::CommitFirst(step));
            return Ok(());
        }
        self.start(ctx, "Changing the branch", move |project, task| {
            sharing::change_branch(project, &step, task)
        })
    }

    fn order(&self, seen: &Seen, session: Option<&Arc<Session>>) -> Order {
        let chosen: Vec<PathBuf> = self.home.chosen(seen).map(|f| f.path.clone()).collect();
        let written = self.home.message.trim();
        Order {
            root: self.root.clone(),
            session: session.cloned(),
            commit: (!chosen.is_empty() && seen.merging.is_none()).then(|| Commit {
                message: if written.is_empty() {
                    self.home.suggestion(seen)
                } else {
                    written.to_owned()
                },
                only: (chosen.len() < seen.uncommitted().count()).then_some(chosen),
            }),
            keep: self.home.keep.clone(),
            accept_losses: false,
            push: !seen.read_only(),
        }
    }

    fn sync(
        &mut self,
        ctx: &egui::Context,
        session: Option<&Arc<Session>>,
        accept_losses: bool,
    ) -> Result<(), String> {
        let Some(seen) = self.seen.clone() else {
            return Ok(());
        };
        if self.work.is_some() {
            return Ok(());
        }
        let plan = self.home.plan(&seen);
        if plan.undecided > 0 && (plan.pull > 0 || plan.merging) {
            self.page = Page::Home;
            return Err("Both sides changed a file. Choose what to keep of it first.".into());
        }
        if !plan.connected && !plan.merging {
            if plan.files > 0 {
                return self.commit(ctx);
            }
            self.page = Page::Home;
            self.ask(Ask::ChooseProject);
            ctx.request_repaint();
            return Ok(());
        }
        if session.is_none() && !plan.merging {
            self.wish = Some(Wish::SignIn);
            return Ok(());
        }
        if plan.is_idle() {
            self.ask(Ask::CheckNow);
            ctx.request_repaint();
            return Ok(());
        }
        let order = Order {
            accept_losses,
            ..self.order(&seen, session.filter(|_| plan.connected))
        };
        self.strip = None;
        self.work = Some(Operation::start(
            ctx,
            plan.doing(),
            self.patience(),
            move |task| sharing::carry_out(&order, task),
        ));
        Ok(())
    }

    fn save_as(&mut self, ctx: &egui::Context, version: Version) -> Result<(), String> {
        let (name, _) = words::split(&version.path);
        self.saving = Some((version, pick::new_file(ctx, &name)));
        Ok(())
    }

    fn save_picked(&mut self, ctx: &egui::Context, toasts: &mut Toasts) {
        let Some(choice) = self.saving.as_mut().and_then(|(_, picked)| picked.take()) else {
            return;
        };
        let Some((version, _)) = self.saving.take() else {
            return;
        };
        let target = match choice {
            pick::Choice::Path(target) => target,
            pick::Choice::NoWindow => return toasts.problem(pick::NO_WINDOW),
            pick::Choice::Nothing => return,
        };
        let done = self.change(ctx, "Saving", move |project, _| {
            let bytes = match &version.revision {
                Some(revision) => project.file_at(revision, &version.path)?,
                None => project.contents(&version.path, cloud::Which::Cloud)?,
            };
            std::fs::write(
                &target,
                bytes.ok_or("There is no such version of this file.")?,
            )?;
            Ok(format!("Saved as {}.", words::folder(&target)))
        });
        if let Err(words) = done {
            toasts.problem(words);
        }
    }

    fn commit(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let Some(seen) = self.seen.clone() else {
            return Ok(());
        };
        let Some(wanted) = self.order(&seen, None).commit else {
            return Ok(());
        };
        self.change(ctx, "Committing", move |project, _| {
            let made = sharing::commit(project, &wanted)?;
            Ok([
                vec![format!("Committed {}.", words::count(made.files, "file"))],
                made.notes,
            ]
            .concat()
            .join(" "))
        })
    }

    /// Everything of the window below its title.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        mark: &theme::Mark,
        session: Option<&Arc<Session>>,
    ) {
        egui::TopBottomPanel::top("project")
            .exact_height(58.)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(Color32::WHITE)
                    .inner_margin(egui::Margin::symmetric(16, 0)),
            )
            .show(ctx, |ui| {
                self.header(ui, mark, session);
            });
        egui::TopBottomPanel::top("pages")
            .exact_height(42.)
            .show_separator_line(false)
            .frame(
                egui::Frame::new()
                    .fill(Color32::WHITE)
                    .inner_margin(egui::Margin::symmetric(16, 0)),
            )
            .show(ctx, |ui| {
                let line = ui.max_rect().expand2(vec2(16., 0.));
                ui.painter().hline(
                    line.x_range(),
                    line.bottom() - 0.5,
                    Stroke::new(1.0_f32, theme::BORDER),
                );
                self.pages(ui, session);
            });
        egui::CentralPanel::default()
            .frame(egui::Frame::new())
            .show(ctx, |ui| {
                theme::backdrop(ui, ui.max_rect());
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(16, 14))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.;
                        self.strips(ui, session);
                        let Some(seen) = self.seen.clone() else {
                            self.not_seen(ui);
                            return;
                        };
                        match (self.page, self.compare.path.clone()) {
                            (Page::Home, Some(path)) if seen.merging.is_none() => {
                                self.comparison(ui, &seen, &path)
                            }
                            (Page::Home, _) => self.home(ui, &seen),
                            (Page::History, _) => self.history(ui, &seen),
                            (Page::Branches, _) => self.branches(ui, &seen),
                        }
                    });
            });
        self.questions(ctx);
        self.connect_card(ctx, session);
        self.types_card(ctx);
    }

    fn not_seen(&mut self, ui: &mut Ui) {
        if let Some(why) = self.broken.clone() {
            super::home::empty(ui, Icon::Folder, "This folder cannot be opened", &why);
            ui.vertical_centered(|ui| {
                if theme::button(ui, Tone::Plain, None, "Back to your projects").clicked() {
                    self.wish = Some(Wish::Projects);
                }
            });
        } else {
            ui.vertical_centered(|ui| {
                ui.add_space(ui.available_height() * 0.35);
                ui.add(egui::Spinner::new().size(22.));
            });
        }
    }

    fn header(&mut self, ui: &mut Ui, mark: &theme::Mark, session: Option<&Arc<Session>>) {
        let rect = ui.max_rect();
        let narrow = rect.width() < 860.;
        let square =
            Rect::from_center_size(pos2(rect.left() + 14., rect.center().y), vec2(28., 28.));
        mark.paint(ui, square);
        // From the right: who is signed in, then the button. What is left goes to the names.
        let mut right = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        right.spacing_mut().item_spacing.x = 8.;
        self.account(&mut right, session);
        self.sync_button(&mut right, session);
        let end = right.min_rect().left() - 12.;
        let left = Rect::from_min_max(
            pos2(square.right() + 6., rect.top()),
            pos2(end, rect.bottom()),
        );
        let mut left = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(left)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        left.spacing_mut().item_spacing.x = 6.;
        let limit = left.available_width() * if narrow { 0.55 } else { 0.62 };
        let title = words::clean(&self.title);
        let project = menu_button(&mut left, None, &title, 17., limit, "Projects");
        if project.clicked() {
            self.wish = Some(Wish::Projects);
        }
        if let Some(seen) = self.seen.clone() {
            let name = seen
                .branch
                .as_deref()
                .map_or("No branch".to_owned(), words::clean);
            let limit = left.available_width();
            let button = menu_button(&mut left, Some(Icon::Branch), &name, 14., limit, "Branch");
            self.branch_menu(&mut left, &button, &seen);
        }
    }

    /// The one button, or what it is doing now.
    fn sync_button(&mut self, ui: &mut Ui, session: Option<&Arc<Session>>) {
        if let Some(work) = &self.work {
            let (words, part) = work.now();
            let width = (ui.available_width() * 0.5).clamp(150., 270.);
            if theme::quiet_icon(ui, Icon::Close, "Stop").clicked() {
                work.cancel();
            }
            let (rect, response) = ui.allocate_exact_size(vec2(width, 36.), Sense::hover());
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::ProgressIndicator, true, &words)
            });
            ui.painter().rect(
                rect,
                10,
                theme::BAR,
                Stroke::new(1.0_f32, theme::BORDER),
                egui::StrokeKind::Inside,
            );
            if let Some(part) = part {
                let done = Rect::from_min_size(rect.min, vec2(rect.width() * part, rect.height()));
                ui.painter().with_clip_rect(done).rect_filled(
                    rect.shrink(1.),
                    9,
                    Color32::from_rgb(203, 227, 196),
                );
            }
            let spinner =
                Rect::from_center_size(pos2(rect.left() + 20., rect.center().y), vec2(15., 15.));
            ui.put(
                spinner,
                egui::Spinner::new().size(15.).color(theme::EVERGREEN),
            );
            theme::line(
                ui,
                pos2(rect.left() + 36., rect.center().y),
                rect.width() - 46.,
                &words,
                theme::bold(13.),
                theme::INK,
            );
            return;
        }
        let Some(seen) = &self.seen else { return };
        if self.settling.is_some() {
            // For the moment between the end of the work and the page that shows it, the button would say what was.
            let (rect, _) = ui.allocate_exact_size(vec2(150., 36.), Sense::hover());
            ui.painter().rect(
                rect,
                10,
                theme::BAR,
                Stroke::new(1.0_f32, theme::BORDER),
                egui::StrokeKind::Inside,
            );
            ui.put(rect, egui::Spinner::new().size(15.).color(theme::EVERGREEN));
            return;
        }
        let plan = self.home.plan(seen);
        let tone = if plan.is_idle() {
            Tone::Plain
        } else {
            Tone::Primary
        };
        let label = plan.label();
        let help = self.explain(&plan, session.is_some());
        if theme::button(ui, tone, Some(plan.icon()), &label)
            .on_hover_text(help)
            .clicked()
        {
            self.ask(Ask::Sync);
        }
    }

    fn explain(&self, plan: &Plan, signed_in: bool) -> String {
        let what = match plan {
            p if !p.connected => "This folder is only on this computer.",
            p if p.undecided > 0 => "You and somebody else changed the same thing. Say what to keep, then this button goes on.",
            p if p.is_idle() => "Look again whether somebody pushed something.",
            p if p.pull == 0 => "Send your work to the cloud, where your team sees it.",
            p if p.read_only || p.files + p.push == 0 => "Bring what others pushed into your folder.",
            _ => "Bring what others pushed, combine it with your work, and send yours.",
        };
        let who = if signed_in || !plan.connected {
            ""
        } else {
            "\nYou sign in first."
        };
        format!("{what}{who}\nCtrl+Enter")
    }

    fn account(&mut self, ui: &mut Ui, session: Option<&Arc<Session>>) {
        let Some(session) = session else {
            if theme::button(ui, Tone::Plain, None, "Sign in").clicked() {
                self.wish = Some(Wish::SignIn);
            }
            return;
        };
        let name = session.username();
        let (rect, response) = ui.allocate_exact_size(vec2(34., 34.), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Account {name}"))
        });
        theme::face(ui, rect.center(), 32., &name);
        theme::focus_ring(ui, &response, 18);
        let menu = ui.id().with("account");
        if response.clicked() {
            ui.memory_mut(|m| m.toggle_popup(menu));
        }
        egui::popup_below_widget(
            ui,
            menu,
            &response.on_hover_text(&name),
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                ui.set_min_width(210.);
                ui.add(egui::Label::new(theme::strong(words::clean(&name), 14.)).truncate());
                ui.separator();
                for (icon, label, wish) in [
                    (Icon::Folder, "Your projects", Wish::Projects),
                    (Icon::Open, "Open a folder", Wish::OpenFolder),
                    (Icon::Help, "Keyboard shortcuts", Wish::Help),
                    (Icon::Close, "Sign out", Wish::SignOut),
                ] {
                    if menu_item(ui, Some(icon), label, false).clicked() {
                        self.wish = Some(wish);
                    }
                }
            },
        );
    }

    fn pages(&mut self, ui: &mut Ui, session: Option<&Arc<Session>>) {
        let rect = ui.max_rect();
        let mut left = rect.left() - 4.;
        for (page, icon, name) in [
            (Page::Home, Icon::Compare, "Here and cloud"),
            (Page::History, Icon::Clock, "History"),
            (Page::Branches, Icon::Branch, "Branches"),
        ] {
            let chosen = self.page == page;
            let color = if chosen { theme::INK } else { theme::SECONDARY };
            let galley = ui
                .painter()
                .layout_no_wrap(name.into(), theme::bold(13.5), color);
            let tab = Rect::from_min_size(
                pos2(left, rect.top()),
                vec2(galley.size().x + 50., rect.height()),
            );
            left = tab.right() + 4.;
            let response = ui.interact(tab, ui.id().with(name), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, chosen, name)
            });
            if response.hovered() && !chosen {
                ui.painter()
                    .rect_filled(tab.shrink2(vec2(2., 6.)), 8, theme::HOVER);
            }
            let square =
                Rect::from_center_size(pos2(tab.left() + 21., tab.center().y), vec2(17., 17.));
            theme::icons::paint(
                ui.painter(),
                square,
                icon,
                if chosen {
                    theme::GREEN
                } else {
                    theme::SECONDARY
                },
                1.4,
            );
            ui.painter().galley(
                pos2(tab.left() + 36., tab.center().y - galley.size().y / 2.),
                galley,
                color,
            );
            if chosen {
                let bar = Rect::from_min_max(
                    pos2(tab.left() + 6., tab.bottom() - 3.),
                    pos2(tab.right() - 6., tab.bottom()),
                );
                ui.painter().rect_filled(bar, 1, theme::EVERGREEN);
            }
            theme::focus_ring(ui, &response, 8);
            if response.clicked() {
                self.page = page;
            }
        }
        let rest = Rect::from_min_max(pos2(left + 8., rect.top()), rect.max);
        let mut rest = place(ui, rest, "state");
        rest.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            self.state(ui, session)
        });
    }

    /// When the cloud was last looked at, or why it cannot be.
    fn state(&mut self, ui: &mut Ui, session: Option<&Arc<Session>>) {
        let Some(beside) = self.seen.as_ref().and_then(|s| s.beside.as_ref()) else {
            return;
        };
        let checked = beside.checked;
        if session.is_none() {
            ui.add(egui::Label::new(theme::soft("Not signed in")).truncate());
            return;
        }
        if self.asked {
            let (place, _) = ui.allocate_exact_size(vec2(28., 28.), Sense::hover());
            ui.put(place, egui::Spinner::new().size(14.));
        } else if theme::quiet_icon(ui, Icon::Refresh, "Look at the cloud now (F5)").clicked() {
            self.ask(Ask::CheckNow);
        }
        // As long as the connection does its work, there is nothing to say about it.
        let words = match (&self.reach, self.watch.connection()) {
            (Reach::Offline, _) => "Offline".to_owned(),
            (_, Connection::Lost) => "Reconnecting".to_owned(),
            (_, Connection::Without) if checked > 0 => {
                ui.ctx().request_repaint_after(Duration::from_secs(20));
                format!("Checked {}", trunk::time::ago(checked, self.now))
            }
            _ => return,
        };
        ui.add(egui::Label::new(theme::soft(words)).truncate());
    }

    fn strips(&mut self, ui: &mut Ui, session: Option<&Arc<Session>>) {
        let connected = self.seen.as_ref().is_some_and(|s| s.linked.is_some());
        if let Some(strip) = &self.strip {
            let (text, button) = (strip.text.clone(), strip.button.clone());
            let label = button.as_ref().map(|b| b.0);
            match notice::strip(ui, Hue::Red, Icon::Warning, &text, label, true) {
                notice::Pressed::Button => {
                    self.strip = None;
                    self.asks.extend(button.map(|b| b.1));
                }
                notice::Pressed::Close => self.strip = None,
                notice::Pressed::Nothing => {}
            }
        }
        match &self.reach {
            _ if !connected || session.is_none() => {}
            Reach::Offline => {
                let text = "Offline. Your work is saved on this computer.";
                if notice::strip(
                    ui,
                    Hue::Grey,
                    Icon::CloudOff,
                    text,
                    Some("Try again"),
                    false,
                ) == notice::Pressed::Button
                {
                    self.ask(Ask::CheckNow);
                }
            }
            Reach::Busy => {
                notice::strip(
                    ui,
                    Hue::Grey,
                    Icon::Clock,
                    "Eng Academi is busy. Trunk tries again by itself.",
                    None,
                    false,
                );
            }
            Reach::Refused(why) => {
                notice::strip(ui, Hue::Red, Icon::Warning, why, None, false);
            }
            Reach::Unknown | Reach::Fine => {}
        }
        let waiting = self
            .seen
            .as_ref()
            .and_then(|s| s.waiting.clone())
            .filter(|_| self.page == Page::Home && self.work.is_none());
        if waiting.is_some_and(|waiting| file_types::converter_line(ui, &waiting)) {
            self.ask(Ask::GetConverter);
        }
        if session.is_none()
            && connected
            && notice::strip(
                ui,
                Hue::Grey,
                Icon::Cloud,
                "Sign in to push, pull and see what others changed. Your work here is safe.",
                Some("Sign in"),
                false,
            ) == notice::Pressed::Button
        {
            self.wish = Some(Wish::SignIn);
        }
    }
}

/// Files that no commit has yet are deleted when they are discarded. The others go back to what they were.
fn split_new(
    project: &Project,
    paths: Vec<PathBuf>,
) -> Result<(Vec<PathBuf>, Vec<PathBuf>), Error> {
    let new: Vec<PathBuf> = project
        .files(true)?
        .into_iter()
        .filter(|f| {
            f.unstaged == Some(trunk::worktree::Edit::Untracked)
                || f.staged == Some(trunk::worktree::Edit::Added)
        })
        .map(|f| f.path)
        .collect();
    Ok(paths.into_iter().partition(|p| new.contains(p)))
}

/// A name with a small arrow, which opens a list.
pub fn menu_button(
    ui: &mut Ui,
    icon: Option<Icon>,
    text: &str,
    size: f32,
    limit: f32,
    label: &str,
) -> egui::Response {
    let mut job =
        egui::text::LayoutJob::simple_singleline(text.to_owned(), theme::bold(size), theme::INK);
    let extra = if icon.is_some() { 58. } else { 36. };
    job.wrap = egui::text::TextWrapping::truncate_at_width((limit - extra).max(24.));
    let galley = ui.painter().layout_job(job);
    let (rect, response) =
        ui.allocate_exact_size(vec2(galley.size().x + extra, 36.), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::ComboBox, true, format!("{label} {text}"))
    });
    let look = ui.style().interact(&response);
    if icon.is_some() {
        ui.painter().rect(
            rect,
            9,
            look.weak_bg_fill,
            look.bg_stroke,
            egui::StrokeKind::Inside,
        );
    } else if response.hovered() {
        ui.painter().rect_filled(rect, 9, theme::HOVER);
    }
    let mut left = rect.left() + 11.;
    if let Some(icon) = icon {
        let square = Rect::from_center_size(pos2(left + 8., rect.center().y), vec2(16., 16.));
        theme::icons::paint(ui.painter(), square, icon, theme::SECONDARY, 1.4);
        left += 22.;
    }
    ui.painter().galley(
        pos2(left, rect.center().y - galley.size().y / 2.),
        galley,
        theme::INK,
    );
    let square = Rect::from_center_size(
        pos2(rect.right() - 14., rect.center().y + 0.5),
        vec2(15., 15.),
    );
    theme::icons::paint(ui.painter(), square, Icon::Down, theme::SECONDARY, 1.6);
    theme::focus_ring(ui, &response, 10);
    response
}

pub fn menu_item(ui: &mut Ui, icon: Option<Icon>, text: &str, chosen: bool) -> egui::Response {
    let (rect, response) = theme::row(ui, 34., ("menu", text), chosen, text);
    let mut left = rect.left() + 12.;
    if let Some(icon) = icon {
        let square = Rect::from_center_size(pos2(left + 7., rect.center().y), vec2(16., 16.));
        theme::icons::paint(ui.painter(), square, icon, theme::SECONDARY, 1.4);
        left += 25.;
    }
    theme::line(
        ui,
        pos2(left, rect.center().y),
        rect.right() - left - 10.,
        text,
        theme::plain(14.),
        theme::INK,
    );
    response
}
