//! 3D models. A design holds the SolidCraft document with every editable step. The 3D engine makes the other files.
use crate::{
    cad::Cad,
    engine::{Engine, MISSING},
    json,
    names::Names,
    text_back, zip, Back, Edit, Kind, Made, Place, Problem,
};
use serde_json::Value;
use std::io::Cursor;

fn parse(text: &str) -> Option<Value> {
    let model: Value = serde_json::from_str(text).ok()?;
    let known = model["format"]
        .as_str()
        .and_then(|format| format.strip_prefix("solidcraft/"));
    let known = known
        .is_some_and(|version| !version.is_empty() && version.bytes().all(|c| c.is_ascii_digit()));
    (known && model["features"].is_array()).then_some(model)
}

/// The STEP file a model was imported from, when it is the only step of the design.
fn import(model: &Value) -> Option<&str> {
    let [feature] = &model["features"].as_array()?[..] else {
        return None;
    };
    let unnamed = model["params"].as_array().is_none_or(Vec::is_empty);
    let plain = feature["type"] == "import" && feature["suppressed"] != true && unnamed;
    feature["step"]
        .as_str()
        .filter(|step| plain && step.trim_start().starts_with("ISO-10303-21;"))
}

/// The same, when nothing was done with the imported parts since.
fn imported(model: &Value) -> Option<&str> {
    let step = import(model)?;
    let places = |parts: &Value| parts.as_array().cloned().unwrap_or_default();
    let now: Vec<Value> = places(&model["occurrences"])
        .into_iter()
        .map(|mut part| part["transform"].take())
        .collect();
    // An assembly remembers where the file has its parts: each one, then the ones inside it, as they are listed.
    let (mut left, mut was) = (places(&model["features"][0]["components"]), vec![]);
    left.reverse();
    while let Some(mut part) = left.pop() {
        was.push(part["transform"].take());
        left.extend(places(&part["children"]).into_iter().rev());
    }
    let still = |place: &Value| {
        let rows = place.as_array();
        rows.is_none_or(|rows| {
            rows.iter().enumerate().all(|(y, row)| {
                row.as_array().is_some_and(|row| {
                    row.iter()
                        .enumerate()
                        .all(|(x, n)| n.as_f64() == Some(f64::from(u8::from(x == y))))
                })
            })
        })
    };
    (now == was || now.iter().all(still) && was.iter().all(still)).then_some(step)
}

/// The engine writes a design as plain text under this ending.
const PLAIN: &str = "plain.json";

/// What the engine is given: the design as it was read here. The engine also runs lists of commands, and a text that is
/// a design to Trunk must not be one of those to the engine.
fn checked(model: &Value) -> Vec<u8> {
    let mut model = model.clone();
    if let Some(model) = model.as_object_mut() {
        for other in ["commands", "steps", "script"] {
            model.shift_remove(other);
        }
    }
    model.to_string().into_bytes()
}

const STEP: [json::Key; 3] = [
    json::Key::Name("features"),
    json::Key::At(0),
    json::Key::Name("step"),
];

/// Whether this type of file needs the 3D engine for this design.
pub fn converts(cad: &Cad, chosen: &str) -> bool {
    let Some(text) = cad.model.as_ref().filter(|_| chosen != "sc") else {
        return false;
    };
    chosen != "step" || parse(text).is_none_or(|model| imported(&model).is_none())
}

