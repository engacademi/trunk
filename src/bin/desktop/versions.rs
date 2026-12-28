//! Two versions of one file, read and prepared away from the window, and shown as whatever kind of file it is.
use super::{
    background::Load,
    theme::{self, Names},
};
use eframe::egui::{self, vec2, Sense, Ui};
use std::{
    path::{Path, PathBuf},
    sync::LazyLock,
};
use trunk::{cloud::Which, Error, Project};
use trunk_files::{Choices, Files, Kind};
use trunk_viewer::view::{File, View};

/// Where one side of a comparison comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Side {
    Nothing,
    Which(Which),
    Revision(String),
}

/// Which file, and which two versions of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject {
    pub path: PathBuf,
    /// Its name before, when it was renamed in between.
    pub old_path: Option<PathBuf>,
    pub design: Option<String>,
    pub sides: [Side; 2],
    /// Identifies the contents, so that a file is read again when it changed.
    pub contents: [Option<String>; 2],
    /// The bytes of the larger version.
    pub size: u64,
}

/// Both versions are in memory while they are shown. Larger files are for the programs that made them.
const LARGEST: u64 = 96 * 1024 * 1024;

struct Part {
    title: String,
    view: View,
}

#[derive(Default)]
pub struct Versions {
    subject: Option<Subject>,
    load: Load<Result<Vec<Part>, Error>>,
    parts: Vec<Part>,
    problem: Option<String>,
    part: usize,
}

/// Converters for showing designs. They share the 3D converter that the library fetched.
static FILES: LazyLock<Files> = LazyLock::new(Files::new);

impl Versions {
    /// Read these versions, unless they are here already. While a file is read again, the picture before stays.
    pub fn want(&mut self, ctx: &egui::Context, root: &Path, subject: Subject) {
        if self.subject.as_ref() == Some(&subject) {
            return;
        }
        if self.subject.as_ref().map(|s| &s.path) != Some(&subject.path) {
            self.parts.clear();
            self.part = 0;
        }
        self.problem = None;
        let (root, wanted) = (root.to_owned(), subject.clone());
        self.subject = Some(subject);
        self.load.start(ctx, move || read(&root, &wanted));
    }
    pub fn leave_focus(&mut self) -> bool {
        self.parts
            .get_mut(self.part)
            .is_some_and(|p| p.view.leave_focus())
    }

    pub fn show(&mut self, ui: &mut Ui, names: &Names, height: f32) {
        match self.load.answer() {
            Some(Ok(parts)) => {
                self.part = self.part.min(parts.len().saturating_sub(1));
                self.parts = parts;
            }
            Some(Err(e)) => self.problem = Some(super::session::in_window(&e)),
            None => {}
        }
        if let Some(problem) = &self.problem {
            super::home::empty(
                ui,
                theme::Icon::Warning,
                "This file cannot be shown",
                problem,
            );
            return;
        }
        if self.parts.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(height * 0.4);
                ui.add(egui::Spinner::new().size(20.));
            });
            return;
        }
        let mut left = height;
        if self.parts.len() > 1 {
            left -= 44.;
            let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 44.), Sense::hover());
            let mut bar = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(bar.shrink2(vec2(12., 6.)))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            if self.parts.len() <= 4 {
                let choices: Vec<(usize, &str)> = self
                    .parts
                    .iter()
                    .enumerate()
                    .map(|(n, p)| (n, p.title.as_str()))
                    .collect();
                theme::switch(&mut bar, &mut self.part, &choices);
            } else {
                let now = self.parts[self.part].title.clone();
                egui::ComboBox::from_id_salt("part")
                    .selected_text(now)
                    .width(300.)
                    .truncate()
                    .show_ui(&mut bar, |ui| {
                        for (n, part) in self.parts.iter().enumerate() {
                            ui.selectable_value(&mut self.part, n, &part.title);
                        }
                    });
            }
        }
        let part = &mut self.parts[self.part];
        ui.push_id(("part", self.part), |ui| part.view.show(ui, names, left));
    }
}

fn read(root: &Path, subject: &Subject) -> Result<Vec<Part>, Error> {
    if subject.size > LARGEST {
        return Err(format!(
            "It has {}, which is too much to show here. Open it in its own program.",
            super::words::size(subject.size)
        )
        .into());
    }
    let project = Project::open(root)?;
    let get = |side: &Side, path: &Path| match side {
        Side::Nothing => Ok(None),
        Side::Which(which) => project.contents(path, *which),
        Side::Revision(revision) => project.file_at(revision, path),
    };
    if let Some(design) = &subject.design {
        let path = Path::new(design);
        let sides = [get(&subject.sides[0], path)?, get(&subject.sides[1], path)?];
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        return Ok(design_parts(&name, &sides));
    }
    let before = subject.old_path.as_deref().unwrap_or(&subject.path);
    let sides = [
        get(&subject.sides[0], before)?,
        get(&subject.sides[1], &subject.path)?,
    ];
    let name = subject
        .path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    Ok(plain_parts(&name, &sides))
}

