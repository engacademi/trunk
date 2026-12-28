//! The files other programs open, made from the one light file a design has in the cloud, and the edits made in those
//! programs brought back into it.
//!
//! [`Files::write`] turns a design into files. The same design gives the same bytes on every computer.
//! [`Files::read_back`] turns edited files into the next version of the design. A file that was not changed, or was only
//! saved again, gives back the very design it came from.
mod board;
mod cad;
mod circuit;
mod code;
mod compare;
mod dxf;
mod engine;
mod json;
mod kinds;
mod model;
mod names;
mod patience;
mod project;
mod results;
mod sandbox;
mod sexpr;
mod zip;

pub use engine::Download;
use engine::Engine;
pub use kinds::{types, Back, Choices, Kind, Type, LIGHT};
pub use names::opens_on_windows;
use names::{Form, Names};
use std::{borrow::Cow, fmt};

/// Grows whenever the same design gives other bytes than before.
pub const VERSION: u32 = 4;

/// Larger designs stay as they are. The website takes 32 MB at most.
const LARGEST: usize = 40 * 1024 * 1024;

/// Whether Trunk turns this file into others. Looks at the name only.
pub fn is_master(path: &str) -> bool {
    names::split(path).is_some()
}

/// The kinds of design that a file with this name can hold. Firmware and HDL are inside a circuit's file, so its name
/// cannot say so.
pub fn holds(path: &str) -> &'static [Kind] {
    use names::Form;
    match names::split(path).map(|(_, form)| form) {
        None => &[],
        Some(Form::Simulation) => &[Kind::Circuit],
        Some(Form::Board) => &[Kind::Board],
        Some(Form::Checkpoint | Form::Cad) => &[Kind::Drawing, Kind::Model],
        Some(Form::Materials | Form::Waveform | Form::Figure) => &[Kind::Results],
        Some(Form::Study) => &[Kind::Study],
    }
}

/// Whether `file` can be part of the design `name`: `amp.kicad_dru` and everything in `amp/` belong to `amp.eapcb.json`.
/// Both are relative to the same folder. Pass new files that belong to a design to [`Files::read_back`].
pub fn belongs(name: &str, file: &str) -> bool {
    names::split(name).is_some_and(|(stem, _)| names::belongs(stem, file))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkFile {
    /// Relative to the folder of the design, with `/` between folders.
    pub name: String,
    pub bytes: Vec<u8>,
    pub back: Back,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Written {
    pub files: Vec<WorkFile>,
    /// What the design holds, whatever was chosen for it.
    pub kinds: Vec<Kind>,
    /// Sentences for the person who gets the files.
    pub notes: Vec<String>,
}

/// The next version of a design, made from edited files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Back2 {
    pub master: Vec<u8>,
    /// What the design had and will no longer have. Ask before going on.
    pub loses: Vec<String>,
    pub notes: Vec<String>,
    /// New files that are now inside the design. Writing the design gives them again, perhaps under another name.
    pub absorbed: Vec<String>,
}

/// Why something cannot be done, in words for the person who asked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Problem {
    pub message: String,
    /// The working file it is about.
    pub file: Option<String>,
    /// Files next to the design that an edited one refers to. Read them, add them to `edited` and ask again.
    pub missing: Vec<String>,
}

impl Problem {
    pub(crate) fn new(message: &str) -> Self {
        Problem {
            message: message.into(),
            ..Problem::default()
        }
    }
}
impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for Problem {}

/// Where a working file belongs in its design.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Place {
    Light,
    Board(board::Place),
    Drawing,
    Model,
    /// The shape of a model without the steps that made it.
    Shape,
    Circuit,
    /// A file of a KiCad project, by its name in there.
    Project(String),
    Source(code::Place),
    /// Made for viewing. Nothing comes back from it.
    Copy,
}

