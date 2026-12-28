//! The commits of a branch, what each one changed, and the way back to an older version of a file.
use super::{
    background::Load,
    desk::{menu_item, Ask, Confirm, Desk},
    home::{self, commit_row, place, scroll, Whose},
    sayings::{say, READ},
    seen::Seen,
    session::in_window,
    theme::{self, Hue, Icon, Names, Tone},
    versions::{Side, Subject, Versions},
    words,
};
use eframe::egui::{self, pos2, vec2, Key, Modifiers, Rect, Sense, Stroke, Ui};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};
use trunk::{
    history::{ChangedFile, Revision},
    Error, Project,
};

const BEFORE_AND_AFTER: Names = Names {
    title: ["Before", "After"],
    only: ["Removed", "Added"],
};
/// How many commits are read at first, and how many each time somebody wants older ones or searches.
const FIRST: usize = 120;
const MORE: usize = 1_000;
const LIST: f32 = 340.;
/// From this width on, a commit stands beside the list and not in its place.
const BESIDE: f32 = 880.;

/// One file through its history: its name in Git, and the name that people see.
#[derive(Clone, Debug, PartialEq)]
pub struct Followed {
    pub stored: PathBuf,
    pub shown: String,
}

/// What a list was read for.
#[derive(Clone, PartialEq)]
struct Asked {
    mark: u64,
    file: Option<Followed>,
    limit: usize,
}

struct Listed {
    commits: Vec<Revision>,
    /// How many of them, from the front, are not on this computer yet.
    to_pull: usize,
    more: bool,
}

struct Detail {
    commit: Revision,
    files: Vec<ChangedFile>,
}

pub struct History {
    followed: Option<Followed>,
    find: String,
    limit: usize,
    asked: Option<Asked>,
    list: Load<Result<Listed, Error>>,
    listed: Option<Listed>,
    problem: Option<String>,
    chosen: Option<String>,
    /// On a narrow window: whether the commit is shown and not the list.
    opened: bool,
    detail: Load<Result<Detail, Error>>,
    shown: Option<Detail>,
    words: Load<Vec<Vec<String>>>,
    file: usize,
    versions: Versions,
}

impl Default for History {
    fn default() -> Self {
        Self {
            followed: None,
            find: String::new(),
            limit: FIRST,
            asked: None,
            list: Load::default(),
            listed: None,
            problem: None,
            chosen: None,
            opened: false,
            detail: Load::default(),
            shown: None,
            words: Load::default(),
            file: 0,
            versions: Versions::default(),
        }
    }
}

impl History {
    pub fn look_at(&mut self, commit: String) {
        self.followed = None;
        self.find.clear();
        self.choose(commit);
        self.opened = true;
    }
    pub fn follow_file(&mut self, file: Followed) {
        *self = Self {
            followed: Some(file),
            ..Self::default()
        };
    }
    fn choose(&mut self, commit: String) {
        if self.chosen.as_ref() != Some(&commit) {
            self.chosen = Some(commit);
            self.file = 0;
        }
    }

