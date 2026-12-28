//! This computer beside the cloud: what would be pushed, what would be pulled, and what needs a choice first.
use super::{
    desk::{Ask, Desk},
    notice,
    plan::Plan,
    seen::{Item, Seen, State},
    session::arrow,
    sharing,
    theme::{self, Hue, Icon, Tone},
    words::{self, count},
};
use eframe::egui::{self, pos2, vec2, Align2, Color32, Rect, Sense, Stroke, Ui, UiBuilder};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::Arc,
};
use trunk::{cloud::Changed, history::Revision, working_files::Take};

/// What the person has entered here and not used yet.
#[derive(Default)]
pub struct Home {
    /// Changed files that the next commit leaves out.
    pub left_out: BTreeSet<PathBuf>,
    pub message: String,
    /// What to keep of files that both sides changed.
    pub keep: BTreeMap<PathBuf, Take>,
}

const BAR: f32 = 48.;
const INSET: f32 = 14.;

impl Home {
    /// Forget choices about files that are no longer in question.
    pub fn follow(&mut self, seen: &Seen) {
        self.left_out
            .retain(|path| seen.uncommitted().any(|f| f.path == *path));
        let open: BTreeSet<&Path> = match &seen.merging {
            Some(files) => files.iter().map(PathBuf::as_path).collect(),
            None => seen.undecided().map(|f| f.path.as_path()).collect(),
        };
        self.keep.retain(|path, _| open.contains(path.as_path()));
    }
    pub fn chosen<'s>(&'s self, seen: &'s Seen) -> impl Iterator<Item = &'s Item> {
        seen.uncommitted()
            .filter(|f| !self.left_out.contains(&f.path))
    }
    pub fn undecided(&self, seen: &Seen) -> usize {
        match &seen.merging {
            Some(files) => files
                .iter()
                .filter(|path| !self.keep.contains_key(*path))
                .count(),
            None => seen
                .undecided()
                .filter(|f| !self.keep.contains_key(&f.path))
                .count(),
        }
    }
    pub fn suggestion(&self, seen: &Seen) -> String {
        let files: Vec<_> = self
            .chosen(seen)
            .map(|f| (f.path.as_path(), f.here, f.words_here.as_slice()))
            .collect();
        sharing::suggestion(&files)
    }
    pub fn plan(&self, seen: &Seen) -> Plan {
        Plan::new(seen, self.chosen(seen).count(), self.undecided(seen))
    }
}

impl Desk {
    pub fn home(&mut self, ui: &mut Ui, seen: &Arc<Seen>) {
        self.choices(ui, seen);
        let area = ui.available_rect_before_wrap();
        let gutter = match area.width() {
            ..760. => 12.,
            760.0..1000. => 62.,
            _ => 92.,
        };
        let width = (area.width() - gutter) / 2.;
        let left = Rect::from_min_size(area.min, vec2(width, area.height()));
        let right = Rect::from_min_max(pos2(left.right() + gutter, area.top()), area.max);
        if gutter > 40. {
            between(
                ui,
                Rect::from_min_max(left.right_top(), right.left_bottom()),
                seen,
                &self.home.plan(seen),
            );
        }
        self.this_computer(&mut place(ui, left, "here"), seen);
        self.the_cloud(&mut place(ui, right, "cloud"), seen);
        ui.allocate_rect(area, Sense::hover());
    }