/// A file of the group. One without bytes does not exist yet, but would belong here.
pub(crate) struct Made {
    pub name: String,
    pub bytes: Option<Vec<u8>>,
    pub back: Back,
    pub place: Place,
}

/// A working file that is not as Trunk wrote it. `place` is missing for a new file.
pub(crate) struct Edit<'a> {
    pub name: &'a str,
    pub now: Option<&'a [u8]>,
    /// What Trunk wrote.
    pub was: Option<&'a [u8]>,
    pub place: Option<&'a Place>,
}

impl Edit<'_> {
    pub fn problem(&self, what: &str) -> Problem {
        Problem {
            message: format!("{} {what}.", self.name),
            file: Some(self.name.into()),
            missing: vec![],
        }
    }
    pub fn gone(&self) -> Problem {
        self.problem("was deleted, but its design is still here. Restore the file, or delete every file of the design")
    }
    pub fn text(&self) -> Result<Option<&str>, Problem> {
        let text = self.now.map(std::str::from_utf8).transpose();
        text.map_err(|_| self.problem("is not a text file any more"))
    }
}

/// Windows programs end lines in their own way. That alone is no reason to change every line of a design.
pub(crate) fn text_back<'a>(was: &str, now: &'a str) -> Cow<'a, str> {
    if now.contains("\r\n") && !was.contains('\r') {
        Cow::Owned(now.replace("\r\n", "\n"))
    } else {
        Cow::Borrowed(now)
    }
}

#[derive(Default)]
struct Group {
    made: Vec<Made>,
    kinds: Vec<Kind>,
    notes: Vec<String>,
    /// A part of the design has no other file, so the Eng Academi file is needed as well.
    light: bool,
}

/// The types that hold a part of the design as it is, for comparing and merging.
fn faithful() -> Choices {
    let mut choices = Choices::default();
    choices.set(Kind::Model, "sc").expect("a type of its kind");
    choices
}

/// Turns designs into files and back. One value serves every thread.
pub struct Files {
    engine: Engine,
}

impl Default for Files {
    fn default() -> Self {
        Files::new()
    }
}

impl Files {
    /// Uses the 3D engine in this person's cache folder, when it is there.
    pub fn new() -> Self {
        Files {
            engine: Engine::new(None),
        }
    }
    /// Keeps the 3D engine in another folder.
    pub fn with_engine_in(folder: impl Into<std::path::PathBuf>) -> Self {
        Files {
            engine: Engine::new(Some(folder.into())),
        }
    }

    /// Whether the files of this design can only be made once the 3D engine is on this computer.
    pub fn needs_engine(&self, name: &str, master: &[u8], choices: &Choices) -> bool {
        let chosen = choices.get(Kind::Model);
        let cad = matches!(names::split(name), Some((_, Form::Checkpoint | Form::Cad)));
        cad && chosen != LIGHT
            && !self.engine.ready()
            && !self.engine.downloads().is_empty()
            && cad::read(master).is_ok_and(|cad| model::converts(&cad, chosen))
    }
    /// Where the 3D engine for this computer is, the best place first. Fetch it once, from the first that has it, and
    /// hand it to [`Files::install_engine`]. Empty when there is none for this kind of computer, and then a 3D model stays
    /// a SolidCraft file.
    pub fn engine_downloads(&self) -> Vec<Download> {
        self.engine.downloads()
    }
    /// The shape of a STEP or SolidCraft file as an STL mesh, for showing it. None for other files, and while the 3D
    /// engine is not on this computer.
    pub fn mesh(&self, name: &str, bytes: &[u8]) -> Option<Result<Vec<u8>, Problem>> {
        let ending = name.rsplit_once('.')?.1.to_lowercase();
        let ending = match ending.as_str() {
            "step" | "stp" => "step",
            "sc" | "solidcraft" => "sc",
            _ => return None,
        };
        if !self.engine.ready() {
            return None;
        }
        let mesh = self.engine.convert(ending, bytes, "shape.stl");
        Some(mesh.map_err(|why| Problem::new(&why)))
    }
    /// Checks the downloaded archive against its published checksum and keeps what is needed of it.
    pub fn install_engine(&self, archive: &mut dyn std::io::Read) -> Result<(), Problem> {
        let done = self.engine.install(archive);
        done.map_err(|message| Problem::new(&message))
    }

