//! Every file that differs, one at a time: the version here beside the one in the cloud.
use super::{
    desk::{menu_item, Ask, Desk},
    home::{self, place, scroll, Question},
    open,
    seen::{Item, Seen, State},
    theme::{self, Hue, Icon, Names, Tone, Version},
    versions::{Side, Subject, Versions},
    words,
};
use eframe::egui::{self, pos2, vec2, Key, Modifiers, Rect, Sense, Stroke, Ui};
use std::{path::PathBuf, sync::Arc};
use trunk::cloud::{Changed, Which};

const HERE_AND_CLOUD: Names = Names {
    title: ["This computer", "The cloud"],
    only: ["Only here", "Only in the cloud"],
};
const NOW_AND_COMMIT: Names = Names {
    title: ["Now", "Last commit"],
    only: ["New", "Deleted"],
};

/// The file that is looked at.
#[derive(Default)]
pub struct Compare {
    pub path: Option<PathBuf>,
    versions: Versions,
}

impl Desk {
    pub fn compare(&mut self, path: &std::path::Path) {
        self.compare.path = Some(path.to_owned());
    }

    /// Arrow keys go through the files, and Escape goes back.
    pub fn compare_keys(&mut self, ctx: &egui::Context) {
        let Some(path) = self.compare.path.clone() else {
            return;
        };
        if ctx.wants_keyboard_input() {
            return;
        }
        let pressed = |keys: &[Key]| {
            ctx.input_mut(|i| keys.iter().any(|k| i.consume_key(Modifiers::NONE, *k)))
        };
        if pressed(&[Key::Escape]) {
            if !self.compare.versions.leave_focus() {
                self.compare.path = None;
            }
            return;
        }
        let step = i32::from(pressed(&[Key::ArrowDown, Key::J]))
            - i32::from(pressed(&[Key::ArrowUp, Key::K]));
        let Some(seen) = self.seen.clone().filter(|_| step != 0) else {
            return;
        };
        let files: Vec<&Item> = listed(&seen);
        let now = files.iter().position(|f| f.path == path).unwrap_or(0) as i32;
        let next = (now + step).clamp(0, files.len() as i32 - 1);
        if let Some(file) = files.get(next as usize) {
            self.compare.path = Some(file.path.clone());
        }
    }

    pub fn comparison(&mut self, ui: &mut Ui, seen: &Arc<Seen>, path: &std::path::Path) {
        let area = ui.available_rect_before_wrap();
        let list = if area.width() > 900. { 262. } else { 0. };
        if list > 0. {
            let left = Rect::from_min_size(area.min, vec2(list, area.height()));
            self.file_list(&mut place(ui, left, "files"), seen, path);
        }
        let right = Rect::from_min_max(
            pos2(
                area.left() + if list > 0. { list + 12. } else { 0. },
                area.top(),
            ),
            area.max,
        );
        let mut ui_right = place(ui, right, "versions");
        match seen.files.iter().find(|f| f.path == path) {
            Some(file) => self.one_file(&mut ui_right, seen, file),
            None => {
                ui_right.painter().add(theme::panel().paint(right));
                home::empty(
                    &mut ui_right,
                    Icon::Check,
                    "This file is the same on both sides now",
                    "Choose another one, or go back.",
                );
                ui_right.vertical_centered(|ui| {
                    if theme::button(ui, Tone::Plain, Some(Icon::Back), "Back").clicked() {
                        self.compare.path = None;
                    }
                });
            }
        }
        ui.allocate_rect(area, Sense::hover());
    }

