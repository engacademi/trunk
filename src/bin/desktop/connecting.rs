//! Connecting a folder that is only on this computer to a project in the cloud.
use super::{
    asking,
    desk::{Ask, Desk},
    home::place,
    projects::{link, project_row},
    theme::{self, Icon},
    words,
};
use eframe::egui::{self, vec2, Rect, Sense};
use std::sync::Arc;
use trunk::Session;

impl Desk {
    pub fn connect_card(&mut self, ctx: &egui::Context, session: Option<&Arc<Session>>) {
        let Some(session) = session.filter(|_| self.connecting) else {
            return;
        };
        let (mut close, mut picked) = (false, None);
        let folder = self.root.file_name().map_or("this folder".into(), |name| {
            words::clean(&name.to_string_lossy())
        });
        let left = asking::card(ctx, "connect", 520., |ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            ui.horizontal(|ui| {
                ui.label(theme::strong("Connect this folder to the cloud", 17.));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = theme::quiet_icon(ui, Icon::Close, "Close").clicked()
                });
            });
            ui.add(egui::Label::new(theme::soft(format!("Choose the project that {folder} belongs to. Its files come here. Where both have a file, yours stays and shows as changed."))).wrap());
            let height = (ui.ctx().screen_rect().height() - 330.).clamp(150., 340.);
            let (list, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
            ui.painter().rect_stroke(
                list,
                10,
                egui::Stroke::new(1.0_f32, theme::BORDER),
                egui::StrokeKind::Inside,
            );
            let mut inner = place(ui, list.shrink(1.), "projects");
            picked = self.cloud.show(&mut inner, session, |ui, project| {
                project_row(ui, project, false, "Connect", None, false, &mut false)
            });
            let row = vec2(ui.available_width(), 30.);
            ui.allocate_ui_with_layout(
                row,
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.label(theme::soft("Not there yet?"));
                    if link(ui, "Create a project on the website").clicked() {
                        ui.ctx()
                            .open_url(egui::OpenUrl::new_tab(trunk::projects::PROJECTS_PAGE));
                    }
                },
            );
        });
        if let Some(project) = picked {
            self.connecting = false;
            self.ask(Ask::Connect(project));
        } else if left || close {
            self.connecting = false;
        }
    }

    /// The right half of the home page while the folder is only on this computer.
    pub fn not_connected(&mut self, ui: &mut egui::Ui) {
        super::home::empty(ui, Icon::Cloud, "Not connected to the cloud", "Connect this folder to one of your projects to push your work and pull what others change.");
        let wide = theme::button_width(ui, Some(Icon::Cloud), "Connect to a project");
        let middle = ui.available_rect_before_wrap();
        let spot = Rect::from_center_size(
            egui::pos2(middle.center().x, middle.top() + 20.),
            vec2(wide, 34.),
        );
        if theme::button(
            &mut place(ui, spot, "connect"),
            theme::Tone::Primary,
            Some(Icon::Cloud),
            "Connect to a project",
        )
        .clicked()
        {
            self.ask(Ask::ChooseProject);
        }
    }
}
