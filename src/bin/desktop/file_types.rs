//! Which files Trunk writes on this computer for each kind of design: the same card as on the website.
use super::{
    asking,
    background::Load,
    desk::{Ask, Desk},
    session::in_window,
    theme::{self, Hue, Icon},
};
use eframe::egui::{self, vec2, Sense, Ui};
use std::path::Path;
use trunk::{working_files::FileTypes, Error, Project};
use trunk_files::{types, Back, Kind, Type};

#[derive(Default)]
pub struct TypesCard {
    pub open: bool,
    load: Load<Result<FileTypes, Error>>,
    now: Option<FileTypes>,
    /// Whether a choice counts for all projects of this person.
    everywhere: bool,
    /// Kinds that this project does not have are shown too.
    more: bool,
    /// Something was done in the project since the choices were read.
    pub stale: bool,
    /// Why the last choice did not work.
    pub problem: Option<String>,
}

impl TypesCard {
    pub fn open(&mut self) {
        *self = Self {
            open: true,
            stale: true,
            everywhere: self.everywhere,
            ..Self::default()
        };
    }
    fn read(&mut self, ctx: &egui::Context, root: &Path) {
        let root = root.to_owned();
        self.stale = false;
        self.load
            .start(ctx, move || Project::open(&root)?.file_types());
    }
}

impl Desk {
    pub fn types_card(&mut self, ctx: &egui::Context) {
        if !self.types.open {
            return;
        }
        match self.types.load.answer() {
            Some(Ok(now)) => self.types.now = Some(now),
            Some(Err(e)) => self.types.problem = Some(in_window(&e)),
            None => {}
        }
        if self.types.stale && !self.types.load.running() {
            self.types.read(ctx, &self.root);
        }
        let busy = self.work.as_ref().map(|work| work.now().0);
        let mut close = false;
        let mut picked: Vec<(Kind, &'static str)> = Vec::new();
        let card = &mut self.types;
        let left = asking::card(ctx, "file types", 500., |ui| {
            ui.spacing_mut().item_spacing.y = 6.;
            ui.horizontal(|ui| {
                ui.label(theme::strong("File types on this computer", 17.));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = theme::quiet_icon(ui, Icon::Close, "Close").clicked()
                });
            });
            ui.add(egui::Label::new(theme::soft("Trunk writes your designs as these files. The cloud keeps one light file of each design, so your choice is only for you.")).wrap());
            ui.add_space(4.);
            if let Some(problem) = &card.problem {
                super::notice::inline(ui, Hue::Red, problem);
            }
            let Some(now) = &card.now else {
                if card.problem.is_none() {
                    ui.vertical_centered(|ui| ui.add(egui::Spinner::new().size(20.)));
                }
                return;
            };
            if !now.linked {
                super::notice::inline(
                    ui,
                    Hue::Grey,
                    "This folder is not connected to the cloud, so its designs stay as they are.",
                );
                return;
            }
            let (here, others): (Vec<Kind>, Vec<Kind>) = Kind::ALL
                .iter()
                .partition(|kind| now.present.contains(&kind.id()));
            let room = (ui.ctx().screen_rect().height() - 300.).max(120.);
            ui.add_enabled_ui(busy.is_none(), |ui| {
                egui::ScrollArea::vertical()
                    .max_height(room)
                    .show(ui, |ui| {
                        let mut show = |ui: &mut Ui, kind: Kind| {
                            let chosen = now.effective.get(kind.id()).map_or("", String::as_str);
                            picked.extend(choice(ui, kind, chosen).map(|id| (kind, id)));
                        };
                        for kind in &here {
                            show(ui, *kind);
                        }
                        if here.is_empty() || card.more {
                            for kind in &others {
                                show(ui, *kind);
                            }
                        } else if !others.is_empty()
                            && super::projects::link(ui, "More kinds").clicked()
                        {
                            card.more = true;
                        }
                    });
            });
            ui.separator();
            let before = card.everywhere;
            let (row, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
            theme::line(
                ui,
                row.left_center(),
                row.width() - 60.,
                "Use for all my projects",
                theme::plain(14.),
                theme::INK,
            );
            theme::toggle(ui, &response, card.everywhere, "Use for all my projects");
            if response.clicked() {
                card.everywhere = !card.everywhere;
            }
            if card.everywhere && !before {
                // What is chosen here becomes the choice everywhere.
                picked.extend(here.iter().filter_map(|kind| {
                    Some((
                        *kind,
                        types(*kind)
                            .iter()
                            .find(|t| {
                                Some(t.id) == now.effective.get(kind.id()).map(String::as_str)
                            })?
                            .id,
                    ))
                }));
            }
            let about = match &busy {
                Some(words) => words.clone(),
                None if now.not_sent => {
                    "Your choice is used here already. The website hears of it with the next sync."
                        .into()
                }
                None => "Files that you have not changed are written anew at once.".into(),
            };
            ui.horizontal(|ui| {
                if busy.is_some() {
                    ui.add(egui::Spinner::new().size(14.));
                }
                ui.add(egui::Label::new(theme::soft(about)).wrap());
            });
        });
        if left || close {
            self.types.open = false;
        }
        if !picked.is_empty() {
            self.types.problem = None;
            let everywhere = self.types.everywhere;
            self.ask(Ask::FileTypes(picked, everywhere));
        }
    }
}

