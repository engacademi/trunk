//! The branches of a project, here and in the cloud: make one, go to it, merge it, tidy up.
use super::{
    desk::{menu_item, Ask, Confirm, Desk, Page},
    home::{self, place, scroll},
    seen::Seen,
    sharing::Step,
    theme::{self, Hue, Icon, Tone},
    words,
};
use eframe::egui::{self, pos2, vec2, Key, Rect, Sense, Stroke, Ui};
use std::{collections::BTreeMap, sync::Arc};
use trunk::project::Branch;

#[derive(Default)]
pub struct Branches {
    find: String,
    /// The name of a branch that is being made.
    new: Option<String>,
    /// A branch that is getting another name, and that name so far.
    renaming: Option<(String, String)>,
    /// The field that was just opened wants the keyboard.
    focus: bool,
}

/// A branch as this computer has it, and as the cloud has it.
struct Line<'s> {
    name: &'s str,
    here: Option<&'s Branch>,
    cloud: Option<&'s Branch>,
}

impl<'s> Line<'s> {
    /// The one to describe: what is on this computer, or what the cloud has when it is only there.
    fn newest(&self) -> &'s Branch {
        self.here.or(self.cloud).expect("it is somewhere")
    }
    fn current(&self) -> bool {
        self.here.is_some_and(|b| b.current)
    }
}

/// The branch that is open first, then the newest.
fn lines<'s>(seen: &'s Seen, find: &str) -> Vec<Line<'s>> {
    let mut found: BTreeMap<&str, Line> = BTreeMap::new();
    for branch in &seen.branches {
        found.insert(
            &branch.name,
            Line {
                name: &branch.name,
                here: Some(branch),
                cloud: None,
            },
        );
    }
    for branch in &seen.shared {
        found
            .entry(&branch.name)
            .or_insert(Line {
                name: &branch.name,
                here: None,
                cloud: None,
            })
            .cloud = Some(branch);
    }
    let find = find.trim().to_lowercase();
    let mut lines: Vec<Line> = found
        .into_values()
        .filter(|l| l.name.to_lowercase().contains(&find))
        .collect();
    lines.sort_by(|a, b| (!a.current(), &b.newest().date).cmp(&(!b.current(), &a.newest().date)));
    lines
}

/// What people type, as a name that a branch can have.
fn tidy(typed: &str) -> String {
    typed.split_whitespace().collect::<Vec<_>>().join("-")
}

