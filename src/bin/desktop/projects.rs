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
                if ui.small_button("Refresh").clicked() {
                    self.cursors.clear();
                    self.invalidate_page();
                }
            });
        });
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 125.).max(125.);
            let changed = ui
                .add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text("Search projects")
                        .desired_width(width)
                        .char_limit(120),
                )
                .changed();
            let archived = ui.checkbox(&mut self.archived, "Archived").changed();
            if changed || archived {
                self.cursors.clear();
                self.invalidate_page();
                self.wait_until = changed.then(|| Instant::now() + Duration::from_millis(300));
            }
        });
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
                    for item in &page.items {
                        ui.horizontal(|ui| {
                            let width = (ui.available_width() - 150.).max(75.);
                            ui.allocate_ui_with_layout(
                                egui::vec2(width, 36.),
                                egui::Layout::top_down(egui::Align::LEFT),
                                |ui| {
                                    ui.add(
                                        egui::Label::new(egui::RichText::new(&item.title).strong())
                                            .truncate(),
                                    )
                                    .on_hover_text(&item.title);
                                    ui.small(&item.role);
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
                                        ui.hyperlink_to("Website", url);
                                    }
                                },
                            );
                        });
                        ui.separator();
                    }
                });
            let next = page.next_cursor.clone();
            if !self.cursors.is_empty() || next.is_some() {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(!self.cursors.is_empty(), egui::Button::new("Previous"))
                        .clicked()
                    {
                        self.cursors.pop();
                        self.invalidate_page();
                    }
                    if ui
                        .add_enabled(next.is_some(), egui::Button::new("Next"))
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
