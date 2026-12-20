use super::theme::{self, Icon};
use eframe::egui;
use std::{
    sync::{mpsc, Arc},
    time::{Duration, Instant},
};
use trunk::{
    projects::{self, Page},
    remote::SessionCredential,
};

pub(super) fn initials(name: &str) -> String {
    let mut words = name
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty());
    let Some(first) = words.next() else {
        return "?".into();
    };
    let mut chars = first.chars();
    let mut out = String::new();
    out.extend(chars.next().into_iter().flat_map(char::to_uppercase));
    out.extend(
        words
            .next()
            .and_then(|word| word.chars().next())
            .or_else(|| chars.next())
            .into_iter()
            .flat_map(char::to_uppercase),
    );
    out
}

#[derive(Default)]
pub(super) struct Projects {
    query: String,
    archived: bool,
    cursors: Vec<String>,
    page: Option<Page>,
    error: Option<String>,
    active: Option<mpsc::Receiver<(u64, Result<Page, String>)>>,
    generation: u64,
    wait_until: Option<Instant>,
}

impl Projects {
    fn invalidate_page(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.page = None;
        self.error = None;
    }

    fn receive(&mut self, generation: u64, result: Result<Page, String>) {
        if generation != self.generation {
            return;
        }
        match result {
            Ok(page) => self.page = Some(page),
            Err(reason) => self.error = Some(reason),
        }
    }

    fn update(&mut self, ctx: &egui::Context, account: Arc<SessionCredential>) {
        if let Some(active) = &self.active {
            let reply = match active.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(mpsc::TryRecvError::Disconnected) => {
                    (self.generation, Err("Project request interrupted.".into()))
                }
            };
            self.active = None;
            self.receive(reply.0, reply.1);
        }
        if self.page.is_some() || self.error.is_some() {
            return;
        }
        if let Some(until) = self.wait_until {
            let delay = until.saturating_duration_since(Instant::now());
            if !delay.is_zero() {
                ctx.request_repaint_after(delay);
                return;
            }
        }
        self.wait_until = None;
        let query = self.query.trim().to_owned();
        let archived = self.archived;
        let cursor = self.cursors.last().cloned();
        let generation = self.generation;
        let (send, recv) = mpsc::channel();
        self.active = Some(recv);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = projects::page(&account, &query, archived, cursor.as_deref());
            let _ = send.send((generation, result));
            ctx.request_repaint();
        });
    }

    pub(super) fn draw(
        &mut self,
        ui: &mut egui::Ui,
        account: Arc<SessionCredential>,
    ) -> Option<projects::Project> {
        let mut selected = None;
        ui.horizontal(|ui| {
            ui.label(super::theme::display("My projects", 29.).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::icon_button(ui, Icon::Refresh, "Refresh projects").clicked() {
                    self.cursors.clear();
                    self.invalidate_page();
                }
            });
        });
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 134.).max(125.);
            let changed =
                theme::search_field(ui, &mut self.query, "Search projects", width).changed();
            let archived = ui.checkbox(&mut self.archived, "Archived").changed();
            if changed || archived {
                self.cursors.clear();
                self.invalidate_page();
                self.wait_until = changed.then(|| Instant::now() + Duration::from_millis(300));
            }
        });
        ui.separator();
        self.update(ui.ctx(), account);
        if let Some(error) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, error);
            if ui.button("Retry").clicked() {
                self.invalidate_page();
                ui.ctx().request_repaint();
            }
        } else if let Some(page) = &self.page {
            if page.items.is_empty() {
                ui.label(if self.query.is_empty() {
                    "No projects in this view."
                } else {
                    "No matching projects."
                });
            }
            egui::ScrollArea::vertical()
                .max_height((ui.available_height() - 110.).clamp(90., 360.))
                .show(ui, |ui| {
                    for (index, item) in page.items.iter().enumerate() {
                        if index > 0 {
                            ui.separator();
                        }
                        ui.horizontal(|ui| {
                            let width = (ui.available_width() - 124.).max(75.);
                            ui.allocate_ui_with_layout(
                                egui::vec2(width, 36.),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    if ui
                                        .add(
                                            egui::Label::new(
                                                egui::RichText::new(&item.title).strong(),
                                            )
                                            .truncate()
                                            .sense(egui::Sense::click()),
                                        )
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .on_hover_text(&item.title)
                                        .clicked()
                                    {
                                        selected = Some(item.clone());
                                    }
                                    ui.label(
                                        egui::RichText::new(&item.role)
                                            .small()
                                            .color(theme::SECONDARY),
                                    );
                                },
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui
                                        .button("Open")
                                        .on_hover_text(format!("Open {}", item.slug))
                                        .clicked()
                                    {
                                        selected = Some(item.clone());
                                    }
                                    if let Some(url) = projects::workspace_url(&item.slug) {
                                        if theme::icon_button(ui, Icon::External, "Open on website")
                                            .clicked()
                                        {
                                            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                                        }
                                    }
                                },
                            );
                        });
                    }
                });
            let next = page.next_cursor.clone();
            if !self.cursors.is_empty() || next.is_some() {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled_ui(!self.cursors.is_empty(), |ui| {
                            theme::icon_button(ui, Icon::Previous, "Previous page")
                        })
                        .inner
                        .clicked()
                    {
                        self.cursors.pop();
                        self.invalidate_page();
                    }
                    ui.label(format!("Page {}", self.cursors.len() + 1));
                    if ui
                        .add_enabled_ui(next.is_some(), |ui| {
                            theme::icon_button(ui, Icon::Next, "Next page")
                        })
                        .inner
                        .clicked()
                    {
                        if let Some(cursor) = next {
                            self.cursors.push(cursor);
                            self.invalidate_page();
                        }
                    }
                });
            }
        } else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Loading projects…");
            });
        }
        selected
    }
}

