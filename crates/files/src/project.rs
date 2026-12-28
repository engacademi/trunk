//! A circuit that came from KiCad files, as the KiCad project it was: its main sheet, the other sheets, and what lay
//! beside them. The website's own writer and reader do the work, in the sandbox.
use crate::{json, names::Names, sandbox, Back, Edit, Made, Problem};
use base64::{engine::general_purpose::STANDARD, Engine};
use flate2::read::DeflateDecoder;
use serde_json::{json, Value};
use std::{collections::HashMap, io::Read};

/// What the website keeps with one design, unpacked.
const LARGEST: u64 = 7 * 1024 * 1024;
const SHEET: &str = ".kicad_sch";

/// Whether the circuit goes back into KiCad files. Older imports hold their files without the drawing of the sheets.
pub fn is_project(master: &[u8]) -> bool {
    let format = ["design", "nativeProject", "format"].map(Into::into);
    json::string(master, &format).as_deref() == Some("kicad.project.v2")
}

fn is_sheet(name: &str) -> bool {
    let cut = name.len().saturating_sub(SHEET.len());
    name.is_char_boundary(cut) && name[cut..].eq_ignore_ascii_case(SHEET)
}

fn text(master: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(master).map_err(|_| "is damaged".into())
}

/// The files as the design holds them.
fn held(master: &[u8]) -> Option<HashMap<String, Vec<u8>>> {
    let at = json::find(
        master,
        &["design", "nativeProject", "files"].map(Into::into),
    )?;
    let files: Vec<Value> = serde_json::from_slice(&master[at]).ok()?;
    let mut left = LARGEST;
    let unpacked = files.iter().map(|file| {
        let (name, size) = (file["name"].as_str()?, file["size"].as_u64()?);
        left = left.checked_sub(size)?;
        let packed = STANDARD.decode(file["data"].as_str()?).ok()?;
        let mut bytes = Vec::new();
        let mut reader = DeflateDecoder::new(&packed[..]).take(size + 1);
        reader.read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 == size).then_some((name.to_string(), bytes))
    });
    unpacked.collect()
}

fn words(answer: &Value, key: &str) -> Vec<String> {
    let list = answer[key].as_array().into_iter().flatten();
    list.filter_map(|word| Some(word.as_str()?.to_string()))
        .collect()
}

/// The files of the project. The main sheet is the first. The error says why there are none.
pub fn write(
    stem: &str,
    master: &[u8],
    names: &mut Names,
    notes: &mut Vec<String>,
) -> Result<Vec<Made>, String> {
    let alone = format!("{stem}{SHEET}");
    let design = text(master).map_err(|why| format!("{stem} {why}."))?;
    let answer = sandbox::call("project", &[design, &alone])
        .map_err(|why| format!("{stem} {why}, so Trunk keeps the Eng Academi file."))?;
    if let Some(problem) = answer["problem"].as_str() {
        return Err(format!(
            "{stem} stays an Eng Academi file: {}.",
            problem.trim_end_matches('.')
        ));
    }
    let broken = || format!("{stem} is damaged, so Trunk keeps it as it is.");
    let held = held(master).ok_or_else(broken)?;
    let root = answer["root"].as_str().ok_or_else(broken)?;
    let files = answer["files"].as_array().ok_or_else(broken)?;
    let mut made = Vec::with_capacity(files.len());
    for file in files {
        let own = file["name"].as_str().ok_or_else(broken)?;
        let bytes = match (file["text"].as_str(), file["held"].as_str()) {
            (Some(text), _) => text.as_bytes().to_vec(),
            (None, old) => held.get(old.unwrap_or(own)).ok_or_else(broken)?.clone(),
        };
        // One file is named after the design. Several keep their names in a folder, because the sheets call each other
        // by them.
        let wish = if files.len() == 1 {
            alone.clone()
        } else {
            format!("{stem}/{own}")
        };
        let name = names
            .claim(&wish)
            .filter(|name| files.len() == 1 || name.split_once('/').is_some_and(|(_, own_name)| own_name == own || !is_sheet(own)))
            .ok_or_else(|| format!("{stem} has a sheet with the name {own}, which not every computer can store, so Trunk keeps the Eng Academi file."))?;
        let sheet = is_sheet(own);
        made.push(Made {
            name,
            bytes: Some(bytes),
            back: if sheet { Back::Merged } else { Back::Exact },
            place: crate::Place::Project(own.into()),
        });
    }
    let main = |file: &Made| matches!(&file.place, crate::Place::Project(own) if own == root);
    made.sort_by_key(|file| !main(file));
    notes.extend(words(&answer, "notes"));
    Ok(made)
}