    /// Read the list and the chosen commit, when what is here is not about them.
    fn keep_up(&mut self, ctx: &egui::Context, root: &Path, seen: &Seen) {
        let wanted = Asked {
            mark: seen.mark(),
            file: self.followed.clone(),
            limit: if self.find.trim().is_empty() {
                self.limit
            } else {
                self.limit.max(FIRST + MORE)
            },
        };
        if self.asked.as_ref() != Some(&wanted) && !self.list.running() {
            let (root, asked) = (root.to_owned(), wanted.clone());
            let news = seen
                .beside
                .as_ref()
                .and_then(|b| Some((b.cloud.clone()?, b.to_pull.clone())));
            self.list.start(ctx, move || list(&root, &asked, news));
            self.asked = Some(wanted);
        }
        match self.list.answer() {
            Some(Ok(listed)) => {
                self.problem = None;
                if self.chosen.is_none()
                    || self.followed.is_some()
                        && !listed
                            .commits
                            .iter()
                            .any(|c| Some(&c.commit) == self.chosen.as_ref())
                {
                    // What is on this computer comes before what somebody else pushed.
                    let first = listed
                        .commits
                        .get(listed.to_pull)
                        .or(listed.commits.first());
                    self.chosen = first.map(|c| c.commit.clone());
                }
                self.listed = Some(listed);
            }
            Some(Err(e)) => self.problem = Some(in_window(&e)),
            None => {}
        }
        let here = self.shown.as_ref().map(|d| &d.commit.commit);
        if let Some(chosen) = self
            .chosen
            .clone()
            .filter(|c| here != Some(c) && !self.detail.running())
        {
            let root = root.to_owned();
            self.detail.start(ctx, move || {
                let (commit, files) = Project::open(&root)?.show(&chosen)?;
                Ok(Detail { commit, files })
            });
        }
        match self.detail.answer() {
            Some(Ok(detail)) => {
                let wanted = self.followed.as_ref();
                let is_it = |f: &ChangedFile| {
                    wanted.is_some_and(|w| {
                        f.design.as_deref().map_or(f.path.as_path(), Path::new) == w.stored
                            || f.old_path.as_ref() == Some(&w.stored)
                    })
                };
                self.file = detail.files.iter().position(is_it).unwrap_or(0);
                self.explain(ctx, root, &detail);
                self.shown = Some(detail);
            }
            Some(Err(e)) => {
                self.problem = Some(in_window(&e));
                self.chosen = None;
            }
            None => {}
        }
        if let (Some(Ok(words)), Some(detail)) = (self.words.take(), &mut self.shown) {
            for (file, words) in detail.files.iter_mut().zip(words) {
                if file.changes.is_empty() {
                    file.changes = words;
                }
            }
        }
    }

    /// Say what changed in ordinary files too. That needs both versions of each, so the names show first.
    fn explain(&mut self, ctx: &egui::Context, root: &Path, detail: &Detail) {
        const SAID: usize = 40;
        let files: Vec<ChangedFile> = detail.files.iter().take(SAID).cloned().collect();
        let (root, commit) = (root.to_owned(), detail.commit.clone());
        self.words.start(ctx, move || {
            let Ok(project) = Project::open(&root) else {
                return Vec::new();
            };
            let words = |file: &ChangedFile| {
                if file.design.is_some()
                    || !matches!(file.status, 'M' | 'R')
                    || file.old_size.max(file.new_size) > READ
                {
                    return Vec::new();
                }
                let before = commit.parents.first().and_then(|p| {
                    project
                        .file_at(p, file.old_path.as_ref().unwrap_or(&file.path))
                        .ok()?
                });
                say(
                    &file.path.to_string_lossy(),
                    [
                        before,
                        project.file_at(&commit.commit, &file.path).ok().flatten(),
                    ],
                )
            };
            files.iter().map(words).collect()
        });
    }

    fn found(&self) -> Vec<(usize, &Revision)> {
        let wanted = self.find.trim().to_lowercase();
        let fits = |c: &Revision| {
            wanted.is_empty()
                || c.subject.to_lowercase().contains(&wanted)
                || c.author.to_lowercase().contains(&wanted)
                || c.commit.starts_with(&wanted)
        };
        self.listed
            .iter()
            .flat_map(|l| l.commits.iter().enumerate())
            .filter(|(_, c)| fits(c))
            .collect()
    }
}

/// `news` is where the cloud's branch ends, and the commits of it that are not here yet. They come first.
fn list(
    root: &Path,
    asked: &Asked,
    news: Option<(String, Vec<Revision>)>,
) -> Result<Listed, Error> {
    let project = Project::open(root)?;
    let of_file = |start: Option<&str>, file: &Followed| -> Result<Vec<Revision>, Error> {
        Ok(project
            .log_file(start, &file.stored, asked.limit)?
            .into_iter()
            .map(|(commit, _)| commit)
            .collect())
    };
    let (mut commits, here) = match (&asked.file, news) {
        (None, news) => (
            news.map(|n| n.1).unwrap_or_default(),
            project.log(None, asked.limit)?,
        ),
        (Some(file), None) => (Vec::new(), of_file(None, file)?),
        (Some(file), Some((cloud, news))) => {
            let mut theirs = of_file(Some(&cloud), file)?;
            theirs.retain(|c| news.iter().any(|n| n.commit == c.commit));
            (theirs, of_file(None, file)?)
        }
    };
    let (to_pull, more) = (commits.len(), here.len() == asked.limit);
    commits.extend(here);
    Ok(Listed {
        commits,
        to_pull,
        more,
    })
}