impl Desk {
    /// The list behind the button that names the branch.
    pub fn branch_menu(&mut self, ui: &mut Ui, button: &egui::Response, seen: &Arc<Seen>) {
        let menu = ui.id().with("branches");
        if button.clicked() {
            self.branches.find.clear();
            ui.memory_mut(|m| m.toggle_popup(menu));
        }
        let mut done = false;
        egui::popup_below_widget(
            ui,
            menu,
            button,
            egui::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                ui.set_min_width(330.);
                ui.set_max_width(330.);
                let many = seen.branches.len().max(seen.shared.len()) > 6;
                if many {
                    let field =
                        theme::search_field(ui, &mut self.branches.find, "Find a branch", 330.);
                    if button.clicked() {
                        field.request_focus();
                    }
                    ui.add_space(4.);
                }
                egui::ScrollArea::vertical()
                    .max_height(300.)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.;
                        for line in lines(seen, if many { &self.branches.find } else { "" }) {
                            let name = words::clean(line.name);
                            let about = match (line.here, seen.linked.is_some()) {
                                (None, _) => "in the cloud".to_owned(),
                                (Some(b), true) if b.push.is_none() => "only here".to_owned(),
                                (Some(b), _) => waiting(b).unwrap_or_default(),
                            };
                            let (rect, row) = theme::row(
                                ui,
                                36.,
                                ("branch", line.name),
                                line.current(),
                                &format!("Switch to {name}"),
                            );
                            let icon = Rect::from_center_size(
                                pos2(rect.left() + 18., rect.center().y),
                                vec2(16., 16.),
                            );
                            theme::icon(
                                ui,
                                icon,
                                if line.current() {
                                    Icon::Check
                                } else {
                                    Icon::Branch
                                },
                                theme::SECONDARY,
                            );
                            let room = rect.width() * 0.42;
                            let galley = ui.painter().layout_no_wrap(
                                about.clone(),
                                theme::plain(12.),
                                theme::SECONDARY,
                            );
                            let end = rect.right() - 10. - galley.size().x.min(room);
                            theme::line(
                                ui,
                                pos2(end, rect.center().y),
                                room,
                                &about,
                                theme::plain(12.),
                                theme::SECONDARY,
                            );
                            theme::line(
                                ui,
                                pos2(rect.left() + 34., rect.center().y),
                                end - rect.left() - 42.,
                                &name,
                                theme::bold(13.5),
                                theme::INK,
                            );
                            if row.clicked() {
                                done = true;
                                if !line.current() {
                                    self.ask(Ask::Change(Step::Switch(line.name.to_owned())));
                                }
                            }
                        }
                    });
                ui.separator();
                if menu_item(ui, Some(Icon::Plus), "New branch…", false).clicked() {
                    (done, self.page) = (true, Page::Branches);
                    self.branches.start();
                }
                if menu_item(ui, Some(Icon::Branch), "All branches", false).clicked() {
                    (done, self.page) = (true, Page::Branches);
                }
            },
        );
        if done {
            ui.memory_mut(|m| m.close_popup());
        }
    }

    pub fn branches(&mut self, ui: &mut Ui, seen: &Arc<Seen>) {
        let area = ui.available_rect_before_wrap();
        let width = area.width().min(980.);
        let rect = Rect::from_min_size(
            pos2(area.center().x - width / 2., area.top()),
            vec2(width, area.height()),
        );
        let mut ui_card = place(ui, rect, "branches");
        let body = home::card(&mut ui_card, Icon::Branch, "Branches", "", |ui| {
            if theme::button(ui, Tone::Primary, Some(Icon::Plus), "New branch").clicked() {
                self.branches.start();
            }
        });
        let mut ui_body = place(&mut ui_card, body, "body");
        scroll(&mut ui_body, |ui| {
            egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 10, top: 6, bottom: 4 }).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.add(egui::Label::new(theme::soft("A branch is a line of work of its own. Try something there without touching the rest, and merge it when it is good.")).wrap());
            });
            self.new_branch(ui, seen);
            if seen.branches.len().max(seen.shared.len()) > 6 {
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(9, 4))
                    .show(ui, |ui| {
                        let width = ui.available_width().min(320.);
                        theme::search_field(ui, &mut self.branches.find, "Find a branch", width);
                    });
            }
            let find = self.branches.find.clone();
            let lines = lines(seen, &find);
            if lines.is_empty() {
                let text = if seen.branches.is_empty() {
                    "The first commit makes the first branch."
                } else {
                    "No branch has this in its name."
                };
                home::empty(ui, Icon::Branch, "Nothing here", text);
            }
            for line in &lines {
                self.branch_row(ui, seen, line);
            }
        });
        ui.allocate_rect(area, Sense::hover());
    }

    fn new_branch(&mut self, ui: &mut Ui, seen: &Seen) {
        let Some(mut typed) = self.branches.new.take() else {
            return;
        };
        let from = seen.branch.as_deref().map_or("here".into(), words::clean);
        let edits = seen.uncommitted().count();
        let along = if edits == 0 {
            String::new()
        } else {
            format!(
                " Your {} not committed yet come along.",
                words::count(edits, "change")
            )
        };
        match self.naming(
            ui,
            "new",
            &mut typed,
            "Create",
            &format!("It begins where {from} is now.{along}"),
        ) {
            Some(true) => self.ask(Ask::NewBranch(tidy(&typed))),
            Some(false) => {}
            None => self.branches.new = Some(typed),
        }
    }

    /// A field for a name with its button. Some when the person is done with it: whether they want it.
    fn naming(
        &mut self,
        ui: &mut Ui,
        id: &str,
        typed: &mut String,
        verb: &str,
        about: &str,
    ) -> Option<bool> {
        let mut answer = None;
        egui::Frame::new()
            .fill(theme::HOVER)
            .stroke(Stroke::new(1.0_f32, theme::LINE))
            .corner_radius(10)
            .inner_margin(12)
            .outer_margin(egui::Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.push_id(id, |ui| {
                    ui.set_width(ui.available_width());
                    let name = tidy(typed);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.;
                        let buttons = theme::button_width(ui, None, verb)
                            + theme::button_width(ui, None, "Cancel")
                            + 18.;
                        let width = (ui.available_width() - buttons - 24.).clamp(80., 420.);
                        let field = ui.add(
                            theme::field(typed, "Name, such as new-gate-driver")
                                .desired_width(width)
                                .char_limit(120),
                        );
                        theme::call(ui, &field, "Name of the branch");
                        if std::mem::take(&mut self.branches.focus) {
                            field.request_focus();
                        }
                        let entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        let pressed = ui
                            .add_enabled_ui(!name.is_empty(), |ui| {
                                theme::button(ui, Tone::Primary, None, verb).clicked()
                            })
                            .inner;
                        if !name.is_empty() && (pressed || entered) {
                            answer = Some(true);
                        }
                        if theme::button(ui, Tone::Plain, None, "Cancel").clicked()
                            || ui.input(|i| i.key_pressed(Key::Escape))
                        {
                            answer = Some(false);
                        }
                    });
                    let called = if name.is_empty() || name == typed.trim() {
                        String::new()
                    } else {
                        format!("It will be called {name}. ")
                    };
                    ui.add_space(4.);
                    ui.add(egui::Label::new(theme::soft(format!("{called}{about}"))).wrap());
                });
            });
        answer
    }

    fn branch_row(&mut self, ui: &mut Ui, seen: &Arc<Seen>, line: &Line) {
        if let Some((old, mut typed)) = self.branches.renaming.take_if(|(old, _)| old == line.name)
        {
            let about = format!(
                "{} gets this name on this computer. In the cloud it keeps its name.",
                words::clean(&old)
            );
            match self.naming(ui, "rename", &mut typed, "Rename", &about) {
                Some(true) => self.ask(Ask::RenameBranch(old, tidy(&typed))),
                Some(false) => {}
                None => self.branches.renaming = Some((old, typed)),
            }
            return;
        }
        let (name, branch, current) = (words::clean(line.name), line.newest(), line.current());
        let (rect, row) = theme::row(ui, 58., ("branch", line.name), current, &name);
        let circle = pos2(rect.left() + 28., rect.center().y);
        ui.painter().circle(
            circle,
            15.,
            if current {
                theme::EVERGREEN
            } else {
                theme::BAR
            },
            Stroke::NONE,
        );
        let icon = Rect::from_center_size(circle, vec2(16., 16.));
        theme::icon(
            ui,
            icon,
            if current { Icon::Check } else { Icon::Branch },
            if current {
                egui::Color32::WHITE
            } else {
                theme::GREEN
            },
        );

        let mut tools = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(vec2(10., 4.)))
                .id_salt(("tools", line.name))
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        tools.spacing_mut().item_spacing.x = 5.;
        self.one_branch_menu(&mut tools, seen, line);
        if !current
            && theme::button(&mut tools, Tone::Plain, None, "Switch")
                .on_hover_text(format!("Your folder shows {name} from then on."))
                .clicked()
        {
            self.ask(Ask::Change(Step::Switch(line.name.to_owned())));
        }
        let mut right = tools.min_rect().left() - 8.;
        let left = rect.left() + 54.;
        let mut chips: Vec<(String, Hue)> = Vec::new();
        chips.extend(line.here.and_then(waiting).map(|words| (words, Hue::Amber)));
        match (line.here.is_some(), line.cloud.is_some()) {
            (true, false) if seen.linked.is_some() => {
                chips.push(("Only on this computer".into(), Hue::Grey))
            }
            (false, true) => chips.push(("In the cloud".into(), Hue::Grey)),
            _ if current => chips.push(("You are here".into(), Hue::Green)),
            _ => {}
        }
        for (text, hue) in chips {
            // The name matters more than what is said about it.
            if right - theme::chip_width(ui, &text) - left > 150. {
                right = theme::chip(ui, pos2(right, rect.center().y), &text, hue) - 6.;
            }
        }
        theme::line(
            ui,
            pos2(left, rect.center().y - 10.),
            right - left - 6.,
            &name,
            theme::bold(14.5),
            theme::INK,
        );
        let about = format!(
            "{}, {}, {}",
            words::subject(&branch.subject),
            words::clean(&branch.author),
            words::ago(&branch.date, self.now)
        );
        theme::line(
            ui,
            pos2(left, rect.center().y + 11.),
            right - left - 6.,
            &about,
            theme::plain(12.5),
            theme::SECONDARY,
        );
        if row.double_clicked() && !current {
            self.ask(Ask::Change(Step::Switch(line.name.to_owned())));
        }
    }

    fn one_branch_menu(&mut self, ui: &mut Ui, seen: &Seen, line: &Line) {
        let button = theme::quiet_icon(
            ui,
            Icon::More,
            &format!("More for {}", words::clean(line.name)),
        );
        let menu = ui.id().with(("more for", line.name));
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
                if let Some(current) = seen.branch.as_deref().filter(|_| !line.current()) {
                    if menu_item(
                        ui,
                        Some(Icon::Merge),
                        &format!("Merge it into {}", words::clean(current)),
                        false,
                    )
                    .clicked()
                    {
                        // The one here has everything that was pulled. A branch that is only in the cloud comes from there.
                        let source = if line.here.is_some() {
                            line.name.to_owned()
                        } else {
                            format!("trunk/{}", line.name)
                        };
                        self.ask(Ask::Change(Step::Merge(source)));
                    }
                }
                if let Some(page) = seen
                    .linked
                    .as_deref()
                    .filter(|_| line.cloud.is_some())
                    .and_then(|slug| page_of(slug, line.name, None))
                {
                    if menu_item(ui, Some(Icon::Open), "Open on the website", false).clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(page));
                    }
                }
                if line.here.is_some() {
                    if menu_item(ui, Some(Icon::Text), "Rename…", false).clicked() {
                        self.branches.renaming = Some((line.name.to_owned(), line.name.to_owned()));
                        self.branches.focus = true;
                    }
                    if !line.current()
                        && menu_item(ui, Some(Icon::Trash), "Delete from this computer…", false)
                            .clicked()
                    {
                        self.confirm = Some(Confirm::DeleteBranch(line.name.to_owned()));
                    }
                }
            },
        );
    }
}