    /// Files that both sides changed and that Trunk cannot combine by itself, with the three ways to settle each.
    fn choices(&mut self, ui: &mut Ui, seen: &Arc<Seen>) {
        let files: Vec<Question> = match &seen.merging {
            Some(open) => open
                .iter()
                .map(|path| Question::merging(path, seen))
                .collect(),
            None => seen.undecided().map(Question::ahead).collect(),
        };
        if files.is_empty() && seen.merging.is_none() {
            return;
        }
        let (fill, edge, ink) = Hue::Amber.colors();
        egui::Frame::new()
            .fill(fill)
            .stroke(Stroke::new(1.0_f32, edge))
            .corner_radius(12)
            .inner_margin(egui::Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 6.;
                if files.is_empty() {
                    ui.label(
                        egui::RichText::new("Every file is settled. Finish with the green button.")
                            .color(ink),
                    );
                }
                let height = (ui.ctx().screen_rect().height() * 0.32).max(110.);
                egui::ScrollArea::vertical()
                    .id_salt("choices")
                    .max_height(height)
                    .show(ui, |ui| {
                        for file in &files {
                            self.question(ui, file, true);
                        }
                    });
                if seen.merging.is_some() {
                    ui.horizontal(|ui| {
                        if theme::button(ui, Tone::Plain, Some(Icon::Undo), "Go back to before")
                            .on_hover_text(
                                "As if nothing had been combined. Your commits stay as they were.",
                            )
                            .clicked()
                        {
                            self.ask(Ask::AbortMerge);
                        }
                    });
                }
            });
        ui.add_space(4.);
    }

    /// `with_compare` offers to look at both versions first.
    pub fn question(&mut self, ui: &mut Ui, file: &Question, with_compare: bool) {
        let ink = Hue::Amber.colors().2;
        let narrow = ui.available_width() < 760.;
        let now = self.home.keep.get(&file.path).copied();
        let choices = [
            (Take::Mine, "Keep mine".to_owned()),
            (Take::Cloud, format!("Use {}", file.theirs)),
            (Take::Both, "Keep both".to_owned()),
        ];
        let buttons: f32 = choices
            .iter()
            .map(|c| theme::button_width(ui, None, &c.1) + 6.)
            .sum::<f32>()
            + if with_compare {
                theme::button_width(ui, Some(Icon::Compare), "Compare") + 6.
            } else {
                0.
            };
        let (name, _) = words::split(&file.path);
        ui.push_id(&file.path, |ui| {
            let words = |ui: &mut Ui, width: f32| {
                // Beside the comparison itself, the words about it stand above already.
                let what = if with_compare {
                    file.what.as_slice()
                } else {
                    &[]
                };
                let height = (24. + 18. * what.len() as f32).max(36.);
                let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                let first = if what.is_empty() {
                    rect.center().y
                } else {
                    rect.top() + 12.
                };
                let icon = Rect::from_center_size(pos2(rect.left() + 10., first), vec2(18., 18.));
                theme::icons::paint(
                    ui.painter(),
                    icon,
                    if now.is_some() {
                        Icon::Check
                    } else {
                        Icon::Warning
                    },
                    ink,
                    1.5,
                );
                let title = match now {
                    Some(take) if !with_compare => explain(take, "It", &file.theirs),
                    None if !with_compare => "Both of you changed it. Which one stays?".to_owned(),
                    _ => format!("{} both changed {name}", file.who),
                };
                theme::line(
                    ui,
                    pos2(rect.left() + 28., first),
                    rect.width() - 34.,
                    &title,
                    theme::bold(14.),
                    ink,
                );
                for (n, line) in what.iter().enumerate() {
                    theme::line(
                        ui,
                        pos2(rect.left() + 28., rect.top() + 31. + 18. * n as f32),
                        rect.width() - 34.,
                        line,
                        theme::plain(12.5),
                        ink,
                    );
                }
                let spoken = ui.interact(rect, ui.id().with("words"), Sense::hover());
                spoken.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Label,
                        true,
                        format!("{title}. {}", file.what.join(". ")),
                    )
                });
                spoken.on_hover_text(format!(
                    "{}\n{}",
                    words::clean(&file.path.display().to_string()),
                    file.what.join("\n")
                ));
            };
            let mut act = |ui: &mut Ui| {
                ui.spacing_mut().item_spacing.x = 6.;
                for (take, label) in &choices {
                    let chosen = now == Some(*take);
                    if chosen_button(ui, chosen, label)
                        .on_hover_text(explain(*take, &name, &file.theirs))
                        .clicked()
                    {
                        self.home.keep.insert(file.path.clone(), *take);
                    }
                }
                if with_compare
                    && theme::button(ui, Tone::Plain, Some(Icon::Compare), "Compare").clicked()
                {
                    self.compare(&file.path);
                }
            };
            if narrow {
                let width = ui.available_width();
                words(ui, width);
                ui.horizontal(|ui| act(ui));
            } else {
                ui.horizontal(|ui| {
                    let width = ui.available_width() - buttons - 10.;
                    words(ui, width);
                    act(ui);
                });
            }
        });
    }

    fn this_computer(&mut self, ui: &mut Ui, seen: &Arc<Seen>) {
        let body = card(
            ui,
            Icon::Computer,
            "This computer",
            &words::folder(&self.root),
            |ui| {
                if theme::quiet_icon(ui, Icon::Settings, "File types on this computer").clicked() {
                    self.types.open();
                }
                if theme::quiet_icon(ui, Icon::Folder, "Open the project's folder").clicked() {
                    self.ask(Ask::ShowFolder(None));
                }
            },
        );
        let edits: Vec<&Item> = seen.uncommitted().collect();
        let mut list = body;
        if !edits.is_empty() && seen.merging.is_none() {
            let footer = Rect::from_min_max(pos2(body.left(), body.bottom() - 62.), body.max);
            list.max.y = footer.top();
            self.commit_box(&mut place(ui, footer, "commit"), seen);
        }
        let mut ui = place(ui, list, "list");
        scroll(&mut ui, |ui| {
            if !edits.is_empty() {
                self.edits(ui, &edits);
            }
            let to_push = seen.beside.as_ref().map_or(&[][..], |b| &b.to_push);
            let saved: Vec<&Item> = seen
                .files
                .iter()
                .filter(|f| !f.uncommitted && f.changed != Changed::Cloud)
                .collect();
            if !to_push.is_empty() {
                heading(
                    ui,
                    &format!(
                        "{} to push",
                        count(seen.beside.as_ref().map_or(0, |b| b.push), "commit")
                    ),
                );
                for commit in to_push {
                    let undo = seen
                        .undo
                        .as_ref()
                        .is_some_and(|u| u.commit == commit.commit);
                    let (row, taken_back) =
                        commit_row(ui, commit, Whose::Mine, self.now, false, undo);
                    if taken_back {
                        self.ask(Ask::Undo);
                    } else if row.clicked() {
                        self.ask(Ask::History(commit.commit.clone()));
                    }
                }
                for file in &saved {
                    self.file_in_list(ui, file, Side::Here);
                }
            }
            if seen.read_only() && !(edits.is_empty() && to_push.is_empty()) {
                ui.add_space(4.);
                notice::inline(ui, Hue::Grey, "You can view this project and not change it, so your work stays on this computer. Ask its owner if you want to push.");
            }
            for note in &seen.notes {
                ui.add_space(4.);
                notice::inline(ui, Hue::Grey, note);
            }
            if edits.is_empty() && to_push.is_empty() {
                self.nothing_here(ui, seen);
            }
        });
    }

    fn nothing_here(&mut self, ui: &mut Ui, seen: &Seen) {
        let (title, text) = match (seen.begun, seen.linked.is_some()) {
            (true, true) => ("Everything here is in the cloud", "Open a file with your own program and change it. The change appears here by itself."),
            (true, false) => ("Everything here is committed", "Connect this folder to a project in the cloud to share it."),
            (false, _) => ("This folder has no files yet", "Put your designs here, or save one on the website and pull it."),
        };
        empty(ui, Icon::Check, title, text);
        ui.vertical_centered(|ui| {
            if theme::button(ui, Tone::Plain, Some(Icon::Folder), "Open the folder").clicked() {
                self.ask(Ask::ShowFolder(None));
            }
        });
    }

    fn edits(&mut self, ui: &mut Ui, edits: &[&Item]) {
        let chosen = edits
            .iter()
            .filter(|f| !self.home.left_out.contains(&f.path))
            .count();
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
        let all = chosen == edits.len();
        let id = ui.id().with("every file");
        if theme::tick(
            ui,
            id,
            pos2(rect.left() + INSET + 8., rect.center().y),
            all,
            "Choose every file",
        )
        .clicked()
        {
            self.home.left_out = if all {
                edits.iter().map(|f| f.path.clone()).collect()
            } else {
                BTreeSet::new()
            };
        }
        let title = if all {
            "Not committed yet".to_owned()
        } else {
            format!("Not committed yet, {chosen} of {} chosen", edits.len())
        };
        theme::line(
            ui,
            pos2(rect.left() + INSET + 28., rect.center().y),
            rect.width() - 60.,
            &title,
            theme::bold(12.5),
            theme::SECONDARY,
        );
        for file in edits {
            let on = !self.home.left_out.contains(&file.path);
            let (row, ticked) = file_row(ui, file, Side::Here, Some(on));
            if ticked {
                if on {
                    self.home.left_out.insert(file.path.clone());
                } else {
                    self.home.left_out.remove(&file.path);
                }
            } else {
                self.compare_or_menu(&row, file);
            }
        }
        ui.add_space(6.);
    }

    fn file_in_list(&mut self, ui: &mut Ui, file: &Item, side: Side) {
        let (row, _) = file_row(ui, file, side, None);
        self.compare_or_menu(&row, file);
    }

    /// A click compares, and the other button opens a menu, as in every list of files.
    fn compare_or_menu(&mut self, row: &egui::Response, file: &Item) {
        if row.clicked() {
            self.compare(&file.path);
        }
        row.context_menu(|ui| {
            self.file_actions(ui, file, true);
            if ui.input(|i| i.pointer.primary_released()) {
                ui.close_menu();
            }
        });
    }

    fn commit_box(&mut self, ui: &mut Ui, seen: &Arc<Seen>) {
        let rect = ui.max_rect();
        ui.painter().hline(
            rect.x_range(),
            rect.top(),
            Stroke::new(1.0_f32, theme::LINE),
        );
        let chosen = self.home.chosen(seen).count();
        let suggestion = self.home.suggestion(seen);
        let label = format!("Commit {}", count(chosen, "file"));
        let inner = rect.shrink2(vec2(INSET, 13.));
        let mut row = place(ui, inner, "row");
        row.horizontal(|ui| {
            let button = theme::button_width(ui, None, &label);
            let hint = if suggestion.is_empty() {
                "Choose files to commit"
            } else {
                &suggestion
            };
            let field = theme::field(&mut self.home.message, hint)
                .desired_width((ui.available_width() - button - 32.).max(60.))
                .char_limit(500);
            let written = ui
                .add(field)
                .on_hover_text("What did you change? This text goes with the commit.");
            theme::call(ui, &written, "What did you change?");
            let entered = written.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let go = ui
                .add_enabled_ui(chosen > 0, |ui| {
                    theme::button(ui, Tone::Plain, None, &label)
                        .on_hover_text(
                            "Keep a version on this computer. Pushing sends it to the cloud.",
                        )
                        .clicked()
                })
                .inner;
            if chosen > 0 && (go || entered) {
                self.ask(Ask::Commit);
            }
        });
    }

    fn the_cloud(&mut self, ui: &mut Ui, seen: &Arc<Seen>) {
        let page = seen
            .linked
            .as_deref()
            .and_then(trunk::projects::workspace_url);
        let about = match &seen.linked {
            Some(slug) if seen.read_only() => format!("engacademi.org, {slug}, you can view it"),
            Some(slug) => format!("engacademi.org, {slug}"),
            None => "Not connected".into(),
        };
        let body = card(ui, Icon::Cloud, "The cloud", &about, |ui| {
            if let Some(page) = &page {
                if theme::quiet_icon(ui, Icon::Open, "Open the project on the website").clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(page));
                }
            }
        });
        let mut ui = place(ui, body, "list");
        let Some(beside) = &seen.beside else {
            self.not_connected(&mut ui);
            return;
        };
        scroll(&mut ui, |ui| {
            if beside.checked_at.is_none() {
                empty(
                    ui,
                    Icon::Cloud,
                    "Not compared yet",
                    "Trunk looks at the cloud as soon as it can be reached.",
                );
                return;
            }
            if seen.unshared_branch() {
                let with = beside.cloud_branch.as_deref().map_or(String::new(), |b| {
                    format!(" Until then it is compared with {b}.")
                });
                ui.add_space(8.);
                notice::inline(
                    ui,
                    Hue::Grey,
                    &format!(
                        "{} is only on this computer. Pushing brings it to the cloud.{with}",
                        beside.branch
                    ),
                );
            }
            let mut listed: BTreeSet<&Path> = BTreeSet::new();
            let theirs: Vec<&Item> = seen
                .files
                .iter()
                .filter(|f| f.changed != Changed::Here)
                .collect();
            if beside.pull > 0 {
                heading(ui, &format!("{} to pull", count(beside.pull, "commit")));
                for commit in &beside.to_pull {
                    if commit_row(ui, commit, Whose::Theirs, self.now, false, false)
                        .0
                        .clicked()
                    {
                        self.ask(Ask::History(commit.commit.clone()));
                    }
                    for file in theirs
                        .iter()
                        .filter(|f| f.commit.as_ref() == Some(&commit.commit))
                    {
                        listed.insert(&file.path);
                        self.file_in_list(ui, file, Side::Cloud);
                    }
                }
                let rest: Vec<&&Item> = theirs
                    .iter()
                    .filter(|f| !listed.contains(f.path.as_path()))
                    .collect();
                if !rest.is_empty() {
                    heading(ui, "Also different there");
                    for file in rest {
                        self.file_in_list(ui, file, Side::Cloud);
                    }
                }
            } else if seen.recent.is_empty() {
                empty(
                    ui,
                    Icon::Cloud,
                    "The project is empty",
                    "Push your first commit, or save a design on the website.",
                );
                return;
            } else if !seen.unshared_branch() {
                heading(ui, "Nothing new from others");
            }
            let older: Vec<&Revision> = seen
                .recent
                .iter()
                .filter(|r| beside.to_pull.iter().all(|p| p.commit != r.commit))
                .take(12)
                .collect();
            if !older.is_empty() {
                if beside.pull > 0 || seen.unshared_branch() {
                    heading(
                        ui,
                        if beside.pull > 0 {
                            "You have these already"
                        } else {
                            "Latest in the cloud"
                        },
                    );
                }
                for commit in older {
                    if commit_row(ui, commit, Whose::Known, self.now, false, false)
                        .0
                        .clicked()
                    {
                        self.ask(Ask::History(commit.commit.clone()));
                    }
                }
            }
        });
    }
}