    /// The files of one design. `name` is the name of its Eng Academi file, and every file is named after it.
    ///
    /// A design that cannot be converted gives its Eng Academi file, with a note that says why.
    pub fn write(&self, name: &str, master: &[u8], choices: &Choices) -> Result<Written, Problem> {
        let group = self.group(name, master, choices)?;
        let files = group.made.into_iter().filter_map(|made| {
            Some(WorkFile {
                name: made.name,
                bytes: made.bytes?,
                back: made.back,
            })
        });
        Ok(Written {
            files: files.collect(),
            kinds: group.kinds,
            notes: group.notes,
        })
    }

    fn group(&self, name: &str, master: &[u8], choices: &Choices) -> Result<Group, Problem> {
        let (stem, form) = names::split(name)
            .ok_or_else(|| Problem::new(&format!("{name} is not an Eng Academi design.")))?;
        let own = name.rsplit('/').next().unwrap_or(name);
        let mut group = Group::default();
        let parts = if master.len() > LARGEST {
            Err(format!(
                "{own} is larger than 40 MB, so Trunk keeps the Eng Academi file."
            ))
        } else if !json::valid(master) {
            Err(format!("{own} is damaged, so Trunk keeps it as it is."))
        } else {
            self.parts(stem, form, master, choices, &mut group)
        };
        let failed = parts.is_err();
        if let Err(why) = parts {
            group.notes.push(why);
        }
        if failed
            || group.light
            || group.made.is_empty()
            || group.kinds.iter().any(|&kind| choices.light(kind))
        {
            let light = Made {
                name: own.into(),
                bytes: Some(master.to_vec()),
                back: Back::Exact,
                place: Place::Light,
            };
            if failed {
                group.made.clear();
            }
            group.made.push(light);
        }
        Ok(group)
    }

    fn parts(
        &self,
        stem: &str,
        form: Form,
        master: &[u8],
        choices: &Choices,
        group: &mut Group,
    ) -> Result<(), String> {
        let mut names = Names::default();
        match form {
            Form::Board => {
                group.kinds.push(Kind::Board);
                if !choices.light(Kind::Board) {
                    group.made = board::write(stem, master, &mut names)?;
                }
            }
            Form::Checkpoint | Form::Cad => {
                let cad = cad::read(master)?;
                if cad.drawing.is_some() {
                    group.kinds.push(Kind::Drawing);
                    if !choices.light(Kind::Drawing) {
                        let drawing = cad::write_drawing(stem, &cad, &mut names);
                        group.made.extend(drawing);
                    }
                }
                if cad.model.is_some() {
                    group.kinds.push(Kind::Model);
                    if !choices.light(Kind::Model) {
                        group.made.extend(model::write(
                            stem,
                            &cad,
                            choices.get(Kind::Model),
                            &self.engine,
                            &mut names,
                            &mut group.notes,
                        ));
                    }
                }
            }
            Form::Simulation => {
                let holds = circuit::holds(master);
                if holds.circuit {
                    group.kinds.push(Kind::Circuit);
                }
                if holds.circuit && !choices.light(Kind::Circuit) {
                    let kind = choices.get(Kind::Circuit);
                    // A project says itself what is not in its files, except for logic.
                    let whole = kind == "kicad_sch" && project::is_project(master);
                    let made = if whole {
                        project::write(stem, master, &mut names, &mut group.notes)
                    } else {
                        circuit::write(stem, master, kind, &mut names, &mut group.notes)
                            .map(|made| vec![made])
                    };
                    match made {
                        Ok(made) => {
                            group.made.extend(made);
                            if holds.logic || holds.calculators && !whole {
                                group.notes.push(format!("{stem} also has logic or calculators, which a circuit file cannot show. They stay in the design."));
                            }
                        }
                        Err(why) => {
                            group.notes.push(why);
                            group.light = true;
                        }
                    }
                }
                let sources = code::write(stem, master, &mut names)?;
                if !sources.is_empty() {
                    group.kinds.push(Kind::Code);
                    if !choices.light(Kind::Code) {
                        group.made.extend(sources);
                    }
                }
            }
            Form::Materials | Form::Waveform | Form::Figure | Form::Study => {
                let kind = match form {
                    Form::Study => Kind::Study,
                    _ => Kind::Results,
                };
                group.kinds.push(kind);
                if !choices.light(kind) {
                    let chosen = choices.get(kind);
                    let made =
                        results::write(stem, form, master, chosen, &mut names, &mut group.notes);
                    group.made = made.map_err(|why| {
                        format!("{stem} {why}. Trunk keeps the Eng Academi file.")
                    })?;
                }
            }
        }
        Ok(())
    }

