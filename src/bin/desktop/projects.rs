//! Choosing a project: the copies on this computer beside the projects in the cloud.
use super::{
    background::{Load, Operation, BRIEF, PATIENT},
    home::{card, empty, place, scroll},
    notice, pick,
    session::in_window,
    settings::{self, Copy, Settings},
    theme::{self, Hue, Icon, Tone},
    words,
};
use eframe::egui::{self, pos2, vec2, Rect, Sense, Ui};
use std::{
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant},
};
use trunk::{
    projects::{self, Page, Project},
    Error, Kind, Session, Task,
};

/// This account's projects as the website lists them, searched while the person types.
#[derive(Default)]
pub struct CloudList {
    query: String,
    asked: Option<String>,
    items: Vec<Project>,
    next: Option<String>,
    load: Load<Result<Page, Error>>,
    /// When a changed search is asked for. People type faster than the answer comes.
    due: Option<Instant>,
    problem: Option<Error>,
}

impl CloudList {
    pub fn refresh(&mut self) {
        (self.asked, self.due) = (None, None);
    }

    fn poll(&mut self, ctx: &egui::Context, session: &Arc<Session>) {
        match self.load.answer() {
            Some(Ok(page)) => {
                self.problem = None;
                self.next = page.next_cursor;
                self.items.extend(page.items);
            }
            Some(Err(e)) => self.problem = Some(e),
            None => {}
        }
        let query = self.query.trim().to_owned();
        if self.asked.as_ref() == Some(&query) {
            return;
        }
        if let Some(due) = self.due {
            let wait = due.saturating_duration_since(Instant::now());
            if !wait.is_zero() {
                return ctx.request_repaint_after(wait);
            }
        }
        self.items.clear();
        self.ask(ctx, session, query, None);
    }

    fn ask(
        &mut self,
        ctx: &egui::Context,
        session: &Arc<Session>,
        query: String,
        cursor: Option<String>,
    ) {
        (self.asked, self.due, self.problem, self.next) = (Some(query.clone()), None, None, None);
        let session = session.clone();
        self.load.start(ctx, move || {
            projects::page(
                &session,
                &query,
                false,
                cursor.as_deref(),
                &Task::quiet().patient(BRIEF),
            )
        });
    }

    /// The search field and the projects. `row` draws one of them and returns whether it was chosen.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        session: &Arc<Session>,
        mut row: impl FnMut(&mut Ui, &Project) -> bool,
    ) -> Option<Project> {
        self.poll(ui.ctx(), session);
        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 12,
                right: 12,
                top: 11,
                bottom: 5,
            })
            .show(ui, |ui| {
                let width = ui.available_width();
                if theme::search_field(ui, &mut self.query, "Search your projects", width).changed()
                {
                    self.due = Some(Instant::now() + Duration::from_millis(250));
                }
            });
        let mut chosen = None;
        scroll(ui, |ui| {
            if let Some(problem) = &self.problem {
                let offline = matches!(problem.kind(), Kind::Offline | Kind::Busy);
                let title = if offline {
                    "The cloud cannot be reached"
                } else {
                    "Your projects could not be listed"
                };
                let text = if offline {
                    "Projects on this computer still open, and everything you do there is kept."
                        .to_owned()
                } else {
                    in_window(problem)
                };
                empty(ui, Icon::CloudOff, title, &text);
                ui.vertical_centered(|ui| {
                    if theme::button(ui, Tone::Plain, Some(Icon::Refresh), "Try again").clicked() {
                        self.asked = None;
                    }
                });
                return;
            }
            for project in &self.items {
                if row(ui, project) {
                    chosen = Some(project.clone());
                }
            }
            if self.load.running() {
                ui.vertical_centered(|ui| {
                    ui.add_space(18.);
                    ui.add(egui::Spinner::new().size(18.));
                });
            } else if self.items.is_empty() {
                if self.query.trim().is_empty() {
                    empty(
                        ui,
                        Icon::Cloud,
                        "No projects yet",
                        "Create one on the website, or ask to be added to a team's project.",
                    );
                } else {
                    empty(
                        ui,
                        Icon::Search,
                        "Nothing found",
                        "Try another word from the project's name.",
                    );
                }
            } else if self.next.is_some() {
                ui.vertical_centered(|ui| {
                    ui.add_space(6.);
                    if theme::button(ui, Tone::Plain, None, "Show more").clicked() {
                        let (query, cursor) = (self.query.trim().to_owned(), self.next.take());
                        self.ask(&ui.ctx().clone(), session, query, cursor);
                    }
                });
            }
        });
        chosen
    }
}