pub fn write(
    stem: &str,
    cad: &Cad,
    chosen: &str,
    engine: &Engine,
    names: &mut Names,
    notes: &mut Vec<String>,
) -> Option<Made> {
    let text = cad.model.as_ref()?;
    let mut named = |ending: &str| names.claim(&format!("{stem}.{ending}"));
    let made = |name: String, bytes: Vec<u8>, back: Back, place: Place| {
        Some(Made {
            name,
            bytes: Some(bytes),
            back,
            place,
        })
    };
    let steps = |name| made(name, text.clone().into_bytes(), Back::Exact, Place::Model);
    let name = named(chosen)?;
    if chosen == "sc" {
        return steps(name);
    }
    let model = parse(text);
    if let (Some(step), "step") = (model.as_ref().and_then(imported), chosen) {
        return made(name, step.into(), Back::Exact, Place::Model);
    }
    let bytes = match &model {
        Some(model) => engine.convert("sc", &checked(model), &name),
        None => Err("cannot be made, because the design is damaged".into()),
    };
    match bytes {
        Ok(bytes) if chosen == "step" => made(name, bytes, Back::Replaces, Place::Shape),
        Ok(bytes) => made(name, bytes, Back::Copy, Place::Copy),
        Err(why) => {
            notes.push(format!(
                "{stem}.{chosen} {why}. {stem}.sc is the 3D model with its editable steps."
            ));
            steps(named("sc")?)
        }
    }
}

/// The text of an edited STEP file.
fn step(edit: &Edit) -> Result<String, Problem> {
    let now = edit.now.ok_or_else(|| edit.gone())?;
    // Older programs write names in the letters of their own country.
    let now = String::from_utf8_lossy(now);
    if now.trim_start().starts_with("ISO-10303-21;")
        && now.trim_end().ends_with("END-ISO-10303-21;")
    {
        Ok(now.into_owned())
    } else {
        Err(edit.problem("is not a complete STEP file"))
    }
}

pub fn back(
    cad: &mut Cad,
    master: &mut Vec<u8>,
    edit: &Edit,
    engine: &Engine,
) -> Result<(), Problem> {
    let was = cad.model.clone().unwrap_or_default();
    if edit.name.ends_with(".step") {
        let now = step(edit)?;
        let step = json::string(was.as_bytes(), &STEP).unwrap_or_default();
        let now = text_back(&step, &now);
        if same_data(&step, &now) {
            return Ok(());
        }
        let mut text = was.into_bytes();
        json::put(&mut text, &STEP, &json::quoted(&now));
        return cad.put(master, Kind::Model, &text, edit);
    }
    let now = edit.now.ok_or_else(|| edit.gone())?;
    let text = unpacked(now, engine).map_err(|why| edit.problem(&why))?;
    keep(cad, master, &was, text.into_bytes(), edit)
}

/// Puts another SolidCraft design in the place of the one before, unless it is the same.
fn keep(
    cad: &mut Cad,
    master: &mut Vec<u8>,
    was: &str,
    mut text: Vec<u8>,
    edit: &Edit,
) -> Result<(), Problem> {
    // SolidCraft names a design after its file.
    let name = ["name".into()];
    if let Some(before) = json::string(was.as_bytes(), &name) {
        json::put(&mut text, &name, &json::quoted(&before));
    }
    if serde_json::from_slice::<Value>(&text).ok() == serde_json::from_str(was).ok() {
        Ok(())
    } else {
        cad.put(master, Kind::Model, &text, edit)
    }
}

/// An edited STEP file has a shape and no steps. It takes the place of the model when the shape is another one.
pub fn back_shape(
    cad: &mut Cad,
    master: &mut Vec<u8>,
    edit: &Edit,
    engine: &Engine,
    loses: &mut Vec<String>,
    notes: &mut Vec<String>,
) -> Result<(), Problem> {
    let now = step(edit)?;
    let before = cad.model.clone().unwrap_or_default();
    let model = parse(&before);
    let was = match (edit.was, &model) {
        (Some(was), _) => was.to_vec(),
        (None, Some(model)) => engine
            .convert("sc", &checked(model), edit.name)
            .map_err(|why| edit.problem(&why))?,
        (None, None) => vec![],
    };
    let was = String::from_utf8_lossy(&was);
    if same_data(&was, &now) {
        return Ok(());
    }
    let design = engine
        .convert("step", now.as_bytes(), PLAIN)
        .map_err(|why| edit.problem(&why))?;
    let same = || {
        let before = engine.convert("step", was.as_bytes(), PLAIN).ok()?;
        let (was, now) = (
            bodies(&was, &before, engine)?,
            bodies(&now, &design, engine)?,
        );
        Some(same_bodies(&was, now))
    };
    if same_corners(&was, &now) && same().unwrap_or(false) {
        notes.push(format!("{} has the shape it had, so the 3D model keeps its editable steps. Other changes in that file, such as names and colours, are not taken over.", edit.name));
        return Ok(());
    }
    let steps = model.map_or(0, |model| model["features"].as_array().map_or(0, Vec::len));
    loses.push(format!(
        "{} takes the place of the 3D model. Its {steps} editable step{} stay{} in the version before.",
        edit.name,
        if steps == 1 { "" } else { "s" },
        if steps == 1 { "s" } else { "" }
    ));
    keep(cad, master, &before, design, edit)
}