    /// The next version of a design whose files were edited.
    ///
    /// `edited` holds every working file as it is now, `None` for a deleted one, and any new file that [`belongs`] to the
    /// design. New files that found no place in it are not in `absorbed` and stay ordinary files.
    pub fn read_back(
        &self,
        name: &str,
        master: &[u8],
        choices: &Choices,
        edited: &[(String, Option<Vec<u8>>)],
    ) -> Result<Back2, Problem> {
        let group = self.group(name, master, choices)?;
        let (stem, form) =
            names::split(name).ok_or_else(|| Problem::new("This is not an Eng Academi design."))?;
        let mut back = Back2 {
            master: master.to_vec(),
            ..Back2::default()
        };
        let mut edits: Vec<Edit> = Vec::new();
        for (name, now) in edited {
            let made = group.made.iter().find(|made| made.name == *name);
            let was = made.and_then(|made| made.bytes.as_ref());
            if now.as_ref() == was || made.is_none() && now.is_none() {
                continue;
            }
            // The 3D engine may have come to this computer, or left it, since a model was written.
            let model = || match name.strip_prefix(stem)? {
                ".sc" if group.kinds.contains(&Kind::Model) => Some(&Place::Model),
                ".step" if group.kinds.contains(&Kind::Model) => Some(&Place::Shape),
                _ => None,
            };
            let edit = Edit {
                name,
                now: now.as_deref(),
                was: was.map(Vec::as_slice),
                place: made.map(|made| &made.place).or_else(model),
            };
            if edit.place == Some(&Place::Copy) {
                if edit.now.is_some() {
                    back.notes.push(format!("{name} was made for viewing. The change in it is not saved with the design."));
                }
                continue;
            }
            edits.push(edit);
        }
        if let Some(at) = edits
            .iter()
            .position(|edit| edit.place == Some(&Place::Light))
        {
            let light = edits.swap_remove(at);
            if let Some(other) = edits.iter().find(|edit| edit.place.is_some()) {
                return Err(other.problem(&format!(
                    "and {} were both changed, and they are the same design. Restore one of them",
                    light.name
                )));
            }
            let now = light.now.ok_or_else(|| light.gone())?;
            if !json::valid(now) {
                return Err(light.problem("is not a complete Eng Academi file"));
            }
            back.master = now.to_vec();
            return Ok(back);
        }
        if edits.is_empty() {
            return Ok(back);
        }
        match form {
            Form::Board => back.absorbed = board::back(stem, &mut back.master, &edits)?,
            Form::Checkpoint | Form::Cad => {
                let mut cad = cad::read(master).map_err(|why| Problem::new(&why))?;
                for edit in &edits {
                    match edit.place {
                        Some(Place::Drawing) => {
                            cad::back_drawing(&mut cad, &mut back.master, edit)?
                        }
                        Some(Place::Model) => {
                            model::back(&mut cad, &mut back.master, edit, &self.engine)?
                        }
                        Some(Place::Shape) => {
                            let (loses, notes) = (&mut back.loses, &mut back.notes);
                            let engine = &self.engine;
                            model::back_shape(
                                &mut cad,
                                &mut back.master,
                                edit,
                                engine,
                                loses,
                                notes,
                            )?
                        }
                        _ => {}
                    }
                }
            }
            Form::Simulation => {
                let circuits = |edit: &Edit| edit.place == Some(&Place::Circuit);
                let of_project = |place: &Place| matches!(place, Place::Project(_));
                let sheets = group.made.iter().filter(|made| of_project(&made.place));
                let sheets = sheets.count();
                if sheets > 0 {
                    let notes = &mut back.notes;
                    let project = project::back(stem, &mut back.master, sheets > 1, &edits, notes)?;
                    // A new file belongs either to the project or to the sources beside it.
                    edits.retain(|edit| {
                        !edit.place.is_some_and(of_project)
                            && !project.iter().any(|name| name == edit.name)
                    });
                    back.absorbed = project;
                }
                if edits.iter().any(|edit| !circuits(edit)) {
                    let sources = code::back(stem, &mut back.master, &edits)?;
                    back.absorbed.extend(sources);
                }
                for edit in edits.iter().filter(|edit| circuits(edit)) {
                    let kind = choices.get(Kind::Circuit);
                    let (loses, notes) = (&mut back.loses, &mut back.notes);
                    circuit::back(stem, &mut back.master, kind, edit, loses, notes)?;
                }
            }
            Form::Materials | Form::Waveform | Form::Figure | Form::Study => {}
        }
        Ok(back)
    }