    fn file_list(&mut self, ui: &mut Ui, seen: &Arc<Seen>, path: &std::path::Path) {
        let rect = ui.max_rect();
        ui.painter().add(theme::panel().paint(rect));
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 46.));
        let mut top = place(ui, bar.shrink2(vec2(8., 6.)), "bar");
        if menu_item(&mut top, Some(Icon::Back), "All changes", false).clicked() {
            self.compare.path = None;
        }
        ui.painter().hline(
            bar.x_range(),
            bar.bottom(),
            Stroke::new(1.0_f32, theme::LINE),
        );
        let mut ui = place(
            ui,
            Rect::from_min_max(bar.left_bottom() + vec2(1., 1.), rect.max - vec2(1., 1.)),
            "list",
        );
        scroll(&mut ui, |ui| {
            let mut group = None;
            for file in listed(seen) {
                let title = match (file.changed, file.needs_a_choice()) {
                    (_, true) => "Needs a choice",
                    (Changed::Both, _) => "Changed on both sides",
                    (Changed::Here, _) => "You changed",
                    (Changed::Cloud, _) => "Changed in the cloud",
                };
                if group != Some(title) {
                    home::heading(ui, title);
                    group = Some(title);
                }
                let (name, folder) = words::split(&file.path);
                let (row, response) = theme::row(
                    ui,
                    40.,
                    ("file", &file.path),
                    file.path == path,
                    &format!("Compare {name}"),
                );
                theme::paint_kind(ui, pos2(row.left() + 20., row.center().y), &name);
                let width = row.width() - 46.;
                if folder.is_empty() {
                    theme::line(
                        ui,
                        pos2(row.left() + 36., row.center().y),
                        width,
                        &name,
                        theme::bold(13.),
                        theme::INK,
                    );
                } else {
                    theme::line(
                        ui,
                        pos2(row.left() + 36., row.center().y - 8.),
                        width,
                        &name,
                        theme::bold(13.),
                        theme::INK,
                    );
                    theme::line(
                        ui,
                        pos2(row.left() + 36., row.center().y + 9.),
                        width,
                        &folder,
                        theme::plain(11.5),
                        theme::SECONDARY,
                    );
                }
                if response.clicked() {
                    self.compare.path = Some(file.path.clone());
                }
            }
        });
    }

    fn one_file(&mut self, ui: &mut Ui, seen: &Arc<Seen>, file: &Item) {
        let rect = ui.max_rect();
        ui.painter().add(theme::panel().paint(rect));
        let mut ui = place(ui, rect.shrink(1.), "file");
        ui.set_clip_rect(rect.shrink(1.).intersect(ui.clip_rect()));
        ui.spacing_mut().item_spacing.y = 0.;
        self.file_bar(&mut ui, file);
        self.what_changed(&mut ui, file);
        if file.needs_a_choice() {
            egui::Frame::new()
                .fill(Hue::Amber.colors().0)
                .inner_margin(egui::Margin::symmetric(12, 6))
                .show(&mut ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.question(ui, &Question::ahead(file), false);
                });
        }
        let linked = seen.beside.as_ref().is_some_and(|b| b.cloud.is_some());
        let sides = if linked {
            [Side::Which(Which::Working), Side::Which(Which::Cloud)]
        } else {
            [Side::Which(Which::Working), Side::Which(Which::Committed)]
        };
        let subject = Subject {
            path: file.path.clone(),
            old_path: None,
            design: file.design.clone(),
            sides,
            contents: file.contents.clone(),
            size: file.size,
        };
        self.compare.versions.want(ui.ctx(), &self.root, subject);
        let height = rect.bottom() - 2. - ui.next_widget_position().y;
        self.compare.versions.show(
            &mut ui,
            if linked {
                &HERE_AND_CLOUD
            } else {
                &NOW_AND_COMMIT
            },
            height,
        );
    }

    fn file_bar(&mut self, ui: &mut Ui, file: &Item) {
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.), Sense::hover());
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
        right.spacing_mut().item_spacing.x = 5.;
        self.file_menu(&mut right, file);
        let there = file.here != State::Deleted
            && (file.changed != Changed::Cloud || file.cloud != State::New);
        if there {
            if theme::quiet_icon(&mut right, Icon::Folder, "Show in its folder").clicked() {
                self.ask(Ask::ShowFolder(Some(file.path.clone())));
            }
            let icon = Some(Icon::Open);
            if open::can_open(&file.path)
                && theme::button(&mut right, Tone::Plain, icon, &opening(&file.path)).clicked()
            {
                self.ask(Ask::OpenFile(file.path.clone()));
            }
        }
        let end = right.min_rect().left() - 10.;
        let mut left = bar.left() + 10.;
        if ui.ctx().screen_rect().width() <= 930. {
            let mut back = place(
                ui,
                Rect::from_min_size(pos2(left, bar.top() + 9.), vec2(28., 28.)),
                "back",
            );
            if theme::quiet_icon(&mut back, Icon::Back, "All changes (Esc)").clicked() {
                self.compare.path = None;
            }
            left += 34.;
        }
        let (name, folder) = words::split(&file.path);
        theme::paint_kind(ui, pos2(left + 12., bar.center().y), &name);
        let shown = theme::line(
            ui,
            pos2(left + 30., bar.center().y),
            end - left - 30.,
            &name,
            theme::bold(15.),
            theme::INK,
        );
        theme::line(
            ui,
            pos2(shown.right() + 10., bar.center().y + 1.),
            end - shown.right() - 14.,
            &folder,
            theme::plain(12.5),
            theme::SECONDARY,
        );
    }

    fn file_menu(&mut self, ui: &mut Ui, file: &Item) {
        let button = theme::quiet_icon(ui, Icon::More, "More for this file");
        let menu = ui.id().with(("more", &file.path));
        if button.clicked() {
            ui.memory_mut(|m| m.toggle_popup(menu));
        }
        egui::popup_below_widget(
            ui,
            menu,
            &button,
            egui::PopupCloseBehavior::CloseOnClick,
            |ui| {
                self.file_actions(ui, file, false);
            },
        );
    }

    /// What can be done with a file. `all` also has what stands beside this menu as buttons.
    pub fn file_actions(&mut self, ui: &mut Ui, file: &Item, all: bool) {
        ui.set_min_width(260.);
        let here = file.here != State::Deleted
            && (file.changed != Changed::Cloud || file.cloud != State::New);
        if all && here {
            if open::can_open(&file.path)
                && menu_item(ui, Some(Icon::Open), &opening(&file.path), false).clicked()
            {
                self.ask(Ask::OpenFile(file.path.clone()));
            }
            if menu_item(ui, Some(Icon::Folder), "Show in its folder", false).clicked() {
                self.ask(Ask::ShowFolder(Some(file.path.clone())));
            }
        }
        if file.changed != Changed::Here
            && file.cloud != State::Deleted
            && menu_item(ui, Some(Icon::Save), "Save the cloud's version as…", false).clicked()
        {
            self.ask(Ask::SaveCloud(file.path.clone()));
        }
        if menu_item(ui, Some(Icon::Clock), "History of this file", false).clicked() {
            self.ask(Ask::FileHistory(super::history::followed(
                &file.path,
                file.design.as_deref(),
            )));
        }
        if let Some(page) = self.page_of_file(file) {
            if menu_item(ui, Some(Icon::Website), "Open on the website", false).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(page));
            }
        }
        if file.uncommitted
            && menu_item(ui, Some(Icon::Undo), "Discard my changes…", false).clicked()
        {
            self.confirm = Some(super::desk::Confirm::Discard(vec![file.path.clone()]));
        }
    }

    /// None for a file that is not in the cloud.
    fn page_of_file(&self, file: &Item) -> Option<String> {
        let only_here = file.changed == Changed::Here && file.here == State::New;
        if only_here || file.cloud == State::Deleted {
            return None;
        }
        let seen = self.seen.as_ref()?;
        let branch = seen.beside.as_ref()?.cloud_branch.as_deref()?;
        let path = file.design.as_deref().or(file.path.to_str())?;
        super::branches::page_of(seen.linked.as_deref()?, branch, Some(path))
    }

    /// Who changed what, in words, above the pictures.
    fn what_changed(&mut self, ui: &mut Ui, file: &Item) {
        let mut lines: Vec<(Version, String, String)> = Vec::new();
        if file.changed != Changed::Cloud {
            let what = said(&file.words_here, file.here);
            let when = if file.uncommitted {
                ", not committed yet"
            } else {
                ""
            };
            lines.push((Version::Left, format!("You{when}"), what));
        }
        if file.changed != Changed::Here {
            let who = file
                .author
                .as_deref()
                .map(words::clean)
                .unwrap_or_else(|| "Somebody".into());
            let when = file
                .date
                .as_deref()
                .map(|d| format!(", {}", words::ago(d, self.now)))
                .unwrap_or_default();
            lines.push((
                Version::Right,
                format!("{who}{when}"),
                said(&file.words_cloud, file.cloud),
            ));
        }
        let (rect, response) = ui.allocate_exact_size(
            vec2(ui.available_width(), 26. * lines.len() as f32 + 8.),
            Sense::hover(),
        );
        let mut spoken = String::new();
        for (n, (version, who, what)) in lines.iter().enumerate() {
            let y = rect.top() + 4. + 26. * n as f32 + 13.;
            let dot = Rect::from_center_size(pos2(rect.left() + 17., y), vec2(8., 8.));
            ui.painter().rect_filled(dot, 2, version.line());
            let shown = theme::line(
                ui,
                pos2(dot.right() + 8., y),
                rect.width() * 0.4,
                who,
                theme::bold(13.),
                theme::INK,
            );
            theme::line(
                ui,
                pos2(shown.right() + 10., y),
                rect.right() - shown.right() - 24.,
                what,
                theme::plain(13.),
                theme::SECONDARY,
            );
            spoken.push_str(&format!("{who}: {what}. "));
        }
        ui.painter().hline(
            rect.x_range(),
            rect.bottom(),
            Stroke::new(1.0_f32, theme::LINE),
        );
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, &spoken));
        let all: Vec<String> = file
            .words_here
            .iter()
            .chain(&file.words_cloud)
            .take(30)
            .map(|w| words::clean(w))
            .collect();
        if all.len() > 2 {
            response.on_hover_text(all.join("\n"));
        }
    }
}

fn opening(path: &std::path::Path) -> String {
    open::program(path).map_or("Open".to_owned(), |program| format!("Open in {program}"))
}

fn said(words: &[String], state: State) -> String {
    match (state, words) {
        (State::New, _) => "New file".into(),
        (State::Deleted, _) => "Deleted it".into(),
        (_, []) => "Changed it".into(),
        (_, words) => words
            .iter()
            .take(6)
            .map(|w| words::clean(w))
            .collect::<Vec<_>>()
            .join(",  "),
    }
}

/// The files in the order in which the list has them.
fn listed(seen: &Seen) -> Vec<&Item> {
    let mut files: Vec<&Item> = seen.files.iter().collect();
    files.sort_by_key(|f| match (f.needs_a_choice(), f.changed) {
        (true, _) => 0,
        (_, Changed::Both) => 1,
        (_, Changed::Here) => 2,
        (_, Changed::Cloud) => 3,
    });
    files
}