/// One commit. The second value says that its button to take it back was pressed.
pub fn commit_row(
    ui: &mut Ui,
    commit: &Revision,
    whose: Whose,
    now: i64,
    chosen: bool,
    undo: bool,
) -> (egui::Response, bool) {
    let subject = words::subject(&commit.subject);
    let when = words::ago(&commit.date, now);
    let about = match whose {
        Whose::Mine => when,
        _ => format!("{}, {when}", words::clean(&commit.author)),
    };
    let (rect, row) = theme::row(
        ui,
        48.,
        ("commit", &commit.commit),
        chosen,
        &format!("{subject}. {about}"),
    );
    if !ui.is_rect_visible(rect) {
        return (row, false);
    }
    let middle = pos2(rect.left() + INSET + 12., rect.center().y);
    let known = whose == Whose::Known;
    match whose {
        Whose::Mine => {
            ui.painter().circle(
                middle,
                12.,
                Color32::WHITE,
                Stroke::new(1.0_f32, theme::BORDER),
            );
            theme::icons::paint(
                ui.painter(),
                Rect::from_center_size(middle, vec2(14., 14.)),
                Icon::Push,
                theme::GREEN,
                1.3,
            );
        }
        _ => theme::face(ui, middle, 25., &commit.author),
    }
    let left = rect.left() + INSET + 34.;
    let mut width = rect.right() - left - if undo { 116. } else { 12. };
    let ink = if known { theme::SECONDARY } else { theme::INK };
    let tags: Vec<String> = commit
        .refs
        .iter()
        .filter_map(|r| r.strip_prefix("tag: "))
        .map(words::clean)
        .collect();
    if !tags.is_empty() {
        let end = theme::chip(
            ui,
            pos2(left + width, rect.center().y),
            &words::a_few(&tags),
            Hue::Grey,
        );
        width = end - left - 8.;
    }
    theme::line(
        ui,
        pos2(left, rect.center().y - 9.),
        width,
        &subject,
        theme::bold(13.5),
        ink,
    );
    theme::line(
        ui,
        pos2(left, rect.center().y + 10.),
        width,
        &about,
        theme::plain(12.5),
        theme::SECONDARY,
    );
    let mut taken_back = false;
    if undo {
        let spot = Rect::from_min_max(
            pos2(rect.right() - 114., rect.center().y - 17.),
            pos2(rect.right() - 10., rect.center().y + 17.),
        );
        let mut spot = ui.new_child(
            UiBuilder::new()
                .max_rect(spot)
                .id_salt(("undo", &commit.commit))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        taken_back = theme::button(&mut spot, Tone::Plain, Some(Icon::Undo), "Undo")
            .on_hover_text("Take this commit back. Your files stay as they are.")
            .clicked();
    }
    (row, taken_back)
}

/// On which side a commit is: only here, only in the cloud, or on both.
#[derive(Clone, Copy, PartialEq)]
pub enum Whose {
    Mine,
    Theirs,
    Known,
}

#[derive(Clone, Copy, PartialEq)]
enum Side {
    Here,
    Cloud,
}

/// A file about which the person has to say something.
pub struct Question {
    path: PathBuf,
    who: String,
    /// What each side did, a line for each.
    what: Vec<String>,
    /// How the other version is called: `the cloud's`, or `idea's`.
    theirs: String,
}

impl Question {
    pub fn ahead(file: &Item) -> Self {
        let other = file
            .author
            .as_deref()
            .map(words::clean)
            .unwrap_or_else(|| "the cloud".into());
        Self {
            path: file.path.clone(),
            who: format!("You and {other}"),
            what: both_words(file),
            theirs: THE_CLOUDS.into(),
        }
    }
    fn merging(path: &Path, seen: &Seen) -> Self {
        if let Some(other) = &seen.merging_with {
            let (here, other) = (
                seen.branch
                    .as_deref()
                    .map_or("this branch".into(), words::clean),
                words::clean(other),
            );
            return Self {
                path: path.to_owned(),
                who: format!("{here} and {other}"),
                what: Vec::new(),
                theirs: format!("{other}'s"),
            };
        }
        match seen.files.iter().find(|f| f.path == path) {
            Some(file) => Self::ahead(file),
            None => Self {
                path: path.to_owned(),
                who: "You and the cloud".into(),
                what: Vec::new(),
                theirs: THE_CLOUDS.into(),
            },
        }
    }
}

fn both_words(file: &Item) -> Vec<String> {
    let side = |whose: &str, words: &[String], state: State| {
        let words = match (words, state) {
            (_, State::Deleted) => "deleted it".to_owned(),
            ([], _) => return None,
            ([one], _) => words::clean(one),
            ([one, rest @ ..], _) => format!("{} and {} more", words::clean(one), rest.len()),
        };
        Some(format!("{whose}: {words}"))
    };
    [
        side("You", &file.words_here, file.here),
        side("The cloud", &file.words_cloud, file.cloud),
    ]
    .into_iter()
    .flatten()
    .collect()
}

const THE_CLOUDS: &str = "the cloud's";

fn explain(take: Take, name: &str, theirs: &str) -> String {
    match take {
        Take::Mine => format!(
            "{name} stays as it is here. {} version remains in history.",
            words::capital(theirs)
        ),
        Take::Cloud => format!("{name} becomes {theirs} version. Yours remains in history."),
        _ => format!("{name} stays as it is here, and {theirs} version goes beside it."),
    }
}

/// The part of the window that belongs to one thing, with an id of its own.
pub fn place(ui: &mut Ui, rect: Rect, id: impl std::hash::Hash) -> Ui {
    ui.new_child(UiBuilder::new().max_rect(rect).id_salt(id))
}

pub fn scroll(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    ui.visuals_mut().clip_rect_margin = 0.;
    let shown = egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.;
            egui::Frame::new()
                .inner_margin(egui::Margin {
                    left: 5,
                    right: 5,
                    top: 4,
                    bottom: 8,
                })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    content(ui);
                });
        });
    let (view, offset) = (shown.inner_rect, shown.state.offset.y);
    if offset > 2. {
        fade(ui, view, true);
    }
    if shown.content_size.y - offset > view.height() + 2. {
        fade(ui, view, false);
    }
}