/// Brings edited files of the project back into the design. Returns the new files that belong to it now.
pub fn back(
    stem: &str,
    master: &mut Vec<u8>,
    several: bool,
    edits: &[Edit],
    notes: &mut Vec<String>,
) -> Result<Vec<String>, Problem> {
    let (alone, folder) = (format!("{stem}{SHEET}"), format!("{stem}/"));
    // The files of a larger project lie in a folder. A sheet by itself lies beside the design, and so do those it calls.
    let on_disk = |own: &str| {
        if several {
            format!("{folder}{own}")
        } else {
            own.to_string()
        }
    };
    let mut files = Vec::new();
    let mut size = 0;
    for edit in edits {
        let own = match edit.place {
            Some(crate::Place::Project(own)) if several => own.as_str(),
            Some(crate::Place::Project(_)) => &alone,
            Some(_) => continue,
            None if several => match edit.name.strip_prefix(&folder) {
                Some(own) => own,
                None => continue,
            },
            None => edit.name,
        };
        // Whatever else somebody puts into the folder is a file of its own.
        if edit.place.is_none()
            && !is_sheet(own)
            && !own.to_ascii_lowercase().ends_with(".kicad_pro")
        {
            continue;
        }
        size += edit.now.map_or(0, <[u8]>::len) as u64;
        if size > LARGEST {
            return Err(edit.problem("is too large. A KiCad project on Eng Academi has up to 7 MB"));
        }
        files.push(match edit.now {
            None => json!({"name": own}),
            Some(_) if is_sheet(own) => json!({"name": own, "text": edit.text()?}),
            Some(now) => json!({"name": own, "data": STANDARD.encode(now)}),
        });
    }
    if files.is_empty() {
        return Ok(vec![]);
    }
    let ours = |edit: &&Edit| matches!(edit.place, Some(crate::Place::Project(_)));
    let first = edits.iter().find(ours).unwrap_or(&edits[0]);
    let design = text(master).map_err(|why| first.problem(&why))?;
    let answer = sandbox::call(
        "projectBack",
        &[design, &alone, &Value::from(files).to_string()],
    )
    .map_err(|why| first.problem(&why))?;
    if let Some(problem) = answer["problem"].as_str() {
        let problem = problem.trim_end_matches('.');
        // What the converter says about the design as a whole begins with a verb.
        return Err(
            if ["would ", "could "]
                .iter()
                .any(|verb| problem.starts_with(verb))
            {
                first.problem(problem)
            } else {
                Problem {
                    message: format!("{problem}."),
                    file: Some(first.name.into()),
                    missing: vec![],
                }
            },
        );
    }
    let missing: Vec<String> = words(&answer, "missing")
        .iter()
        .map(|own| on_disk(own))
        .collect();
    if !missing.is_empty() {
        let (it, is) = if missing.len() == 1 {
            ("a sheet", "is")
        } else {
            ("sheets", "are")
        };
        return Err(Problem {
            message: format!(
                "{stem} shows {it} that {is} not there: {}. Put {} into the folder, or take {} out in KiCad.",
                missing.join(", "),
                if missing.len() == 1 { "it" } else { "them" },
                if missing.len() == 1 { "it" } else { "them" },
            ),
            file: Some(first.name.into()),
            missing,
        });
    }
    notes.extend(words(&answer, "notes"));
    if let Some(next) = answer["master"].as_str() {
        *master = next.into();
    }
    Ok(words(&answer, "absorbed")
        .iter()
        .map(|own| on_disk(own))
        .collect())
}
