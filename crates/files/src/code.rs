//! Source files a design holds: HDL, firmware, and whole projects imported from other tools.
use crate::{
    json::{self, Key},
    names::Names,
    text_back, Back, Edit, Made, Problem,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

/// What the website accepts. A larger edit would leave a design nobody can open.
const HDL: usize = 384 * 1024;
const PROJECT: usize = 3 * 1024 * 1024;
const PROJECT_FILES: usize = 256;
const C_SOURCE: usize = 32 * 1024;
const PROGRAM: usize = 256 * 1024;
const DEEPEST: usize = 5;

const DIGITAL: [&str; 3] = ["design", "digital", "sourceFiles"];
const IMPORTED: [&str; 3] = ["design", "industry", "files"];

#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    /// A file of the logic editor, by position.
    Digital(usize),
    /// A file of an imported project, by position.
    Imported(usize),
    /// Every place in the design that holds this program. The units of one chip each carry a copy.
    Firmware(Vec<Step>, &'static str),
}

/// The way to one definition: positions in `nodes`, and whether the last one keeps its model as text.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    nodes: Vec<usize>,
    bound: bool,
}

struct Source {
    wish: String,
    ending: String,
    bytes: Vec<u8>,
    place: Place,
}

fn ending(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rfind('.')
        .filter(|&at| at > 0 && name.len() - at <= 16)
        .map_or(".txt", |at| &name[at..])
        .to_string()
}

fn sources(master: &[u8]) -> Result<Vec<Source>, String> {
    let file: Value = serde_json::from_slice(master).map_err(|_| "This design file is damaged.")?;
    let damaged = || "This design file is damaged.".to_string();
    let design = &file["design"];
    let mut found = Vec::new();
    let shown = &design["digital"]["sourceNames"];
    for (at, source) in design["digital"]["sourceFiles"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let path = source["path"].as_str().ok_or_else(damaged)?;
        // The editor lets people name the two files it writes itself.
        let wish = shown[path.replace(".v", ".sv").as_str()]
            .as_str()
            .unwrap_or(path)
            .to_string();
        let bytes = source["text"].as_str().ok_or_else(damaged)?.into();
        found.push(Source {
            ending: ending(&wish),
            wish,
            bytes,
            place: Place::Digital(at),
        });
    }
    for (at, source) in design["industry"]["files"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let wish = source["path"].as_str().ok_or_else(damaged)?.to_string();
        let content = source["content"].as_str().ok_or_else(damaged)?;
        let bytes = if source["encoding"] == "base64" {
            STANDARD.decode(content).map_err(|_| damaged())?
        } else {
            content.into()
        };
        found.push(Source {
            ending: ending(&wish),
            wish,
            bytes,
            place: Place::Imported(at),
        });
    }
    firmware(&design["nodes"], &mut vec![], "", &mut found);
    Ok(found)
}

/// Programs inside the chips of a circuit, however deep the blocks around them are.
fn firmware(nodes: &Value, path: &mut Vec<usize>, within: &str, found: &mut Vec<Source>) {
    if path.len() >= DEEPEST {
        return;
    }
    for (at, node) in nodes.as_array().into_iter().flatten().enumerate() {
        let params = &node["params"];
        let definition = &params["definition"];
        let reference = params["kicad"]["reference"]
            .as_str()
            .or(params["reference"].as_str())
            .unwrap_or("U");
        path.push(at);
        let model = definition["kicad"]["simulation"]["modelSource"]
            .as_str()
            .and_then(|text| serde_json::from_str::<Value>(text).ok());
        let bound = model.is_some();
        let program = &model.as_ref().unwrap_or(definition)["firmware"];
        if let (Some(format), Some(name), Some(content)) = (
            program["format"].as_str(),
            program["name"].as_str(),
            program["content"].as_str(),
        ) {
            let format = ["c", "elf", "hex", "uf2"]
                .into_iter()
                .find(|known| *known == format);
            let bytes = if format == Some("c") {
                Some(content.into())
            } else {
                STANDARD.decode(content).ok()
            };
            if let (Some(format), Some(bytes)) = (format, bytes) {
                let ending = format!(".{format}");
                let name = if name.to_ascii_lowercase().ends_with(&ending) {
                    name.to_string()
                } else {
                    format!("{name}{ending}")
                };
                let wish = format!("{within}{reference} {name}");
                let step = Step {
                    nodes: path.clone(),
                    bound,
                };
                let twin = found
                    .iter_mut()
                    .find(|other| other.wish == wish && other.bytes == bytes);
                match twin.map(|other| &mut other.place) {
                    Some(Place::Firmware(steps, _)) => steps.push(step),
                    _ => found.push(Source {
                        wish,
                        ending,
                        bytes,
                        place: Place::Firmware(vec![step], format),
                    }),
                }
            }
        }
        firmware(
            &definition["nodes"],
            path,
            &format!("{within}{reference}."),
            found,
        );
        path.pop();
    }
}