/// Whether two STEP files say the same, however they are laid out and whenever they were saved.
fn same_data(a: &str, b: &str) -> bool {
    a == b || data(a) == data(b)
}
fn data(step: &str) -> String {
    let (mut all, mut statement, mut quoted) = (String::new(), String::new(), false);
    for letter in step.chars() {
        quoted ^= letter == '\'';
        if quoted || !letter.is_whitespace() {
            statement.push(letter);
        }
        if letter == ';' && !quoted {
            // The name of the file, its author, its program and the time.
            if !statement.starts_with("FILE_NAME(") {
                all.push_str(&statement);
            }
            statement.clear();
        }
    }
    all + &statement
}

/// A body of a STEP file: its volume and area, and its place in the whole as a matrix of four columns.
struct Body([f64; 2], [[f64; 4]; 4]);

/// `design` is the same file as the engine imports it. `None` when its bodies cannot be told from each other.
fn bodies(step: &str, design: &[u8], engine: &Engine) -> Option<Vec<Body>> {
    let measured = engine.measure("step", step.as_bytes()).ok()?;
    let measured = measured["bodies"].as_array()?;
    let design: Value = serde_json::from_slice(design).ok()?;
    let mut places = vec![None; measured.len()];
    const HERE: [[f64; 4]; 4] = [
        [1., 0., 0., 0.],
        [0., 1., 0., 0.],
        [0., 0., 1., 0.],
        [0., 0., 0., 1.],
    ];
    let mut left = vec![(&design["features"][0]["components"], HERE)];
    while let Some((parts, whole)) = left.pop() {
        for part in parts.as_array().into_iter().flatten() {
            let mut place = [[0.; 4]; 4];
            for (at, column) in place.iter_mut().enumerate() {
                for (row, number) in column.iter_mut().enumerate() {
                    let own = &part["transform"][at];
                    *number = (0..4)
                        .map(|k| Some(whole[k][row] * own[k].as_f64()?))
                        .sum::<Option<f64>>()?;
                }
            }
            for body in part["bodies"].as_array().into_iter().flatten() {
                *places.get_mut(body.as_u64()? as usize)? = Some(place);
            }
            left.push((&part["children"], place));
        }
    }
    let size = |body: &Value| Some([body["volume_mm3"].as_f64()?, body["area_mm2"].as_f64()?]);
    let bodies = measured.iter().zip(places);
    bodies
        .map(|(body, place)| Some(Body(size(body)?, place?)))
        .collect()
}

/// Whether every body measures the same and is where it was. Programs write a shape in their own ways, so the last digits
/// do not count.
fn same_bodies(was: &[Body], mut now: Vec<Body>) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-6 * a.abs().max(b.abs()) + 1e-6;
    let same = |a: &Body, b: &Body| {
        a.0.iter().zip(&b.0).all(|(a, b)| near(*a, *b))
            && a.1
                .iter()
                .flatten()
                .zip(b.1.iter().flatten())
                .all(|(a, b)| near(*a, *b))
    };
    was.len() == now.len()
        && was.iter().all(|body| {
            let at = now.iter().position(|other| same(body, other));
            at.map(|at| now.swap_remove(at)).is_some()
        })
}