impl Branches {
    fn start(&mut self) {
        (self.new, self.renaming, self.focus) = (Some(String::new()), None, true);
    }
}

/// What a branch has that the other side does not: "2 to push, 1 to pull".
fn waiting(branch: &Branch) -> Option<String> {
    let parts = [(branch.push, "push"), (branch.pull, "pull")];
    let words: Vec<String> = parts
        .iter()
        .filter_map(|(n, word)| Some(format!("{} to {word}", n.filter(|n| *n > 0)?)))
        .collect();
    (!words.is_empty()).then(|| words.join(", "))
}

/// The website's page of a branch, or of one file on it by the name that Git has for it.
pub fn page_of(slug: &str, branch: &str, path: Option<&str>) -> Option<String> {
    let page = format!("{}/version-control", trunk::projects::workspace_url(slug)?);
    let place = [("view", "files"), ("ref", branch)];
    let place = place.into_iter().chain(path.map(|path| ("path", path)));
    Some(url::Url::parse_with_params(&page, place).ok()?.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_name_becomes_one_that_a_branch_can_have() {
        assert_eq!(tidy("  new gate   driver "), "new-gate-driver");
        assert_eq!(tidy("idea/24-volt"), "idea/24-volt");
        assert_eq!(tidy("  "), "");
    }

    #[test]
    fn the_page_of_a_branch_keeps_odd_names_together() {
        let file = page_of("motor", "main", Some("Parts & more/a#1.kicad_sch")).unwrap();
        assert!(
            file.ends_with("&ref=main&path=Parts+%26+more%2Fa%231.kicad_sch"),
            "{file}"
        );
        let page = page_of("motor", "a&ref=main#x", None).unwrap();
        assert!(
            page.ends_with("/version-control?view=files&ref=a%26ref%3Dmain%23x"),
            "{page}"
        );
    }
}