/// What the person wants from this screen.
pub enum Choice {
    Open(Copy),
    OpenFolder,
    SignIn,
    SignOut,
}

#[derive(Default)]
pub struct Projects {
    pub cloud: CloudList,
    cloning: Option<(Project, Operation<trunk::sync::Cloned>)>,
    problem: Option<String>,
    /// The system's window for choosing where new copies go, while it is open.
    picking: Option<pick::Picked>,
}

impl Projects {
    /// Returns a copy that has just arrived.
    pub fn poll(&mut self) -> Option<Copy> {
        let (project, work) = self.cloning.as_mut()?;
        let answer = work.answer()?;
        let copy = match answer {
            Ok(cloned) => Some(Copy {
                path: cloned.path,
                title: project.title.clone(),
                slug: Some(cloned.project),
            }),
            Err(e) => {
                self.problem = (e.kind() != Kind::Cancelled).then(|| in_window(&e));
                None
            }
        };
        self.cloning = None;
        copy
    }

    fn clone_project(
        &mut self,
        ctx: &egui::Context,
        session: &Arc<Session>,
        project: Project,
        parent: PathBuf,
    ) {
        let (session, slug) = (session.clone(), project.slug.clone());
        self.problem = None;
        let work = Operation::start(ctx, "Copying", PATIENT, move |task| {
            std::fs::create_dir_all(&parent)?;
            let folder = free_folder(&parent, &slug);
            trunk::sync::clone(&session, &slug, &folder, None, task)
        });
        self.cloning = Some((project, work));
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        session: Option<&Arc<Session>>,
        settings: &mut Settings,
    ) -> Option<Choice> {
        let mut choice = None;
        ui.horizontal(|ui| {
            ui.label(theme::strong("Your projects", 23.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::button(ui, Tone::Plain, Some(Icon::Folder), "Open a folder")
                    .on_hover_text(
                        "Open a project that is already on this computer, or start one in a folder",
                    )
                    .clicked()
                {
                    choice = Some(Choice::OpenFolder);
                }
            });
        });
        if let Some(problem) = self.problem.clone() {
            if notice::strip(ui, Hue::Red, Icon::Warning, &problem, None, true)
                == notice::Pressed::Close
            {
                self.problem = None;
            }
        }
        ui.add_space(4.);
        let area = ui.available_rect_before_wrap();
        let gap = 14.;
        let width = (area.width() - gap) / 2.;
        let left = Rect::from_min_size(area.min, vec2(width, area.height()));
        let right = Rect::from_min_max(pos2(left.right() + gap, area.top()), area.max);
        if let Some(copy) = self.copies(&mut place(ui, left, "here"), settings) {
            choice = Some(Choice::Open(copy));
        }
        if let Some(found) = self.in_the_cloud(&mut place(ui, right, "cloud"), session, settings) {
            choice = Some(found);
        }
        choice
    }

    fn copies(&mut self, ui: &mut Ui, settings: &mut Settings) -> Option<Copy> {
        let body = card(ui, Icon::Computer, "On this computer", "", |_| {});
        let mut ui = place(ui, body, "list");
        let mut chosen = None;
        let mut gone = None;
        scroll(&mut ui, |ui| {
            if settings.copies.is_empty() {
                empty(
                    ui,
                    Icon::Computer,
                    "No project on this computer yet",
                    "Choose one from the cloud. Trunk puts a copy in a folder you can work in.",
                );
            }
            for copy in &settings.copies {
                let there = settings::is_copy(&copy.path);
                let title = words::clean(&copy.title);
                let (rect, row) = theme::row(
                    ui,
                    54.,
                    ("copy", &copy.path),
                    false,
                    &format!("Open {title}"),
                );
                let middle = pos2(rect.left() + 24., rect.center().y);
                ui.painter().rect_filled(
                    Rect::from_center_size(middle, vec2(30., 30.)),
                    9,
                    theme::BAR,
                );
                theme::icons::paint(
                    ui.painter(),
                    Rect::from_center_size(middle, vec2(17., 17.)),
                    Icon::Folder,
                    theme::GREEN,
                    1.5,
                );
                let width = rect.width() - 100.;
                theme::line(
                    ui,
                    pos2(rect.left() + 50., rect.center().y - 9.),
                    width,
                    &title,
                    theme::bold(14.5),
                    if there { theme::INK } else { theme::SECONDARY },
                );
                let place_words = if there {
                    words::folder(&copy.path)
                } else {
                    format!("Not there any more: {}", words::folder(&copy.path))
                };
                theme::line(
                    ui,
                    pos2(rect.left() + 50., rect.center().y + 11.),
                    width,
                    &place_words,
                    theme::plain(12.5),
                    theme::SECONDARY,
                );
                let spot = Rect::from_center_size(
                    pos2(rect.right() - 22., rect.center().y),
                    vec2(28., 28.),
                );
                let mut spot = place(ui, spot, ("forget", &copy.path));
                if theme::quiet_icon(
                    &mut spot,
                    Icon::Close,
                    "Remove from this list. The folder stays where it is.",
                )
                .clicked()
                {
                    gone = Some(copy.path.clone());
                } else if row
                    .on_hover_text(words::clean(&copy.path.display().to_string()))
                    .clicked()
                    && there
                {
                    chosen = Some(copy.clone());
                }
            }
        });
        if let Some(path) = gone {
            settings.copies.retain(|c| c.path != path);
        }
        chosen
    }