/// Rows that go on past an edge fade out there, so that a list never looks finished when it is not.
fn fade(ui: &Ui, view: Rect, top: bool) {
    let height = 34.0_f32.min(view.height() / 3.);
    let (edge, inside) = if top {
        (view.top(), view.top() + height)
    } else {
        (view.bottom(), view.bottom() - height)
    };
    let right = view.right() - ui.spacing().scroll.bar_width;
    let mut mesh = egui::Mesh::default();
    for (y, color) in [
        (edge, Color32::WHITE),
        (inside, Color32::from_white_alpha(0)),
    ] {
        mesh.colored_vertex(pos2(view.left(), y), color);
        mesh.colored_vertex(pos2(right, y), color);
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    ui.painter().add(mesh);
    if !top {
        let square =
            Rect::from_center_size(pos2(view.center().x, view.bottom() - 9.), vec2(16., 16.));
        theme::icons::paint(ui.painter(), square, Icon::Down, theme::SECONDARY, 1.6);
    }
}

/// One of the two sides. Returns the place below its bar.
pub fn card(
    ui: &mut Ui,
    icon: Icon,
    title: &str,
    about: &str,
    tools: impl FnOnce(&mut Ui),
) -> Rect {
    let rect = ui.max_rect();
    ui.painter().add(theme::panel().paint(rect));
    let bar = Rect::from_min_size(rect.min + vec2(1., 1.), vec2(rect.width() - 2., BAR));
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
    ui.painter().hline(
        bar.x_range(),
        bar.bottom(),
        Stroke::new(1.0_f32, theme::LINE),
    );
    let square = Rect::from_center_size(
        pos2(bar.left() + INSET + 11., bar.center().y),
        vec2(23., 23.),
    );
    theme::icons::paint(ui.painter(), square, icon, theme::GREEN, 1.6);
    let mut corner = ui.new_child(
        UiBuilder::new()
            .max_rect(bar.shrink2(vec2(9., 0.)))
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    tools(&mut corner);
    let (left, right) = (
        square.right() + 11.,
        corner.min_rect().left().min(bar.right() - 9.) - 8.,
    );
    let title = theme::line(
        ui,
        pos2(left, bar.center().y),
        right - left,
        title,
        theme::bold(15.),
        theme::INK,
    );
    theme::line(
        ui,
        pos2(title.right() + 10., bar.center().y + 1.),
        right - title.right() - 10.,
        about,
        theme::plain(12.5),
        theme::SECONDARY,
    );
    Rect::from_min_max(
        pos2(rect.left() + 1., bar.bottom() + 1.),
        rect.max - vec2(1., 1.),
    )
}

pub fn heading(ui: &mut Ui, text: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
    theme::line(
        ui,
        pos2(rect.left() + INSET - 4., rect.center().y + 1.),
        rect.width() - 20.,
        text,
        theme::bold(12.5),
        theme::SECONDARY,
    );
}

/// One file, with what changed in it. The second value says that its tick was pressed.
fn file_row(ui: &mut Ui, file: &Item, side: Side, ticked: Option<bool>) -> (egui::Response, bool) {
    let (name, folder) = words::split(&file.path);
    let (state, what) = match side {
        Side::Here => (file.here, &file.words_here),
        Side::Cloud => (file.cloud, &file.words_cloud),
    };
    let detail = match what.as_slice() {
        [] => folder.clone(),
        [one] => words::clean(one),
        [one, rest @ ..] => format!("{} and {} more", words::clean(one), rest.len()),
    };
    let label = format!("Compare {name}. {detail}");
    let (rect, row) = theme::row(
        ui,
        if detail.is_empty() { 36. } else { 48. },
        ("file", side == Side::Here, &file.path),
        false,
        &label,
    );
    let mut left = rect.left() + INSET;
    let mut pressed = false;
    if let Some(on) = ticked {
        let id = row.id.with("tick");
        pressed = theme::tick(
            ui,
            id,
            pos2(left + 8., rect.center().y),
            on,
            &format!("Commit {name}"),
        )
        .clicked();
        left += 30.;
    } else {
        left += 34.;
    }
    theme::paint_kind(ui, pos2(left + 8., rect.center().y), &name);
    left += 28.;
    let mut right = pos2(rect.right() - 10., rect.center().y);
    let mut mark = |text: &str, hue: Hue| right.x = theme::chip(ui, right, text, hue) - 6.;
    match (file.changed, file.combines) {
        (Changed::Both, false) => mark("Both changed", Hue::Amber),
        (Changed::Both, true) => mark("Both, fits together", Hue::Green),
        _ => {}
    }
    match state {
        State::New => mark("New", Hue::Green),
        State::Deleted => mark("Deleted", Hue::Red),
        State::Edited => {}
    }
    let width = right.x - left;
    let up = if detail.is_empty() { 0. } else { -9. };
    theme::line(
        ui,
        pos2(left, rect.center().y + up),
        width,
        &name,
        theme::bold(13.5),
        theme::INK,
    );
    if !detail.is_empty() {
        theme::line(
            ui,
            pos2(left, rect.center().y + 10.),
            width,
            &detail,
            theme::plain(12.5),
            theme::SECONDARY,
        );
    }
    let mut hover = words::clean(&file.path.display().to_string());
    for line in what.iter().take(12) {
        hover.push('\n');
        hover.push_str(&words::clean(line));
    }
    if file.changed == Changed::Both && file.combines {
        hover.push_str(
            "\nBoth sides changed it, in different places. Trunk combines them when you pull.",
        );
    }
    (row.on_hover_text(hover), pressed)
}

pub fn empty(ui: &mut Ui, icon: Icon, title: &str, text: &str) {
    ui.add_space((ui.ctx().screen_rect().height() * 0.05).max(14.));
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 6.;
        let (rect, _) = ui.allocate_exact_size(vec2(44., 44.), Sense::hover());
        ui.painter().circle_filled(rect.center(), 22., theme::BAR);
        theme::icons::paint(ui.painter(), rect.shrink(11.), icon, theme::GREEN, 1.7);
        ui.label(theme::strong(title, 15.));
        ui.scope(|ui| {
            ui.set_max_width(330.);
            ui.add(
                egui::Label::new(theme::soft(text))
                    .wrap()
                    .halign(egui::Align::Center),
            );
        });
        ui.add_space(4.);
    });
}