pub fn write(stem: &str, master: &[u8], names: &mut Names) -> Result<Vec<Made>, String> {
    let sources = sources(master)?;
    let alone = sources.len() == 1;
    let made = sources.into_iter().map(|source| {
        // One file is named after the design. Several keep their names in a folder.
        let wish = if alone {
            format!("{stem}{}", source.ending)
        } else {
            format!("{stem}/{}", source.wish)
        };
        let name = names
            .claim(&wish)
            .ok_or("This design names a file outside its folder.")?;
        Ok(Made {
            name,
            bytes: Some(source.bytes),
            back: Back::Exact,
            place: crate::Place::Source(source.place),
        })
    });
    made.collect()
}

fn path(steps: &[&'static str]) -> Vec<Key<'static>> {
    steps.iter().map(|&step| step.into()).collect()
}

/// The checksum the website asks for. `None` when the file was not written the way a browser writes it.
fn digest(master: &[u8]) -> Option<String> {
    let design = json::find(master, &["design".into()])?;
    Some(hex(&json::compact(&master[design])))
}

pub fn hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Puts edited sources back. Returns the new files that are now part of the design.
pub fn back(stem: &str, master: &mut Vec<u8>, edits: &[Edit]) -> Result<Vec<String>, Problem> {
    if digest(master) != json::string(master, &["designSha256".into()]) {
        return Err(Problem::new("The checksum of this design does not match its contents. Open it on the website and save it once."));
    }
    let list = |steps: [&'static str; 3]| -> Option<Vec<Value>> {
        json::find(master, &path(&steps)).and_then(|at| serde_json::from_slice(&master[at]).ok())
    };
    let (mut digital, mut imported) = (list(DIGITAL), list(IMPORTED));
    let mut absorbed = Vec::new();
    for edit in edits {
        match edit.place {
            Some(crate::Place::Source(Place::Digital(at))) => {
                let Some(file) = digital.as_mut().and_then(|files| files.get_mut(*at)) else {
                    continue;
                };
                match edit.text()? {
                    Some(now) => {
                        let now = text_back(file["text"].as_str().unwrap_or_default(), now);
                        if now.len() > HDL {
                            return Err(edit.problem(
                                "is too large. Eng Academi keeps HDL files up to 384 KB",
                            ));
                        }
                        file["text"] = now.into();
                    }
                    None => *file = Value::Null,
                }
            }
            Some(crate::Place::Source(Place::Imported(at))) => {
                let Some(file) = imported.as_mut().and_then(|files| files.get_mut(*at)) else {
                    continue;
                };
                match edit.now {
                    Some(now) => {
                        let was = file["content"].as_str().unwrap_or_default().to_string();
                        let text = std::str::from_utf8(now)
                            .ok()
                            .filter(|_| file["encoding"] == "utf8");
                        file["encoding"] = if text.is_some() { "utf8" } else { "base64" }.into();
                        file["content"] = text
                            .map_or_else(
                                || STANDARD.encode(now),
                                |now| text_back(&was, now).into_owned(),
                            )
                            .into();
                    }
                    None => *file = Value::Null,
                }
            }
            Some(crate::Place::Source(Place::Firmware(steps, format))) => {
                program(master, steps, format, edit)?
            }
            Some(_) => {}
            None => {
                let (Some(now), Some(name)) =
                    (edit.now, edit.name.strip_prefix(&format!("{stem}/")))
                else {
                    continue;
                };
                let text = std::str::from_utf8(now).ok();
                if let Some(files) = &mut imported {
                    let (encoding, content) = text.map_or_else(
                        || ("base64", STANDARD.encode(now)),
                        |text| ("utf8", text.into()),
                    );
                    files.push(json!({"path": name, "encoding": encoding, "content": content}));
                } else if let (Some(files), Some(text), true) = (&mut digital, text, hdl_name(name))
                {
                    if files.len() >= 8 || now.len() > HDL {
                        continue;
                    }
                    files.push(json!({"path": name, "text": text}));
                } else {
                    continue;
                }
                absorbed.push(edit.name.to_string());
            }
        }
    }
    for (steps, files) in [(DIGITAL, digital), (IMPORTED, imported)] {
        let (Some(mut files), Some(at)) = (files, json::find(master, &path(&steps))) else {
            continue;
        };
        files.retain(|file| !file.is_null());
        if steps == IMPORTED {
            let size: usize = files
                .iter()
                .map(|file| file["content"].as_str().map_or(0, str::len))
                .sum();
            if size > PROJECT || files.len() > PROJECT_FILES {
                return Err(Problem::new(&format!("The source files in {stem} are too large. Eng Academi keeps up to 3 MB in {PROJECT_FILES} files with one design.")));
            }
        }
        if serde_json::from_slice::<Vec<Value>>(&master[at])
            .ok()
            .as_ref()
            != Some(&files)
        {
            splice(master, &steps, &files);
        }
    }
    seal(master);
    Ok(absorbed)
}

/// Writes a list of files, changing only the entries that differ when their number stayed the same.
fn splice(master: &mut Vec<u8>, steps: &[&'static str; 3], files: &[Value]) {
    let whole = path(steps);
    let Some(was) = json::find(master, &whole)
        .and_then(|at| serde_json::from_slice::<Vec<Value>>(&master[at]).ok())
    else {
        return;
    };
    if was.len() != files.len() {
        json::put(
            master,
            &whole,
            Value::from(files.to_vec()).to_string().as_bytes(),
        );
        return;
    }
    for (at, (was, now)) in was.iter().zip(files).enumerate() {
        for (key, value) in now.as_object().into_iter().flatten() {
            if was[key] != *value {
                json::put(
                    master,
                    &[&whole[..], &[at.into(), key.as_str().into()]].concat(),
                    value.to_string().as_bytes(),
                );
            }
        }
    }
}

pub fn seal(master: &mut Vec<u8>) {
    if let Some(digest) = digest(master) {
        json::put(master, &["designSha256".into()], &json::quoted(&digest));
    }
}

fn hdl_name(name: &str) -> bool {
    name.strip_suffix(".sv").is_some_and(|stem| {
        stem.len() <= 64
            && stem.starts_with(|c: char| c.is_ascii_alphabetic())
            && stem
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
    })
}

fn program(master: &mut Vec<u8>, steps: &[Step], format: &str, edit: &Edit) -> Result<(), Problem> {
    let now = edit.now.ok_or_else(|| edit.gone())?;
    let limit = if format == "c" { C_SOURCE } else { PROGRAM };
    if now.is_empty() || now.len() > limit {
        return Err(edit.problem(&format!(
            "is too large. Eng Academi keeps {} KB for a program of this type",
            limit / 1024
        )));
    }
    let content = if format == "c" {
        edit.text()?.unwrap_or_default().replace("\r\n", "\n")
    } else {
        STANDARD.encode(now)
    };
    for step in steps {
        let mut at: Vec<Key> = vec!["design".into()];
        for (depth, &node) in step.nodes.iter().enumerate() {
            if depth > 0 {
                at.extend(path(&["params", "definition"]));
            }
            at.extend([Key::from("nodes"), node.into()]);
        }
        at.extend(path(&["params", "definition"]));
        let own = path(&["firmware", "content"]);
        if !step.bound {
            json::put(master, &[at, own].concat(), &json::quoted(&content));
            continue;
        }
        // The chip came from KiCad: its model is kept as text, with a checksum of its own.
        at.extend(path(&["kicad", "simulation"]));
        let source = [&at[..], &["modelSource".into()]].concat();
        let Some(mut model) = json::string(master, &source).map(String::into_bytes) else {
            continue;
        };
        json::put(&mut model, &own, &json::quoted(&content));
        json::put(
            master,
            &source,
            &json::quoted(&String::from_utf8_lossy(&model)),
        );
        json::put(
            master,
            &[at, vec!["modelHash".into()]].concat(),
            &json::quoted(&hex(&model)),
        );
    }
    Ok(())
}