    fn in_the_cloud(
        &mut self,
        ui: &mut Ui,
        session: Option<&Arc<Session>>,
        settings: &mut Settings,
    ) -> Option<Choice> {
        let name = session
            .map(|s| words::clean(&s.username()))
            .unwrap_or_default();
        let mut choice = None;
        let body = card(ui, Icon::Cloud, "In the cloud", &name, |ui| {
            if session.is_some()
                && theme::quiet_icon(ui, Icon::Refresh, "Look for new projects").clicked()
            {
                self.cloud.refresh();
            }
        });
        let Some(session) = session else {
            let mut ui = place(ui, body, "signed out");
            empty(
                &mut ui,
                Icon::Cloud,
                "Sign in to see your projects",
                "Everything on this computer works without it.",
            );
            ui.vertical_centered(|ui| {
                if theme::button(ui, Tone::Primary, None, "Sign in").clicked() {
                    choice = Some(Choice::SignIn);
                }
            });
            return choice;
        };
        let footer = Rect::from_min_max(pos2(body.left(), body.bottom() - 44.), body.max);
        let list = Rect::from_min_max(body.min, footer.right_top());
        let busy = self
            .cloning
            .as_ref()
            .map(|(project, work)| (project.slug.clone(), work.now()));
        let mut stop = false;
        let mut cloud = std::mem::take(&mut self.cloud);
        let picked = cloud.show(&mut place(ui, list, "list"), session, |ui, project| {
            let here = settings.copy_of(&project.slug).is_some();
            let progress = busy
                .as_ref()
                .filter(|(slug, _)| *slug == project.slug)
                .map(|(_, now)| now);
            project_row(
                ui,
                project,
                here,
                "Copy here",
                progress,
                busy.is_some(),
                &mut stop,
            )
        });
        self.cloud = cloud;
        if stop {
            if let Some((_, work)) = &self.cloning {
                work.cancel();
            }
        }
        self.where_to(&mut place(ui, footer, "where"), settings);
        let picked = picked?;
        if let Some(copy) = settings.copy_of(&picked.slug) {
            return Some(Choice::Open(Copy {
                title: picked.title,
                ..copy.clone()
            }));
        }
        if self.cloning.is_none() {
            self.clone_project(ui.ctx(), session, picked, settings.new_copies());
        }
        None
    }

    /// Where new copies go, and a way to change that.
    fn where_to(&mut self, ui: &mut Ui, settings: &mut Settings) {
        let rect = ui.max_rect();
        ui.painter().hline(
            rect.x_range(),
            rect.top(),
            egui::Stroke::new(1.0_f32, theme::LINE),
        );
        let folder = words::folder(&settings.new_copies());
        let button = theme::button_width(ui, None, "Change");
        theme::line(
            ui,
            pos2(rect.left() + 16., rect.center().y),
            rect.width() - button - 34.,
            &format!("Copies go to {folder}"),
            theme::plain(12.5),
            theme::SECONDARY,
        );
        let mut right = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(vec2(6., 0.)))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        if link(&mut right, "Change").clicked() {
            self.picking = Some(pick::folder(ui.ctx(), "Where should new copies go?"));
        }
        if let Some(choice) = self.picking.as_mut().and_then(|picked| picked.take()) {
            self.picking = None;
            match choice {
                pick::Choice::Path(folder) => settings.folder = Some(folder),
                pick::Choice::NoWindow => self.problem = Some(pick::NO_WINDOW.into()),
                pick::Choice::Nothing => {}
            }
        }
    }
}