impl Desk {
    pub fn history(&mut self, ui: &mut Ui, seen: &Arc<Seen>) {
        self.history.keep_up(ui.ctx(), &self.root, seen);
        let area = ui.available_rect_before_wrap();
        let wide = area.width() >= BESIDE;
        if wide || !self.history.opened {
            let width = if wide { LIST } else { area.width() };
            self.commits(
                &mut place(
                    ui,
                    Rect::from_min_size(area.min, vec2(width, area.height())),
                    "commits",
                ),
                seen,
            );
        }
        if wide || self.history.opened {
            let left = if wide {
                area.left() + LIST + 12.
            } else {
                area.left()
            };
            self.one_commit(
                &mut place(
                    ui,
                    Rect::from_min_max(pos2(left, area.top()), area.max),
                    "commit",
                ),
                seen,
                wide,
            );
        }
        ui.allocate_rect(area, Sense::hover());
    }

    /// Arrow keys go through the commits, and Escape goes back.
    pub fn history_keys(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        let pressed = |keys: &[Key]| {
            ctx.input_mut(|i| keys.iter().any(|k| i.consume_key(Modifiers::NONE, *k)))
        };
        if pressed(&[Key::Escape]) {
            if !self.history.versions.leave_focus() {
                self.history.opened = false;
            }
            return;
        }
        let step = i32::from(pressed(&[Key::ArrowDown, Key::J]))
            - i32::from(pressed(&[Key::ArrowUp, Key::K]));
        if step == 0 {
            return;
        }
        let found = self.history.found();
        let now = found
            .iter()
            .position(|(_, c)| Some(&c.commit) == self.history.chosen.as_ref())
            .unwrap_or(0) as i32;
        let next = found
            .get((now + step).clamp(0, found.len().max(1) as i32 - 1) as usize)
            .map(|(_, c)| c.commit.clone());
        if let Some(next) = next {
            self.history.choose(next);
        }
    }

    fn commits(&mut self, ui: &mut Ui, seen: &Arc<Seen>) {
        let rect = ui.max_rect();
        ui.painter().add(theme::panel().paint(rect));
        let mut top = place(
            ui,
            Rect::from_min_size(rect.min + vec2(10., 10.), vec2(rect.width() - 20., 36.)),
            "find",
        );
        theme::search_field(
            &mut top,
            &mut self.history.find,
            "Find a commit",
            rect.width() - 20.,
        );
        let mut y = rect.top() + 56.;
        if let Some(file) = self.history.followed.clone() {
            let bar = Rect::from_min_size(
                pos2(rect.left() + 10., y - 2.),
                vec2(rect.width() - 20., 34.),
            );
            let (fill, edge, ink) = Hue::Green.colors();
            ui.painter().rect(
                bar,
                9,
                fill,
                Stroke::new(1.0_f32, edge),
                egui::StrokeKind::Inside,
            );
            theme::paint_kind(ui, pos2(bar.left() + 17., bar.center().y), &file.shown);
            theme::line(
                ui,
                pos2(bar.left() + 32., bar.center().y),
                bar.width() - 68.,
                &file.shown,
                theme::bold(13.),
                ink,
            );
            let mut end = place(
                ui,
                Rect::from_center_size(pos2(bar.right() - 17., bar.center().y), vec2(28., 28.)),
                "every commit",
            );
            if theme::quiet_icon(&mut end, Icon::Close, "Show every commit again").clicked() {
                self.history = History {
                    chosen: self.history.chosen.clone(),
                    ..History::default()
                };
            }
            y = bar.bottom() + 6.;
        }
        let mut ui = place(
            ui,
            Rect::from_min_max(pos2(rect.left() + 1., y), rect.max - vec2(1., 1.)),
            "list",
        );
        ui.painter().hline(
            rect.x_range().shrink(1.),
            y,
            Stroke::new(1.0_f32, theme::LINE),
        );
        let (mut chosen, mut older) = (None, false);
        let new: Vec<&str> = seen
            .beside
            .iter()
            .flat_map(|b| &b.to_push)
            .map(|c| c.commit.as_str())
            .collect();
        let history = &self.history;
        scroll(&mut ui, |ui| {
            let Some(listed) = &history.listed else {
                match &history.problem {
                    Some(problem) => {
                        home::empty(ui, Icon::Warning, "The history cannot be read", problem)
                    }
                    None => {
                        ui.add_space(60.);
                        ui.vertical_centered(|ui| ui.add(egui::Spinner::new().size(20.)));
                    }
                }
                return;
            };
            let found = history.found();
            if found.is_empty() {
                match listed.commits.is_empty() {
                    true => home::empty(
                        ui,
                        Icon::Clock,
                        "No commits yet",
                        "Each commit is a version of the project that you can come back to.",
                    ),
                    false => home::empty(
                        ui,
                        Icon::Search,
                        "Nothing found",
                        "Trunk looks at the message, the author and the number of a commit.",
                    ),
                }
            }
            let mut group = "";
            for (place, commit) in found {
                let (title, whose) = match (
                    place < listed.to_pull,
                    new.contains(&commit.commit.as_str()),
                ) {
                    (true, _) => ("In the cloud, to pull", Whose::Theirs),
                    (_, true) => ("Only on this computer", Whose::Mine),
                    _ => ("Here and in the cloud", Whose::Known),
                };
                if group != title && seen.linked.is_some() {
                    home::heading(ui, title);
                    group = title;
                }
                let here = Some(&commit.commit) == history.chosen.as_ref();
                if commit_row(ui, commit, whose, self.now, here, false)
                    .0
                    .clicked()
                {
                    chosen = Some(commit.commit.clone());
                }
            }
            if listed.more {
                ui.add_space(6.);
                ui.vertical_centered(|ui| {
                    older = theme::button(ui, Tone::Plain, None, "Show older commits").clicked()
                });
            }
        });
        if older {
            self.history.limit += MORE;
        }
        if let Some(commit) = chosen {
            self.history.choose(commit);
            self.history.opened = true;
        }
    }