/// Whether two STEP files have the same corners. Holes that were moved, however evenly, change them.
fn same_corners(a: &str, b: &str) -> bool {
    // A corner on the edge of a rounding step falls to one side here and to the other there, but not in both grids.
    [0.0, 0.5].into_iter().any(|shift| {
        let corners = corners(a, shift);
        !corners.is_empty() && corners == self::corners(b, shift)
    })
}
fn corners(step: &str, shift: f64) -> Vec<[i64; 3]> {
    let (mut points, mut found) = (std::collections::HashMap::new(), Vec::new());
    for statement in step.split(';') {
        let Some((id, rest)) = statement.trim().split_once('=') else {
            continue;
        };
        let rest = rest.trim();
        if let Some(rest) = rest.strip_prefix("CARTESIAN_POINT") {
            let Some((_, numbers)) = rest.trim_start_matches([' ', '(']).split_once('(') else {
                continue;
            };
            let numbers = numbers.split(')').next().unwrap_or_default().split(',');
            let place: Vec<i64> = numbers
                .filter_map(|n| n.trim().parse::<f64>().ok())
                .map(|n| (n * 1e4 + shift).round() as i64)
                .collect();
            if let [x, y, z] = place[..] {
                points.insert(id.trim(), [x, y, z]);
            }
        } else if let Some(rest) = rest.strip_prefix("VERTEX_POINT") {
            if let Some(at) = rest.rfind('#') {
                found.push(rest[at..].trim_end_matches([')', ' ']));
            }
        }
    }
    let mut corners: Vec<_> = found
        .iter()
        .filter_map(|id| points.get(id).copied())
        .collect();
    corners.sort_unstable();
    corners
}

/// SolidCraft saves a design as a ZIP archive with its document and a cache, and opens the plain document as well.
fn unpacked(bytes: &[u8], engine: &Engine) -> Result<String, String> {
    let broken = || "is not a complete SolidCraft design".to_string();
    let text = if bytes.starts_with(b"PK\x03\x04") {
        archived(bytes, engine)?
    } else {
        String::from_utf8(bytes.to_vec()).map_err(|_| broken())?
    };
    parse(&text).map(|_| text).ok_or_else(broken)
}

const DOCUMENT: &str = "document.json";
/// What the website opens at most, with room for a STEP file inside.
const LARGEST: u64 = 32 * 1024 * 1024;

fn archived(bytes: &[u8], engine: &Engine) -> Result<String, String> {
    let broken = || "is not a complete SolidCraft design".to_string();
    let mut archive = Cursor::new(bytes);
    let entries = zip::entries(&mut archive).ok_or_else(broken)?;
    let mut read = |name: &str| {
        let entry = entries.iter().find(|entry| entry.name == name)?;
        String::from_utf8(entry.read(&mut archive, LARGEST)?).ok()
    };
    let text = read(DOCUMENT).ok_or_else(broken)?;
    // Imported parts lie beside the document, and the document only names them. A design on the website has them inside.
    if !text.contains("_blob\"") {
        return Ok(text);
    }
    let mut document: Value = serde_json::from_str(&text).map_err(|_| broken())?;
    if put_in(&mut document, &mut read) {
        return Ok(document.to_string());
    }
    // Images and scans have a form of their own that only the engine knows.
    let plain = engine.convert("sc", bytes, PLAIN).map_err(|why| if why == MISSING { "holds images or scans, and reading those needs the 3D engine, which is not on this computer yet".into() } else { why })?;
    String::from_utf8(plain).map_err(|_| broken())
}

/// Puts STEP files where the document names them. `false` when it names anything else.
fn put_in(value: &mut Value, read: &mut dyn FnMut(&str) -> Option<String>) -> bool {
    match value {
        Value::Array(all) => all.iter_mut().all(|value| put_in(value, read)),
        Value::Object(all) => {
            if let Some(name) = all.shift_remove("step_blob") {
                let Some(text) = name.as_str().and_then(&mut *read) else {
                    return false;
                };
                all.insert("step".into(), text.into());
            }
            !all.keys().any(|key| key.ends_with("_blob"))
                && all.values_mut().all(|value| put_in(value, read))
        }
        _ => true,
    }
}