/// Words that work like a button without looking like one.
pub fn link(ui: &mut Ui, text: &str) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.into(), theme::bold(13.), theme::GREEN);
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(16., 12.), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, text));
    if response.hovered() {
        ui.painter().rect_filled(rect, 7, theme::HOVER);
    }
    ui.painter()
        .galley(rect.center() - galley.size() / 2., galley, theme::GREEN);
    theme::focus_ring(ui, &response, 8);
    response
}

/// One project of the cloud. Returns whether it was chosen.
pub fn project_row(
    ui: &mut Ui,
    project: &Project,
    here: bool,
    action: &str,
    progress: Option<&(String, Option<f32>)>,
    busy: bool,
    stop: &mut bool,
) -> bool {
    let title = words::clean(&project.title);
    let verb = if here { "Open" } else { action };
    let (rect, row) = theme::row(
        ui,
        54.,
        ("project", &project.slug),
        false,
        &format!("{verb} {title}"),
    );
    theme::face(ui, pos2(rect.left() + 24., rect.center().y), 30., &title);
    let mut right = rect.right() - 12.;
    if let Some((words, part)) = progress {
        let spot = Rect::from_center_size(pos2(right - 12., rect.center().y), vec2(28., 28.));
        *stop |=
            theme::quiet_icon(&mut place(ui, spot, "stop"), Icon::Close, "Stop copying").clicked();
        let bar = Rect::from_min_max(
            pos2(rect.left() + 50., rect.bottom() - 11.),
            pos2(right - 34., rect.bottom() - 7.),
        );
        ui.painter().rect_filled(bar, 2, theme::LINE);
        let done = part.unwrap_or(0.04);
        ui.painter().rect_filled(
            Rect::from_min_size(bar.min, vec2(bar.width() * done, 4.)),
            2,
            theme::EVERGREEN,
        );
        theme::line(
            ui,
            pos2(rect.left() + 50., rect.center().y - 14.),
            bar.width(),
            &title,
            theme::bold(14.5),
            theme::INK,
        );
        theme::line(
            ui,
            pos2(rect.left() + 50., rect.center().y + 5.),
            bar.width(),
            words,
            theme::plain(12.5),
            theme::SECONDARY,
        );
        return false;
    }
    let mut pressed = false;
    if here {
        right = theme::chip(
            ui,
            pos2(right, rect.center().y),
            "On this computer",
            Hue::Green,
        ) - 8.;
    } else if !busy {
        let width = theme::button_width(ui, Some(Icon::Pull), action);
        let spot =
            Rect::from_min_size(pos2(right - width, rect.center().y - 17.), vec2(width, 34.));
        pressed = theme::button(
            &mut place(ui, spot, "action"),
            Tone::Plain,
            Some(Icon::Pull),
            action,
        )
        .clicked();
        right -= width + 8.;
    }
    let width = right - rect.left() - 50.;
    theme::line(
        ui,
        pos2(rect.left() + 50., rect.center().y - 9.),
        width,
        &title,
        theme::bold(14.5),
        theme::INK,
    );
    let about = if project.role == "viewer" {
        format!("{}, you can view it", project.slug)
    } else {
        project.slug.clone()
    };
    theme::line(
        ui,
        pos2(rect.left() + 50., rect.center().y + 11.),
        width,
        &about,
        theme::plain(12.5),
        theme::SECONDARY,
    );
    (pressed || row.clicked()) && (here || !busy)
}

/// A folder of that name, or the same name with a number when something else is there.
fn free_folder(parent: &std::path::Path, slug: &str) -> PathBuf {
    let first = parent.join(slug);
    if first.symlink_metadata().is_err() {
        return first;
    }
    (2..)
        .map(|n| parent.join(format!("{slug} {n}")))
        .find(|p| p.symlink_metadata().is_err())
        .expect("numbers do not end")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_copy_never_goes_into_a_folder_that_is_there() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(
            free_folder(folder.path(), "motor"),
            folder.path().join("motor")
        );
        std::fs::create_dir(folder.path().join("motor")).unwrap();
        std::fs::write(folder.path().join("motor 2"), "a file").unwrap();
        assert_eq!(
            free_folder(folder.path(), "motor"),
            folder.path().join("motor 3")
        );
    }
}