    fn one_commit(&mut self, ui: &mut Ui, seen: &Arc<Seen>, wide: bool) {
        let rect = ui.max_rect();
        ui.painter().add(theme::panel().paint(rect));
        let mut ui = place(ui, rect.shrink(1.), "body");
        ui.set_clip_rect(rect.shrink(1.).intersect(ui.clip_rect()));
        ui.spacing_mut().item_spacing.y = 0.;
        let Some(detail) = self.history.shown.take() else {
            if self.history.detail.running() || self.history.list.running() {
                ui.add_space(rect.height() * 0.4);
                ui.vertical_centered(|ui| ui.add(egui::Spinner::new().size(20.)));
            } else {
                home::empty(
                    &mut ui,
                    Icon::Clock,
                    "Nothing to show yet",
                    "Choose a commit to see what it changed.",
                );
            }
            return;
        };
        self.commit_bar(&mut ui, seen, &detail, wide);
        if detail.files.is_empty() {
            let text = if detail.commit.parents.len() > 1 {
                "It joined two lines of work that had the same files."
            } else {
                "Nothing in the files is different."
            };
            home::empty(&mut ui, Icon::Commit, "This commit changed no files", text);
        } else {
            self.files_of(&mut ui, &detail);
            let file = &detail.files[self.history.file.min(detail.files.len() - 1)];
            self.history
                .versions
                .want(ui.ctx(), &self.root, subject(&detail.commit, file));
            let height = rect.bottom() - 2. - ui.next_widget_position().y;
            self.history
                .versions
                .show(&mut ui, &BEFORE_AND_AFTER, height);
        }
        self.history.shown = Some(detail);
    }