fn chosen_button(ui: &mut Ui, chosen: bool, text: &str) -> egui::Response {
    let response = theme::button(
        ui,
        if chosen { Tone::Primary } else { Tone::Plain },
        None,
        text,
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::RadioButton, true, chosen, text)
    });
    response
}

/// The way between the two sides, with what is waiting to go each way.
fn between(ui: &Ui, rect: Rect, seen: &Seen, plan: &Plan) {
    if seen.linked.is_none() {
        return;
    }
    let pushes = if plan.read_only {
        0
    } else {
        plan.push + usize::from(plan.files > 0)
    };
    let middle = rect.top() + (rect.height() * 0.3).clamp(70., 190.);
    for (up, n, word) in [(true, pushes, "push"), (false, plan.pull, "pull")] {
        let y = middle + if up { -34. } else { 34. };
        let active = n > 0;
        let color = if active {
            theme::EVERGREEN
        } else {
            Color32::from_rgb(190, 206, 190)
        };
        let (left, right) = (rect.left() + 13., rect.right() - 13.);
        let (tail, tip) = if up { (left, right) } else { (right, left) };
        arrow(
            ui.painter(),
            pos2(tail, y),
            pos2(tip, y),
            color,
            if active { 2.2 } else { 1.6 },
        );
        let ink = if active {
            theme::INK
        } else {
            Color32::from_rgb(142, 162, 146)
        };
        let text = if active {
            format!("{word} {n}")
        } else {
            word.to_owned()
        };
        ui.painter().text(
            pos2(rect.center().x, y - 14.),
            Align2::CENTER_CENTER,
            text,
            theme::bold(13.),
            ink,
        );
    }
}
