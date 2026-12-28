//! Circuits as KiCad schematics and SPICE files. The website's own converters do the work, in the sandbox.
use crate::{json, names::Names, sandbox, Back, Edit, Made, Place, Problem};
use serde_json::Value;

/// Whether the design has a circuit, and what it has beside it that no circuit file can show.
pub struct Holds {
    pub circuit: bool,
    pub logic: bool,
    pub calculators: bool,
}

pub fn holds(master: &[u8]) -> Holds {
    let at = json::find(master, &["design".into(), "nodes".into()]);
    let nodes: Vec<Value> = at
        .and_then(|at| serde_json::from_slice(&master[at]).ok())
        .unwrap_or_default();
    let logic = json::find(master, &["design".into(), "digital".into()]).is_some();
    let electrical = nodes
        .iter()
        .filter(|node| node["kind"] == "electrical")
        .count();
    Holds {
        circuit: electrical > 0,
        logic,
        calculators: electrical < nodes.len(),
    }
}

/// The name of the file without its ending, as KiCad keeps it inside a schematic.
fn project(stem: &str) -> &str {
    stem.rsplit('/').next().unwrap_or(stem)
}

fn text(master: &[u8]) -> Result<&str, String> {
    std::str::from_utf8(master).map_err(|_| "is damaged".into())
}

fn words(answer: &Value, key: &str) -> Vec<String> {
    let list = answer[key].as_array().into_iter().flatten();
    list.filter_map(|word| Some(word.as_str()?.to_string()))
        .collect()
}

/// The circuit as the file this person picked. The error says why there is none.
pub fn write(
    stem: &str,
    master: &[u8],
    kind: &str,
    names: &mut Names,
    notes: &mut Vec<String>,
) -> Result<Made, String> {
    let name = names
        .claim(&format!("{stem}.{kind}"))
        .ok_or("This design has no name that a file could have.")?;
    let answer = sandbox::call("write", &[text(master)?, project(stem), kind])
        .map_err(|why| format!("{} {why}.", project(stem)))?;
    if let Some(problem) = answer["problem"].as_str() {
        return Err(format!("{}: {problem}", project(stem)));
    }
    let made = answer["text"]
        .as_str()
        .ok_or("The converter gave no file.")?;
    notes.extend(words(&answer, "notes"));
    Ok(Made {
        name,
        bytes: Some(made.into()),
        back: Back::Merged,
        place: Place::Circuit,
    })
}

/// Merges an edited schematic or SPICE file into its design.
pub fn back(
    stem: &str,
    master: &mut Vec<u8>,
    kind: &str,
    edit: &Edit,
    loses: &mut Vec<String>,
    notes: &mut Vec<String>,
) -> Result<(), Problem> {
    let edited = edit.text()?.ok_or_else(|| edit.gone())?;
    let design = text(master).map_err(|why| edit.problem(&why))?;
    let answer = sandbox::call("back", &[design, project(stem), kind, edited])
        .map_err(|why| edit.problem(&why))?;
    if let Some(problem) = answer["problem"].as_str() {
        return Err(edit.problem(problem.trim_end_matches('.')));
    }
    let named = |line: String| format!("{}: {line}", edit.name);
    notes.extend(words(&answer, "notes").into_iter().map(named));
    loses.extend(words(&answer, "loses").into_iter().map(|what| {
        format!(
            "{} would lose {what}, which an Eng Academi design has no place for.",
            edit.name
        )
    }));
    // Without a new text the file only looks different, and the design is the one it was.
    if let Some(next) = answer["master"].as_str() {
        *master = next.into();
    }
    Ok(())
}

/// One design from two that were both made from `base`. `None` when a person has to choose.
pub fn merge(stem: &str, base: &[u8], ours: &[u8], theirs: &[u8]) -> Option<Vec<u8>> {
    let sides = [text(base).ok()?, text(ours).ok()?, text(theirs).ok()?];
    let answer = sandbox::call("merge", &[sides[0], sides[1], sides[2], project(stem)]).ok()?;
    // A design that cannot be read is no reason to stop. Somebody has to look at it, and sees both.
    Some(answer["master"].as_str()?.into())
}