    fn commit_bar(&mut self, ui: &mut Ui, seen: &Seen, detail: &Detail, wide: bool) {
        let commit = &detail.commit;
        let title = words::subject(&commit.subject);
        let body = words::clean_lines(&commit.body);
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 58.), Sense::hover());
        ui.painter().rect_filled(
            bar,
            egui::CornerRadius {
                nw: 11,
                ne: 11,
                sw: 0,
                se: 0,
            },
            theme::BAR,
        );
        let mut right = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(bar.shrink2(vec2(9., 0.)))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        right.spacing_mut().item_spacing.x = 6.;
        self.commit_menu(&mut right, seen, commit);
        if seen
            .undo
            .as_ref()
            .is_some_and(|u| u.commit == commit.commit)
            && theme::button(&mut right, Tone::Plain, Some(Icon::Undo), "Undo")
                .on_hover_text("Take this commit back. Your files stay as they are.")
                .clicked()
        {
            self.ask(Ask::Undo);
        }
        let end = right.min_rect().left() - 10.;
        let mut left = bar.left() + 12.;
        if !wide {
            let mut back = place(
                ui,
                Rect::from_min_size(pos2(left - 4., bar.center().y - 14.), vec2(28., 28.)),
                "back",
            );
            if theme::quiet_icon(&mut back, Icon::Back, "Every commit (Esc)").clicked() {
                self.history.opened = false;
            }
            left += 30.;
        }
        theme::face(ui, pos2(left + 15., bar.center().y), 30., &commit.author);
        left += 40.;
        let shown = theme::line(
            ui,
            pos2(left, bar.center().y - 10.),
            end - left,
            &title,
            theme::bold(15.),
            theme::INK,
        );
        let about = format!(
            "{}, {} ({})",
            words::clean(&commit.author),
            words::day(&commit.day),
            words::ago(&commit.date, self.now)
        );
        theme::line(
            ui,
            pos2(left, bar.center().y + 11.),
            end - left,
            &about,
            theme::plain(12.5),
            theme::SECONDARY,
        );
        ui.interact(shown, ui.id().with("subject"), Sense::hover())
            .on_hover_text(&title);
        if !body.is_empty() {
            egui::Frame::new()
                .fill(theme::BAR)
                .inner_margin(egui::Margin {
                    left: 53,
                    right: 14,
                    top: 0,
                    bottom: 9,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::ScrollArea::vertical()
                        .id_salt("message")
                        .max_height(64.)
                        .show(ui, |ui| ui.add(egui::Label::new(theme::soft(body)).wrap()));
                });
        }
        ui.painter().hline(
            bar.x_range(),
            ui.next_widget_position().y,
            Stroke::new(1.0_f32, theme::LINE),
        );
    }

    fn commit_menu(&mut self, ui: &mut Ui, seen: &Seen, commit: &Revision) {
        let button = theme::quiet_icon(ui, Icon::More, "More for this commit");
        let menu = ui.id().with("more for this commit");
        if button.clicked() {
            ui.memory_mut(|m| m.toggle_popup(menu));
        }
        egui::popup_below_widget(
            ui,
            menu,
            &button,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                ui.set_min_width(270.);
                if menu_item(ui, Some(Icon::Undo), "Reverse this commit", false)
                    .on_hover_text(
                        "Makes a new commit that takes these changes back. What came later stays.",
                    )
                    .clicked()
                {
                    self.ask(Ask::Revert(commit.commit.clone()));
                }
                if menu_item(ui, Some(Icon::Copy), "Copy its number", false)
                    .on_hover_text(&commit.commit)
                    .clicked()
                {
                    ui.ctx().copy_text(commit.commit.clone());
                }
                let pushed = seen.beside.as_ref().is_some_and(|b| {
                    b.cloud.is_some() && b.to_push.iter().all(|c| c.commit != commit.commit)
                });
                let page = seen
                    .linked
                    .as_deref()
                    .filter(|_| pushed)
                    .and_then(trunk::projects::workspace_url);
                if let Some(page) = page {
                    if menu_item(ui, Some(Icon::Open), "Open on the website", false).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(format!(
                            "{page}/version-control?view=history&commit={}",
                            commit.commit
                        )));
                    }
                }
            },
        );
    }

    /// The files that a commit changed, each with what changed in words. The chosen one is shown below.
    fn files_of(&mut self, ui: &mut Ui, detail: &Detail) {
        const ROW: f32 = 45.;
        let many = detail.files.len();
        let room = (ui.ctx().screen_rect().height() * 0.3 / ROW).max(1.6);
        // Half a row at the end tells that more follow.
        let rows = if many as f32 <= room {
            many as f32
        } else {
            room.floor() - 0.4
        };
        let list = Rect::from_min_size(
            ui.next_widget_position(),
            vec2(ui.available_width(), rows * ROW + 12.),
        );
        scroll(&mut place(ui, list, "files"), |ui| {
            for (number, file) in detail.files.iter().enumerate() {
                self.file_of(ui, &detail.commit, number, file, many > 1);
            }
        });
        ui.allocate_rect(list, Sense::hover());
        ui.painter().hline(
            list.x_range(),
            list.bottom(),
            Stroke::new(1.0_f32, theme::LINE),
        );
    }

    fn file_of(
        &mut self,
        ui: &mut Ui,
        commit: &Revision,
        number: usize,
        file: &ChangedFile,
        several: bool,
    ) {
        let (name, folder) = words::split(&file.path);
        let chosen = self.history.file == number;
        let detail = match (&file.old_path, file.changes.as_slice()) {
            (Some(old), _) => format!("was {}", words::clean(&old.to_string_lossy())),
            // That a file is new or gone is said beside its name.
            (_, []) => folder,
            _ if matches!(file.status, 'A' | 'D') => folder,
            (_, words) => {
                words
                    .iter()
                    .take(3)
                    .map(|w| words::clean(w))
                    .collect::<Vec<_>>()
                    .join(",  ")
                    + &(if words.len() > 3 {
                        format!(" and {} more", words.len() - 3)
                    } else {
                        String::new()
                    })
            }
        };
        let (rect, row) = theme::row(
            ui,
            44.,
            ("file", number),
            chosen && several,
            &format!("Compare {name}. {detail}"),
        );
        let mut right = rect.right() - 8.;
        if chosen {
            let mut tools = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect.shrink2(vec2(8., 5.)))
                    .id_salt("tools")
                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
            );
            tools.spacing_mut().item_spacing.x = 4.;
            self.version_menu(&mut tools, commit, file);
            let words = if file.status == 'D' {
                "Bring it back"
            } else {
                "Restore this version"
            };
            if theme::button(&mut tools, Tone::Plain, Some(Icon::Undo), words).on_hover_text("Put this version of the file into your folder. Nothing in the history changes.").clicked() {
                self.want_back(commit, file);
            }
            right = tools.min_rect().left() - 8.;
        }
        let chip = match file.status {
            'A' => Some(("New", Hue::Green)),
            'D' => Some(("Deleted", Hue::Red)),
            'R' => Some(("Renamed", Hue::Grey)),
            _ => None,
        };
        if let Some((text, hue)) = chip {
            right = theme::chip(ui, pos2(right, rect.center().y), text, hue) - 8.;
        }
        theme::paint_kind(ui, pos2(rect.left() + 20., rect.center().y), &name);
        let left = rect.left() + 38.;
        if detail.is_empty() {
            theme::line(
                ui,
                pos2(left, rect.center().y),
                right - left,
                &name,
                theme::bold(13.5),
                theme::INK,
            );
        } else {
            theme::line(
                ui,
                pos2(left, rect.center().y - 9.),
                right - left,
                &name,
                theme::bold(13.5),
                theme::INK,
            );
            theme::line(
                ui,
                pos2(left, rect.center().y + 9.),
                right - left,
                &detail,
                theme::plain(12.5),
                theme::SECONDARY,
            );
        }
        let mut hover = words::clean(&file.path.to_string_lossy());
        for line in file.changes.iter().take(14) {
            hover.push('\n');
            hover.push_str(&words::clean(line));
        }
        if row.on_hover_text(hover).clicked() {
            self.history.file = number;
        }
    }

    fn version_menu(&mut self, ui: &mut Ui, commit: &Revision, file: &ChangedFile) {
        let button = theme::quiet_icon(ui, Icon::More, "More for this file");
        let menu = ui.id().with("more for this file");
        if button.clicked() {
            ui.memory_mut(|m| m.toggle_popup(menu));
        }
        egui::popup_below_widget(
            ui,
            menu,
            &button,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                ui.set_min_width(250.);
                if menu_item(ui, Some(Icon::Save), "Save this version as…", false).clicked() {
                    let (revision, path) = version(commit, file);
                    self.ask(Ask::SaveVersion(revision, path));
                }
                if menu_item(ui, Some(Icon::Clock), "History of this file", false).clicked() {
                    self.ask(Ask::FileHistory(followed(
                        &file.path,
                        file.design.as_deref(),
                    )));
                }
            },
        );
    }

    /// Restore, after a question when the file has edits that would be lost.
    fn want_back(&mut self, commit: &Revision, file: &ChangedFile) {
        let (revision, path) = version(commit, file);
        let edited = self
            .seen
            .as_ref()
            .is_some_and(|seen| seen.uncommitted().any(|f| f.path == path));
        if edited {
            self.confirm = Some(Confirm::Restore(revision, path));
        } else {
            self.ask(Ask::Restore(revision, path));
        }
    }
}