    /// One design from two that were both made from `base`. `None` when a person has to choose.
    ///
    /// Circuits are merged part by part and net by net, and imported source projects file by file. Of every other design,
    /// only one side may have changed.
    pub fn merge(
        &self,
        name: &str,
        base: &[u8],
        ours: &[u8],
        theirs: &[u8],
    ) -> Result<Option<Vec<u8>>, Problem> {
        if ours == theirs || theirs == base {
            return Ok(Some(ours.to_vec()));
        }
        if ours == base {
            return Ok(Some(theirs.to_vec()));
        }
        Ok(match names::split(name) {
            Some((stem, Form::Simulation)) => circuit::merge(stem, base, ours, theirs),
            _ => None,
        })
    }

    /// What changed between two versions of a design, one line for each change.
    pub fn describe(&self, name: &str, before: Option<&[u8]>, after: Option<&[u8]>) -> Vec<String> {
        if before == after {
            return vec![];
        }
        if let (Some(before), Some(after)) = (before, after) {
            let lines = compare::describe(name, before, after);
            if !lines.is_empty() {
                return lines;
            }
        }
        let files = |master: Option<&[u8]>| {
            master
                .and_then(|master| self.write(name, master, &faithful()).ok())
                .map_or(vec![], |written| written.files)
        };
        let (was, is) = (files(before), files(after));
        let find = |files: &[WorkFile], name: &str| {
            files
                .iter()
                .find(|file| file.name == name)
                .map(|file| file.bytes.clone())
        };
        let mut lines: Vec<String> = Vec::new();
        for file in is.iter().chain(&was) {
            let line = match (find(&was, &file.name), find(&is, &file.name)) {
                (None, _) => format!("{} added", file.name),
                (_, None) => format!("{} removed", file.name),
                (was, is) if was != is => format!("{} changed", file.name),
                _ => continue,
            };
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
        if lines.is_empty() {
            // Something no other program shows: a title, a layout, a link to another design.
            lines.push(format!(
                "{} changed",
                name.rsplit('/').next().unwrap_or(name)
            ));
        }
        lines
    }
}
