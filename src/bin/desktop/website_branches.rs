use super::{
    branches::{Map, Node},
    projects::{self, WebsiteFiles},
    theme,
};
use eframe::egui;
use std::sync::{mpsc, Arc};
use trunk::{projects::SimulationBranch, remote::SessionCredential};

#[derive(Default)]
enum Load<T> {
    #[default]
    Idle,
    Pending(mpsc::Receiver<Result<T, String>>),
    Ready(T),
    Failed(String),
}

impl<T: Send + 'static> Load<T> {
    fn start(
        &mut self,
        ctx: &egui::Context,
        work: impl FnOnce() -> Result<T, String> + Send + 'static,
    ) {
        let (send, receive) = mpsc::channel();
        *self = Self::Pending(receive);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(work());
            ctx.request_repaint();
        });
    }

    fn poll(&mut self) {
        if let Self::Pending(recv) = self {
            match recv.try_recv() {
                Ok(Ok(value)) => *self = Self::Ready(value),
                Ok(Err(reason)) => *self = Self::Failed(reason),
                Err(mpsc::TryRecvError::Disconnected) => {
                    *self = Self::Failed("Load interrupted.".into())
                }
                Err(mpsc::TryRecvError::Empty) => (),
            }
        }
    }
}

#[derive(Default)]
pub(super) struct WebsiteBranches {
    slug: String,
    entries: Load<Vec<SimulationBranch>>,
    map: Option<Map>,
    selected: Option<String>,
    files: Load<WebsiteFiles>,
}

impl WebsiteBranches {
    pub(super) fn show(&mut self, ui: &mut egui::Ui, account: Arc<SessionCredential>, slug: &str) {
        if self.slug != slug {
            *self = Self {
                slug: slug.to_owned(),
                ..Self::default()
            };
        }
        ui.horizontal(|ui| {
            ui.strong("Simulation branches");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::icon_button(ui, theme::Icon::Refresh, "Refresh simulation branches")
                    .clicked()
                {
                    *self = Self {
                        slug: slug.to_owned(),
                        ..Self::default()
                    };
                }
            });
        });
        if matches!(self.entries, Load::Idle) {
            let slug = self.slug.clone();
            let account = account.clone();
            self.entries.start(ui.ctx(), move || {
                trunk::projects::simulation_branches(&account, &slug)
            });
        }
        self.entries.poll();
        let entries = match &self.entries {
            Load::Ready(v) if v.is_empty() => {
                ui.label("No active simulation branches.");
                return;
            }
            Load::Ready(v) => v,
            Load::Failed(reason) => {
                ui.label(reason);
                return;
            }
            _ => {
                ui.spinner();
                return;
            }
        };
        let map = self.map.get_or_insert_with(|| {
            Map::new(
                entries
                    .iter()
                    .map(|branch| Node {
                        id: branch.name.clone(),
                        label: branch.name.clone(),
                        detail: branch.creator.clone().unwrap_or_default(),
                        parents: branch.parents.clone(),
                        current: false,
                    })
                    .collect(),
            )
        });
        let previously_selected = self.selected.clone();
        map.show(
            ui,
            &mut self.selected,
            (ui.ctx().screen_rect().height() * 0.31).clamp(170., 290.),
        );
        if previously_selected != self.selected {
            self.files = Load::Idle;
        }
        if self
            .selected
            .as_ref()
            .is_some_and(|id| !map.matches_selection(id))
        {
            return;
        }
        let Some(branch) = entries
            .iter()
            .find(|b| Some(&b.name) == self.selected.as_ref())
        else {
            return;
        };
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.strong(&branch.name);
            if !branch.parents.is_empty() {
                ui.label(format!("From {}", branch.parents.join(" + ")));
            }
            if let Some(creator) = &branch.creator {
                ui.label(format!("Created by {creator}"));
            }
        });
        self.files.poll();
        let next = match &self.files {
            Load::Idle => Some(Vec::new()),
            Load::Ready(page) => projects::draw_files(ui, page, slug),
            Load::Failed(reason) => {
                ui.label(reason);
                ui.button("Retry branch files").clicked().then(Vec::new)
            }
            Load::Pending(_) => {
                ui.spinner();
                None
            }
        };
        if let Some(cursors) = next {
            let slug = self.slug.clone();
            let folder = branch.folder;
            self.files.start(ui.ctx(), move || {
                let page =
                    trunk::projects::files(&account, &slug, Some(folder), cursors.last().copied())?;
                Ok(WebsiteFiles { cursors, page })
            });
        }
    }
}