pub(super) struct WebsiteFiles {
    pub page: projects::FilePage,
    pub cursors: Vec<u64>,
}

pub(super) enum WebsiteAction {
    Branches,
    None,
    Retry,
    Files(Vec<u64>),
}

pub(super) fn website_workspace(
    ui: &mut egui::Ui,
    space: &projects::Workspace,
    files: Option<&WebsiteFiles>,
) -> WebsiteAction {
    let project = &space.project;
    let mut action = WebsiteAction::None;
    ui.label(theme::display(&project.title, 27.).strong());
    let status = if space.archived {
        "Archived"
    } else {
        space.lifecycle.as_str()
    };
    ui.label(egui::RichText::new(format!("{}  ·  {status}", project.role)).color(theme::SECONDARY));
    if !space.summary.trim().is_empty() {
        egui::ScrollArea::vertical().max_height(94.).show(ui, |ui| {
            ui.label(&space.summary);
        });
    }
    ui.separator();
    if let Some(url) = projects::workspace_url(&project.slug) {
        ui.horizontal_wrapped(|ui| {
            if ui.add(theme::primary("Open website workspace")).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(&url));
            }
            if files.is_some() && ui.button("Branches").clicked() {
                action = WebsiteAction::Branches;
            }
            if files.is_none() && ui.button("Files").clicked() {
                action = WebsiteAction::Files(Vec::new());
            }
            ui.hyperlink_to("Toolbox", format!("{url}/toolbox"));
            ui.separator();
            ui.label(egui::RichText::new("Repository sync unavailable").color(theme::SECONDARY));
            if theme::icon_button(ui, Icon::Refresh, "Retry repository sync").clicked() {
                action = WebsiteAction::Retry;
            }
        });
        if let Some(files) = files {
            ui.separator();
            ui.horizontal(|ui| {
                ui.strong("Project files");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.hyperlink_to("Files on website", format!("{url}/files"));
                });
            });
            if let Some(cursors) = draw_files(ui, files, &project.slug) {
                action = WebsiteAction::Files(cursors);
            }
        }
    }
    action
}

pub(super) fn draw_files(ui: &mut egui::Ui, files: &WebsiteFiles, slug: &str) -> Option<Vec<u64>> {
    let mut next_page = None;
    if files.page.items.is_empty() {
        ui.label("No files here.");
    } else {
        egui::ScrollArea::vertical()
            .id_salt("website-files")
            .max_height((ui.available_height() - 125.).clamp(65., 200.))
            .show(ui, |ui| {
                for file in &files.page.items {
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.small(format!("v{}  ·  {} B", file.version, file.size));
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    if let Some(url) = file.website_url(slug) {
                                        if ui
                                            .add(
                                                egui::Label::new(
                                                    egui::RichText::new(&file.name)
                                                        .color(ui.visuals().hyperlink_color),
                                                )
                                                .sense(egui::Sense::click())
                                                .truncate(),
                                            )
                                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                                            .on_hover_text(format!("Open {} on website", file.name))
                                            .clicked()
                                        {
                                            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                                        }
                                    }
                                },
                            );
                        });
                    });
                }
            });
    }
    if !files.cursors.is_empty() || files.page.next_cursor.is_some() {
        ui.horizontal(|ui| {
            if ui
                .add_enabled_ui(!files.cursors.is_empty(), |ui| {
                    theme::icon_button(ui, Icon::Previous, "Previous files")
                })
                .inner
                .clicked()
            {
                let mut cursors = files.cursors.clone();
                cursors.pop();
                next_page = Some(cursors);
            }
            ui.label(format!("Page {}", files.cursors.len() + 1));
            if ui
                .add_enabled_ui(files.page.next_cursor.is_some(), |ui| {
                    theme::icon_button(ui, Icon::Next, "Next files")
                })
                .inner
                .clicked()
            {
                if let Some(next) = files.page.next_cursor {
                    let mut cursors = files.cursors.clone();
                    cursors.push(next);
                    next_page = Some(cursors);
                }
            }
        });
    }
    next_page
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn delayed_page_cannot_replace_a_new_search_or_its_error() {
        let mut home = Projects::default();
        let previous = home.generation;
        home.invalidate_page();
        home.receive(
            previous,
            Ok(Page {
                items: Vec::new(),
                next_cursor: Some("old".into()),
            }),
        );
        home.receive(previous, Err("old request".into()));
        assert!(home.page.is_none() && home.error.is_none());
        home.receive(
            home.generation,
            Ok(Page {
                items: Vec::new(),
                next_cursor: None,
            }),
        );
        assert!(home.page.is_some());
    }
    #[test]
    fn avatar_uses_the_account_name() {
        assert_eq!(initials("Tomi Emoru"), "TE");
        assert_eq!(initials("reviewer"), "RE");
        assert_eq!(initials("Ā"), "Ā");
    }
}