/// One kind of design with its types. Returns the one that was picked.
fn choice(ui: &mut Ui, kind: Kind, chosen: &str) -> Option<&'static str> {
    let offered = types(kind);
    let now = offered
        .iter()
        .find(|t| t.id == chosen)
        .unwrap_or(&offered[0]);
    let mut picked = None;
    let width = ui.available_width();
    let names = (width * 0.36).min(190.);
    ui.push_id(kind.id(), |ui| {
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(names, 34.), Sense::hover());
            theme::line(
                ui,
                rect.left_center(),
                names,
                kind.label(),
                theme::bold(13.5),
                theme::INK,
            );
            let list = egui::ComboBox::from_id_salt("type")
                .selected_text(now.label)
                .width(width - names - 24.)
                .show_ui(ui, |ui| {
                    let (real, copies): (Vec<&Type>, Vec<&Type>) =
                        offered.iter().partition(|t| t.back != Back::Copy);
                    let groups = !copies.is_empty() && real.len() > 1;
                    for (title, list) in [
                        ("Your changes can be pushed", real),
                        ("Copies for viewing", copies),
                    ] {
                        if groups {
                            ui.label(theme::soft(title));
                        }
                        for t in list {
                            if ui.selectable_label(t.id == now.id, t.label).clicked()
                                && t.id != now.id
                            {
                                picked = Some(t.id);
                            }
                        }
                    }
                });
            theme::call(
                ui,
                &list.response,
                &format!("{}: {}", kind.label(), now.label),
            );
        });
        let below = vec2(ui.available_width(), 0.);
        ui.allocate_ui_with_layout(below, egui::Layout::left_to_right(egui::Align::Min), |ui| {
            ui.add_space(names + 8.);
            let ending = if now.ending.is_empty() {
                String::new()
            } else {
                format!("{}, ", now.ending)
            };
            let hint = if ending.is_empty() {
                now.hint.to_owned()
            } else {
                lower_first(now.hint)
            };
            let copy = if now.back == Back::Copy {
                " For viewing: changes to it are not pushed."
            } else {
                ""
            };
            ui.add(egui::Label::new(theme::soft(format!("{ending}{hint}{copy}"))).wrap());
        });
        ui.add_space(8.);
    });
    picked
}

/// `KiCad` and `STEP` keep their capitals, `Opens in` does not.
fn lower_first(text: &str) -> String {
    let own = text
        .split(' ')
        .next()
        .is_some_and(|word| word.chars().skip(1).any(char::is_uppercase));
    let mut letters = text.chars();
    match letters.next() {
        Some(first) if !own => first.to_lowercase().chain(letters).collect(),
        _ => text.to_owned(),
    }
}

/// The quiet line about models that need the 3D converter. True when the person wants it.
pub fn converter_line(ui: &mut Ui, waiting: &trunk::engine::Waiting) -> bool {
    let models = match waiting.models {
        1 => "One 3D model is a SolidCraft file".to_owned(),
        n => format!("{n} 3D models are SolidCraft files"),
    };
    let button = if waiting.size > 0 {
        format!("Get it, {}", super::words::size(waiting.size))
    } else {
        "Convert now".to_owned()
    };
    super::notice::strip(
        ui,
        Hue::Grey,
        Icon::Model,
        &format!("{models} until the 3D converter is on this computer."),
        Some(&button),
        false,
    ) == super::notice::Pressed::Button
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hint_after_an_ending_goes_on_in_small_letters_and_names_stay() {
        assert_eq!(
            lower_first("Opens in KiCad and runs in its simulator."),
            "opens in KiCad and runs in its simulator."
        );
        assert_eq!(
            lower_first("STEP for every program."),
            "STEP for every program."
        );
        assert_eq!(lower_first(""), "");
    }
}