/// Where the version of a file is that a commit is about. For a deleted file that is the last one it had.
fn version(commit: &Revision, file: &ChangedFile) -> (String, PathBuf) {
    let revision = match (file.status, commit.parents.first()) {
        ('D', Some(before)) => before.clone(),
        _ => commit.commit.clone(),
    };
    (revision, file.path.clone())
}

pub fn followed(path: &Path, design: Option<&str>) -> Followed {
    Followed {
        stored: design.map_or_else(|| path.to_owned(), PathBuf::from),
        shown: words::split(path).0,
    }
}

fn subject(commit: &Revision, file: &ChangedFile) -> Subject {
    let before = match (file.status, commit.parents.first()) {
        ('A', _) | (_, None) => Side::Nothing,
        (_, Some(parent)) => Side::Revision(parent.clone()),
    };
    let after = if file.status == 'D' {
        Side::Nothing
    } else {
        Side::Revision(commit.commit.clone())
    };
    Subject {
        path: file.path.clone(),
        old_path: file.old_path.clone(),
        // Under another name before, a design is found by the files that people see.
        design: file.design.clone().filter(|_| file.old_path.is_none()),
        sides: [before, after],
        contents: [Some(file.old_oid.clone()), Some(file.new_oid.clone())],
        size: file.old_size.max(file.new_size),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(parents: &[&str]) -> Revision {
        Revision {
            commit: "c".into(),
            parents: parents.iter().map(|p| (*p).to_owned()).collect(),
            subject: String::new(),
            body: String::new(),
            author: String::new(),
            email: String::new(),
            date: String::new(),
            day: String::new(),
            refs: Vec::new(),
        }
    }
    fn file(status: char, old: Option<&str>, design: Option<&str>) -> ChangedFile {
        ChangedFile {
            path: "circuits/amp.kicad_sch".into(),
            old_path: old.map(PathBuf::from),
            status,
            old_oid: "1".into(),
            new_oid: "2".into(),
            old_size: 0,
            new_size: 0,
            additions: 0,
            deletions: 0,
            binary: false,
            design: design.map(str::to_owned),
            changes: Vec::new(),
            large: false,
        }
    }

    #[test]
    fn each_side_of_a_change_is_read_where_it_exists() {
        let sides =
            |status, parents: &[&str]| subject(&commit(parents), &file(status, None, None)).sides;
        let at = |name: &str| Side::Revision(name.into());
        assert_eq!(sides('M', &["p", "q"]), [at("p"), at("c")]);
        assert_eq!(sides('A', &["p"]), [Side::Nothing, at("c")]);
        assert_eq!(sides('D', &["p"]), [at("p"), Side::Nothing]);
        assert_eq!(sides('A', &[]), [Side::Nothing, at("c")]);
        let renamed = subject(
            &commit(&["p"]),
            &file('R', Some("amp.kicad_sch"), Some("circuits/amp.easim.json")),
        );
        assert_eq!(
            (renamed.design, renamed.old_path),
            (None, Some("amp.kicad_sch".into()))
        );
    }

    #[test]
    fn a_deleted_file_comes_back_from_the_commit_before() {
        assert_eq!(version(&commit(&["p"]), &file('D', None, None)).0, "p");
        assert_eq!(version(&commit(&["p"]), &file('M', None, None)).0, "c");
        assert_eq!(
            followed(Path::new("a/amp.kicad_sch"), Some("a/amp.easim.json")),
            Followed {
                stored: "a/amp.easim.json".into(),
                shown: "amp.kicad_sch".into()
            }
        );
    }
}