type Sides = [Option<Vec<u8>>; 2];

fn files<'a>(name: &'a str, sides: &'a Sides) -> [Option<File<'a>>; 2] {
    sides
        .each_ref()
        .map(|bytes| bytes.as_ref().map(|bytes| File { name, bytes }))
}

fn part(title: impl Into<String>, name: &str, sides: &Sides) -> Part {
    let [left, right] = files(name, sides);
    Part {
        title: title.into(),
        view: View::new(left, right),
    }
}

/// A file that somebody added themselves. STEP and SolidCraft files are shown as bodies when the 3D converter is here.
fn plain_parts(name: &str, sides: &Sides) -> Vec<Part> {
    let mut parts = Vec::new();
    let mesh = sides.each_ref().map(|bytes| {
        bytes
            .as_ref()
            .and_then(|bytes| FILES.mesh(name, bytes)?.ok())
    });
    let whole = mesh
        .iter()
        .zip(sides)
        .all(|(mesh, bytes)| mesh.is_some() == bytes.is_some());
    if whole && mesh.iter().any(Option::is_some) {
        parts.push(part("3D model", "shape.stl", &mesh));
    }
    parts.push(part("File", name, sides));
    parts
}

/// The types that show the most of each kind of design, whatever this person chose for their folder.
fn shown() -> Choices {
    let mut choices = Choices::default();
    for (kind, id) in [
        (Kind::Circuit, "kicad_sch"),
        (Kind::Board, "kicad"),
        (Kind::Drawing, "saved"),
        (Kind::Model, "sc"),
    ] {
        choices.set(kind, id).expect("a type of its kind");
    }
    choices
}

/// A design can hold several things: a schematic and its firmware, a model and its drawing.
fn design_parts(name: &str, sides: &Sides) -> Vec<Part> {
    let choices = shown();
    let written = sides.each_ref().map(|bytes| {
        bytes
            .as_ref()
            .and_then(|bytes| FILES.write(name, bytes, &choices).ok())
    });
    let mut names: Vec<&str> = Vec::new();
    for file in written.iter().flatten().flat_map(|w| &w.files) {
        if !names.contains(&file.name.as_str()) {
            names.push(&file.name);
        }
    }
    let mut parts = Vec::new();
    for file in names {
        let bytes: Sides = written.each_ref().map(|w| {
            w.as_ref()
                .and_then(|w| w.files.iter().find(|f| f.name == file))
                .map(|f| f.bytes.clone())
        });
        let same = bytes[0] == bytes[1];
        let ending = file.rsplit('.').next().unwrap_or("").to_lowercase();
        match ending.as_str() {
            "kicad_sch" => parts.push((
                same,
                Part {
                    title: "Circuit".into(),
                    view: View::circuit(files(file, &bytes), files(name, sides)),
                },
            )),
            "sc" => {
                let mesh = bytes
                    .each_ref()
                    .map(|b| b.as_ref().and_then(|b| FILES.mesh(file, b)?.ok()));
                if mesh
                    .iter()
                    .zip(&bytes)
                    .all(|(mesh, bytes)| mesh.is_some() == bytes.is_some())
                {
                    parts.push((same, part("3D model", "shape.stl", &mesh)));
                }
                parts.push((same, part("Steps and dimensions", file, &bytes)));
            }
            "kicad_pcb" => parts.push((same, part("Board", file, &bytes))),
            "dxf" | "dwg" => parts.push((same, part("Drawing", file, &bytes))),
            // What goes along with a board is only worth a look when it changed.
            "kicad_pro" | "kicad_dru" if same => {}
            "kicad_pro" => parts.push((same, part("Project settings", file, &bytes))),
            "kicad_dru" => parts.push((same, part("Design rules", file, &bytes))),
            _ => parts.push((same, part(file, file, &bytes))),
        }
    }
    if parts.is_empty() {
        return vec![part("Design", name, sides)];
    }
    // What differs comes first, and otherwise the order of the design.
    parts.sort_by_key(|(same, _)| *same);
    parts.into_iter().map(|(_, part)| part).collect()
}
