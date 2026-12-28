//! Circuit boards. `.eapcb.json` holds the texts of a KiCad project, so nothing is converted: the board, its settings
//! and its rules are taken out and put back.
use crate::{
    json::{self, Key},
    names::Names,
    sexpr, text_back, Back, Edit, Made, Problem,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{Map, Value};

/// What KiCad 10 writes into a project it finds empty.
const NEW_PROJECT: &str = include_str!("new_project.json");
/// The name of a project inside the design. On a computer it is named after the design's file.
const NEUTRAL: &str = "board";
/// The website opens boards up to this size.
const LARGEST: usize = 8 * 1024 * 1024;
const MODELS: &str = "${KIPRJMOD}/EngAcademiModels/";

struct Board {
    /// Where the KiCad document stands in the file.
    at: Vec<Key<'static>>,
    board: String,
    project: String,
    rules: Option<String>,
    /// Files that came with an imported KiCad project: its schematic, libraries and models. Path and Base64.
    companions: Vec<(String, String)>,
    /// The board's path among them.
    path: String,
}

fn read(master: &[u8]) -> Result<Board, String> {
    let damaged = || "This board file is damaged.".to_string();
    let at: Vec<Key> = match json::string(master, &["format".into()]).as_deref() {
        Some("engacademi.pcb.project.v1") => vec!["document".into()],
        Some("engacademi.kicad.document.v1") => vec![],
        _ => return Err("This board was saved before Eng Academi used KiCad boards. Open it on the website and save it once.".into()),
    };
    let text = |name: &'static str| json::string(master, &[&at[..], &[name.into()]].concat());
    let archive = json::find(master, &[&at[..], &["archiveFiles".into()]].concat());
    let archive: Value = archive
        .map_or(Ok(Value::Null), |at| serde_json::from_slice(&master[at]))
        .map_err(|_| damaged())?;
    let companions = archive["files"].as_object().map(|files| {
        files
            .iter()
            .filter_map(|(path, data)| Some((path.clone(), data.as_str()?.to_string())))
            .collect()
    });
    Ok(Board {
        board: text("board").ok_or_else(damaged)?,
        project: text("project").unwrap_or_else(|| "{}".into()),
        rules: text("rules"),
        companions: companions.unwrap_or_default(),
        path: archive["boardPath"]
            .as_str()
            .unwrap_or("board.kicad_pcb")
            .into(),
        at,
    })
}

/// The project as a person gets it, named after the design, or back under its neutral name.
fn renamed(project: &str, from: &str, to: &str) -> String {
    let mut text = project.as_bytes().to_vec();
    let name = ["meta".into(), "filename".into()];
    if json::find(&text, &name).is_some() {
        json::put(&mut text, &name, &json::quoted(&format!("{to}.kicad_pro")));
    }
    for sheet in 0.. {
        let name = [
            "schematic".into(),
            "top_level_sheets".into(),
            Key::At(sheet),
            "filename".into(),
        ];
        let Some(file) = json::string(&text, &name) else {
            break;
        };
        if file == format!("{from}.kicad_sch") {
            json::put(&mut text, &name, &json::quoted(&format!("{to}.kicad_sch")));
        }
    }
    String::from_utf8(text).unwrap_or_else(|_| project.into())
}

fn stem_of(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.get(..name.len().saturating_sub(".kicad_pcb".len()))
        .filter(|stem| !stem.is_empty())
        .unwrap_or(NEUTRAL)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    Board,
    Project,
    Rules,
    /// A file that came with the project, by position.
    Companion(usize),
}

/// The 3D models and footprints a board carries in its project settings.
fn libraries(project: &str, folder: &str) -> Vec<Made> {
    let mut files: Vec<Made> = Vec::new();
    let settings: Value = serde_json::from_str(project).unwrap_or_default();
    let known = |text: &str| text.len() == 64 && text.bytes().all(|c| c.is_ascii_hexdigit());
    let mut add = |name: String, source: &str| {
        if !files.iter().any(|file| file.name == name) {
            files.push(Made {
                name,
                bytes: Some(source.into()),
                back: Back::Copy,
                place: crate::Place::Copy,
            });
        }
    };
    for (digest, asset) in settings["engacademi_footprint_assets"]
        .as_object()
        .into_iter()
        .flatten()
    {
        for (_, model) in asset["models"].as_object().into_iter().flatten() {
            if let (Some(sha), Some(format), Some(source)) = (
                model["sha256"].as_str(),
                model["format"].as_str(),
                model["source"].as_str(),
            ) {
                if known(sha) && matches!(format, "step" | "wrl") {
                    add(format!("{folder}EngAcademiModels/{sha}.{format}"), source);
                }
            }
        }
        if let Some(source) = asset["source"].as_str().filter(|_| known(digest)) {
            add(
                format!("{folder}EngAcademiSaved.pretty/Footprint_{digest}.kicad_mod"),
                source,
            );
        }
    }
    files
}

/// Where a board finds its 3D models on this computer, `${KIPRJMOD}` being the folder of its project.
fn models(design: &Board, stem: &str) -> String {
    if design.companions.is_empty() {
        format!("${{KIPRJMOD}}/{stem}/EngAcademiModels/")
    } else {
        MODELS.into()
    }
}

pub fn write(stem: &str, master: &[u8], names: &mut Names) -> Result<Vec<Made>, String> {
    let design = read(master)?;
    let mut claim = |wish: &str| {
        names
            .claim(wish)
            .ok_or_else(|| "This board names a file outside its folder.".to_string())
    };
    // A board alone stands next to its circuit, so that KiCad sees one project. One that came with more files keeps
    // them, and their references to each other, in a folder of its own.
    let folder = match design.path.rfind('/') {
        _ if design.companions.is_empty() => String::new(),
        Some(at) => claim(&format!("{stem}/{}", &design.path[..at]))? + "/",
        None => format!("{stem}/"),
    };
    let exact = |name: String, text: Option<String>, place| Made {
        name,
        bytes: text.map(String::into_bytes),
        back: Back::Exact,
        place: crate::Place::Board(place),
    };
    let project = renamed(&design.project, stem_of(&design.path), stem);
    let mut files = vec![
        exact(
            claim(&format!("{folder}{stem}.kicad_pcb"))?,
            Some(design.board.replace(MODELS, &models(&design, stem))),
            Place::Board,
        ),
        exact(
            claim(&format!("{folder}{stem}.kicad_pro"))?,
            Some(project),
            Place::Project,
        ),
        exact(
            claim(&format!("{folder}{stem}.kicad_dru"))?,
            design.rules.clone(),
            Place::Rules,
        ),
    ];
    let imported = &design.path[..design.path.len().saturating_sub(".kicad_pcb".len())];
    for (at, (path, data)) in design.companions.iter().enumerate() {
        // The schematic of the same project has to share its new name.
        let name = match path
            .strip_prefix(imported)
            .filter(|rest| rest.starts_with('.') && !rest.contains('/'))
        {
            Some(ending) => claim(&format!("{folder}{stem}{ending}"))?,
            None => claim(&format!("{stem}/{path}"))?,
        };
        let bytes = STANDARD
            .decode(data)
            .map_err(|_| "This board file is damaged.")?;
        files.push(Made {
            name,
            bytes: Some(bytes),
            back: Back::Exact,
            place: crate::Place::Board(Place::Companion(at)),
        });
    }
    let own = if folder.is_empty() {
        format!("{stem}/")
    } else {
        folder
    };
    for library in libraries(&design.project, &own) {
        if !files
            .iter()
            .any(|file| file.name.eq_ignore_ascii_case(&library.name))
        {
            files.push(library);
        }
    }
    Ok(files)
}

/// Puts edited files back. Returns the new files that are now part of the design.
pub fn back(stem: &str, master: &mut Vec<u8>, edits: &[Edit]) -> Result<Vec<String>, Problem> {
    let design = read(master).map_err(|why| Problem::new(&why))?;
    let place = |name: &'static str| [&design.at[..], &[name.into()]].concat();
    let mut absorbed = Vec::new();
    let mut companions = design.companions.clone();
    for edit in edits {
        match edit.place {
            Some(crate::Place::Board(Place::Board)) => {
                let now = edit.text()?.ok_or_else(|| edit.gone())?;
                let now = text_back(&design.board, now).replace(&models(&design, stem), MODELS);
                let meaning =
                    sexpr::meaning(&now).filter(|_| now.trim_start().starts_with("(kicad_pcb"));
                let meaning =
                    meaning.ok_or_else(|| edit.problem("is not a complete KiCad board"))?;
                if sexpr::meaning(&design.board) != Some(meaning) {
                    json::put(master, &place("board"), &json::quoted(&now));
                }
            }
            Some(crate::Place::Board(Place::Project)) => {
                // KiCad makes a new project file when there is none, so a missing one says nothing.
                let Some(now) = edit.text()? else { continue };
                let settings = serde_json::from_str(now).ok().filter(Value::is_object);
                let settings =
                    settings.ok_or_else(|| edit.problem("is not a complete KiCad project"))?;
                if !same_project(&design.project, &settings) {
                    let now = renamed(
                        &text_back(&design.project, now),
                        stem,
                        stem_of(&design.path),
                    );
                    json::put(master, &place("project"), &json::quoted(&now));
                }
            }
            Some(crate::Place::Board(Place::Rules)) => {
                let was = design.rules.as_deref();
                let now = edit
                    .text()?
                    .map(|now| text_back(was.unwrap_or_default(), now));
                if now.as_deref().map(str::trim_end) != was.map(str::trim_end) {
                    json::put(
                        master,
                        &place("rules"),
                        &now.map_or(b"null".to_vec(), |now| json::quoted(&now)),
                    );
                }
            }
            Some(crate::Place::Board(Place::Companion(at))) => {
                companions[*at].1 = edit
                    .now
                    .map(|bytes| STANDARD.encode(bytes))
                    .unwrap_or_default();
            }
            Some(_) => {}
            None => {
                // A new sheet or library, saved next to the ones that came with the project.
                let path = edit.name.strip_prefix(&format!("{stem}/"));
                if let (Some(bytes), Some(path), false) =
                    (edit.now, path, design.companions.is_empty())
                {
                    companions.push((path.into(), STANDARD.encode(bytes)));
                    absorbed.push(edit.name.to_string());
                }
            }
        }
    }
    if companions != design.companions {
        let kept = companions.into_iter().filter(|(_, data)| !data.is_empty());
        let files: Map<String, Value> = kept.map(|(path, data)| (path, data.into())).collect();
        json::put(
            master,
            &[place("archiveFiles"), vec!["files".into()]].concat(),
            Value::Object(files).to_string().as_bytes(),
        );
    }
    if json::find(master, &design.at).map_or(0, |at| at.len()) > LARGEST {
        return Err(Problem::new("This board is too large. Eng Academi keeps boards up to 8 MB, with their libraries and models."));
    }
    Ok(absorbed)
}

fn same_project(was: &str, now: &Value) -> bool {
    let was: Value = serde_json::from_str(was).unwrap_or_default();
    let new: Value =
        serde_json::from_str(NEW_PROJECT).expect("new_project.json is part of the program");
    same(&was, now, &new, "")
}

/// Whether two project settings mean the same. KiCad adds every setting that is missing with the value it uses anyway.
fn same(was: &Value, now: &Value, new: &Value, name: &str) -> bool {
    // Things KiCad keeps for itself: format versions, last used folders, and the sheets and boards it found.
    if matches!(
        name,
        "meta" | "last_paths" | "sheets" | "boards" | "top_level_sheets" | "cvpcb"
    ) {
        return true;
    }
    match (was, now) {
        (Value::Object(a), Value::Object(b)) => a.keys().chain(b.keys()).all(|key| {
            // KiCad numbers net classes that have no number yet.
            if key == "priority" && !a.contains_key(key) {
                return true;
            }
            let new = &new[key];
            let (was, now) = (a.get(key).unwrap_or(new), b.get(key).unwrap_or(new));
            same(was, now, new, key) || empty(was) && empty(now)
        }),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b, &new[0], ""))
        }
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap_or(0.), b.as_f64().unwrap_or(0.));
            (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.)
        }
        _ => was == now,
    }
}

fn empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(items) => items.is_empty(),
        _ => false,
    }
}
