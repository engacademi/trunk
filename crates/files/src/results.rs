//! Results as tables for spreadsheets, MATLAB and Python, and digital traces as VCD.
//!
//! These files are copies for looking at and working on. Nothing comes back from them.
use crate::{
    names::{Form, Names},
    Back, Made, Place,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use flate2::read::GzDecoder;
use serde::Deserialize;
use serde_json::{Map, Value};
use std::{collections::HashMap, fmt::Write as _, io::Read};

/// All tables of one design together. A recording repeats every signal in every row, so a small one could fill a disk.
const LARGEST: usize = 64 * 1024 * 1024;
/// The solved numbers of a study, unpacked.
const SOLVED: u64 = 192 * 1024 * 1024;

/// The files of a result, or why it has none, in words that follow its name.
pub fn write(
    stem: &str,
    form: Form,
    master: &[u8],
    chosen: &str,
    names: &mut Names,
    notes: &mut Vec<String>,
) -> Result<Vec<Made>, String> {
    let mut one = |ending: &str, bytes| {
        let name = names.claim(&format!("{stem}.{ending}"));
        let name = name.ok_or("has a name that no file could have")?;
        Ok(vec![copy(name, bytes)])
    };
    let mut sheets = match form {
        Form::Waveform => {
            let recording: Recording = read(master)?;
            known(&recording.format, "engacademi.waveform.v1")?;
            let trace = recording.capture.result.vcd;
            let table = match chosen {
                "vcd" => None,
                _ => signals(&trace)
                    .map_err(|why| {
                        notes.push(format!("{stem} {why}, so it is written as {stem}.vcd."));
                    })
                    .ok(),
            };
            match table {
                Some(table) => vec![table],
                None => return one("vcd", trace.into_bytes()),
            }
        }
        Form::Figure => figure(master)?,
        Form::Materials => materials(master)?,
        _ => study(master, notes)?,
    };
    if sheets.iter().map(|sheet| sheet.text.len()).sum::<usize>() > LARGEST {
        return Err(TOO_LARGE.into());
    }
    if sheets.len() == 1 {
        return one("csv", sheets.remove(0).bytes());
    }
    let files = sheets.into_iter().map(|sheet| {
        let parts = [&sheet.of, &sheet.name];
        let parts = parts.into_iter().filter(|part| !part.trim().is_empty());
        let wish: Vec<_> = parts.map(|part| part.replace('/', "-")).collect();
        let name = names.claim(&format!("{stem}/{}.csv", wish.join("/")));
        // Several files without a usable name are numbered.
        let name = name.or_else(|| names.claim(&format!("{stem}/Table.csv")));
        copy(name.unwrap_or_default(), sheet.bytes())
    });
    Ok(files.collect())
}
const TOO_LARGE: &str = "gives tables of more than 64 MB";

fn read<'a, T: Deserialize<'a>>(master: &'a [u8]) -> Result<T, String> {
    serde_json::from_slice(master).map_err(|_| UNKNOWN.into())
}
fn known(format: &str, name: &str) -> Result<(), String> {
    (format == name).then_some(()).ok_or(UNKNOWN.into())
}
const UNKNOWN: &str = "is not a result that Trunk can read";

fn copy(name: String, bytes: Vec<u8>) -> Made {
    Made {
        name,
        bytes: Some(bytes),
        back: Back::Copy,
        place: Place::Copy,
    }
}

/// One table as text, written as RFC 4180 and spreadsheets have it.
struct Sheet {
    /// The result it belongs to, when there are several.
    of: String,
    name: String,
    text: String,
}

impl Sheet {
    fn new<'a>(name: &str, head: impl IntoIterator<Item = &'a str>) -> Self {
        let mut sheet = Sheet {
            of: String::new(),
            name: name.into(),
            text: String::new(),
        };
        head.into_iter().for_each(|title| sheet.say(title));
        sheet.end();
        sheet
    }
    /// A cell with words.
    fn say(&mut self, words: &str) {
        // Spreadsheets run a text that starts like a formula, and these texts may come from anyone.
        let formula = words.trim_start().starts_with(['=', '+', '-', '@']);
        let guard = if formula { "'" } else { "" };
        if formula || words.trim() != words || words.contains([',', ';', '"', '\t', '\r', '\n']) {
            let words = words.replace('"', "\"\"");
            let _ = write!(self.text, "\"{guard}{words}\",");
        } else {
            let _ = write!(self.text, "{words},");
        }
    }
    fn count(&mut self, number: f64) {
        let number = if number.is_finite() {
            number.to_string()
        } else {
            String::new()
        };
        let _ = write!(self.text, "{number},");
    }
    fn cell(&mut self, cell: &Cell) {
        match cell {
            Cell::Number(number) => self.count(*number),
            Cell::Words(words) => self.say(words),
            Cell::Nothing(()) => self.say(""),
        }
    }
    fn end(&mut self) {
        if self.text.ends_with(',') {
            self.text.pop();
        }
        self.text.push_str("\r\n");
    }
    fn bytes(self) -> Vec<u8> {
        // The mark tells spreadsheets that ° and µ are not two other letters each.
        let mark = if self.text.is_ascii() { "" } else { "\u{feff}" };
        [mark, &self.text].concat().into_bytes()
    }
}

/// What there is to say about a result as a whole, one line each.
struct Summary(Sheet);
impl Summary {
    fn new() -> Self {
        Summary(Sheet::new("Summary", ["Name", "Value", "Unit"]))
    }
    fn words(&mut self, name: &str, words: &str) {
        if !words.is_empty() {
            self.0.say(name);
            self.0.say(words);
            self.0.say("");
            self.0.end();
        }
    }
    fn number(&mut self, name: &str, number: Option<f64>, unit: &str) {
        if let Some(number) = number {
            self.0.say(name);
            self.0.count(number);
            self.0.say(unit);
            self.0.end();
        }
    }
}

// ---- digital recordings

#[derive(Deserialize)]
struct Recording {
    format: String,
    capture: Capture,
}
#[derive(Deserialize)]
struct Capture {
    result: Captured,
}
#[derive(Deserialize)]
struct Captured {
    vcd: String,
}

/// A row for every moment at which something changed, with all signals in it.
fn signals(trace: &str) -> Result<Sheet, String> {
    let damaged = || "holds a recording that Trunk cannot read".to_string();
    let mut words = trace.split_ascii_whitespace();
    let (mut scale, mut scopes) = (None, Vec::new());
    // The signals by the code that the changes name, and the column of each one.
    let (mut codes, mut columns) = (HashMap::<&str, usize>::new(), Vec::new());
    let (mut wide, mut titles) = (Vec::new(), Vec::new());
    loop {
        let word = words.next().ok_or_else(damaged)?;
        let told: Vec<&str> = words.by_ref().take_while(|&word| word != "$end").collect();
        match (word, &told[..]) {
            ("$timescale", told) => {
                let told = told.concat();
                let at = told
                    .find(|c: char| !c.is_ascii_digit())
                    .ok_or_else(damaged)?;
                let unit = ["s", "ms", "us", "ns", "ps", "fs"]
                    .into_iter()
                    .find(|&unit| unit == &told[at..]);
                let each: u128 = told[..at].parse().map_err(|_| damaged())?;
                scale = Some((each, unit.ok_or_else(damaged)?));
            }
            ("$scope", [_, name, ..]) => scopes.push(*name),
            ("$upscope", _) => drop(scopes.pop()),
            ("$var", [kind, width, code, name @ ..]) => {
                let next = codes.len();
                columns.push(*codes.entry(code).or_insert(next));
                if codes.len() > next {
                    let width = width.parse::<usize>().map_err(|_| damaged())?;
                    wide.push((width, *kind == "integer"));
                }
                let name = name.concat();
                titles.push([&scopes[..], &[&name]].concat().join("."));
            }
            ("$enddefinitions", _) => break,
            (word, _) if word.starts_with('$') => {}
            _ => return Err(damaged()),
        }
    }
    let (each, unit) = scale.ok_or_else(damaged)?;
    let time = format!("Time ({unit})");
    let head = [time.as_str()]
        .into_iter()
        .chain(titles.iter().map(String::as_str));
    let mut sheet = Sheet::new("Signals", head);
    let mut now = vec![String::new(); codes.len()];
    let (mut at, mut changed) = (0_u128, false);
    let mut row = |now: &[String], at: u128| {
        let _ = write!(sheet.text, "{at},");
        columns.iter().for_each(|&column| {
            let _ = write!(sheet.text, "{},", now[column]);
        });
        sheet.end();
        if sheet.text.len() > LARGEST {
            return Err("would be a table of more than 64 MB".to_string());
        }
        Ok(())
    };
    while let Some(word) = words.next() {
        let mut change = |code: &str, value: String| {
            if let Some(&column) = codes.get(code) {
                changed |= now[column] != value;
                now[column] = value;
            }
        };
        match word.as_bytes()[0] {
            b'#' => {
                let next = word[1..].parse::<u64>().map_err(|_| damaged())?;
                let next = u128::from(next).saturating_mul(each);
                if next < at {
                    return Err(damaged());
                }
                if changed && next > at {
                    row(&now, at)?;
                    changed = false;
                }
                at = next;
            }
            b'0' | b'1' | b'x' | b'X' | b'z' | b'Z' => {
                change(&word[1..], word[..1].to_ascii_lowercase())
            }
            b'b' | b'B' => {
                let code = words.next().ok_or_else(damaged)?;
                let form = codes.get(code).map(|&column| wide[column]);
                let (width, signed) = form.unwrap_or_default();
                let value = bits(&word[1..], width, signed);
                change(code, value.ok_or_else(damaged)?);
            }
            b'r' | b'R' => {
                let code = words.next().ok_or_else(damaged)?;
                let number: f64 = word[1..].parse().map_err(|_| damaged())?;
                change(code, number.to_string());
            }
            b's' | b'S' => drop(words.next()),
            b'$' if word == "$comment" => drop(words.by_ref().find(|&word| word == "$end")),
            b'$' => {}
            _ => return Err(damaged()),
        }
    }
    if changed {
        row(&now, at)?;
    }
    Ok(sheet)
}

/// A value of several bits. Numbers of up to 48 bits are exact in every spreadsheet, and larger ones are hexadecimal.
fn bits(value: &str, width: usize, signed: bool) -> Option<String> {
    let value = value.to_ascii_lowercase();
    let only = |letters: &str| value.chars().all(|bit| letters.contains(bit));
    if !only("01") {
        return match value.as_str() {
            _ if only("x") => Some("x".into()),
            _ if only("z") => Some("z".into()),
            bits => only("01xz").then(|| format!("b{bits}")),
        };
    }
    if signed && width <= 48 && value.len() == width && value.starts_with('1') {
        let number = i64::from_str_radix(&value, 2).ok()?;
        return Some((number - (1 << width)).to_string());
    }
    let value = value.trim_start_matches('0');
    if width <= 48 && value.len() <= 48 {
        return Some(u64::from_str_radix(value, 2).unwrap_or(0).to_string());
    }
    let mut digits = String::from("0x");
    let first = value.len() % 4;
    for nibble in [&value[..first]].into_iter().chain(
        value.as_bytes()[first..]
            .chunks(4)
            .map(|four| std::str::from_utf8(four).unwrap_or_default()),
    ) {
        if let Ok(digit) = u8::from_str_radix(nibble, 2) {
            let _ = write!(digits, "{digit:X}");
        }
    }
    if digits.len() == 2 {
        digits.push('0');
    }
    Some(digits)
}

// ---- finished results, as project pages and studies keep them

#[derive(Deserialize)]
struct Figure {
    format: String,
    results: Vec<View>,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct View {
    title: String,
    engine: String,
    answer: String,
    made: String,
    about: Vec<Line>,
    checks: Vec<Line>,
    facts: Vec<Fact>,
    metrics: Map<String, Value>,
    notes: Vec<String>,
    stale: bool,
    series: Vec<Series>,
    tables: Vec<Grid>,
    field: Option<Field>,
}
#[derive(Deserialize)]
struct Line {
    label: String,
    text: String,
}
#[derive(Deserialize)]
struct Fact {
    label: String,
    value: f64,
    unit: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Series {
    name: String,
    x_label: String,
    y_label: String,
    x: Vec<f64>,
    y: Vec<f64>,
}
#[derive(Deserialize)]
struct Grid {
    name: String,
    head: Vec<String>,
    rows: Vec<Vec<Cell>>,
}
#[derive(Deserialize)]
#[serde(untagged)]
enum Cell {
    Number(f64),
    Words(String),
    Nothing(()),
}
/// A quantity over a surface.
#[derive(Deserialize)]
struct Field {
    label: String,
    nodes: Vec<[f64; 3]>,
    values: Vec<f64>,
}

fn figure(master: &[u8]) -> Result<Vec<Sheet>, String> {
    let figure: Figure = read(master)?;
    known(&figure.format, "ea.showcase-figure.v1")?;
    Ok(together(figure.results.into_iter().map(view).collect()))
}

/// The tables of several results, each in a folder of its own.
fn together(mut results: Vec<(String, Vec<Sheet>)>) -> Vec<Sheet> {
    if results.len() > 1 {
        for (title, sheets) in &mut results {
            sheets
                .iter_mut()
                .for_each(|sheet| sheet.of.clone_from(title));
        }
    }
    results.into_iter().flat_map(|(_, sheets)| sheets).collect()
}

fn view(view: View) -> (String, Vec<Sheet>) {
    let mut summary = Summary::new();
    summary.words("Title", &view.title);
    summary.words("Answer", &view.answer);
    for line in view.checks.iter().chain(&view.about) {
        summary.words(&line.label, &line.text);
    }
    for fact in &view.facts {
        summary.number(&fact.label, Some(fact.value), &fact.unit);
    }
    for (name, number) in &view.metrics {
        summary.number(name, number.as_f64(), "");
    }
    summary.words("Engine", &view.engine);
    summary.words("Made", &view.made);
    if view.stale {
        summary.words("Note", CHANGED);
    }
    view.notes
        .iter()
        .for_each(|note| summary.words("Note", note));

    let mut sheets = vec![summary.0];
    // Graphs over the same points stand side by side.
    let mut groups: Vec<Vec<&Series>> = Vec::new();
    for series in &view.series {
        let same = |group: &&mut Vec<&Series>| {
            group[0].x_label == series.x_label && group[0].x == series.x
        };
        match groups.iter_mut().find(same) {
            Some(group) => group.push(series),
            None => groups.push(vec![series]),
        }
    }
    for group in &groups {
        let name = if groups.len() == 1 {
            "Graphs"
        } else {
            &group[0].name
        };
        let titles: Vec<_> = group.iter().map(|series| series.title()).collect();
        let head = [group[0].x_label.as_str()].into_iter();
        let mut sheet = Sheet::new(name, head.chain(titles.iter().map(String::as_str)));
        for (at, &x) in group[0].x.iter().enumerate() {
            sheet.count(x);
            for series in group {
                sheet.count(series.y.get(at).copied().unwrap_or(f64::NAN));
            }
            sheet.end();
        }
        sheets.push(sheet);
    }
    for table in view.tables.iter().filter(|table| !table.head.is_empty()) {
        let mut sheet = Sheet::new(&table.name, table.head.iter().map(String::as_str));
        for row in &table.rows {
            for at in 0..table.head.len() {
                sheet.cell(row.get(at).unwrap_or(&Cell::Nothing(())));
            }
            sheet.end();
        }
        sheets.push(sheet);
    }
    if let Some(field) = &view.field {
        let mut sheet = Sheet::new(&field.label, ["X", "Y", "Z", &field.label]);
        for (place, &value) in field.nodes.iter().zip(&field.values) {
            place.iter().chain([&value]).for_each(|&n| sheet.count(n));
            sheet.end();
        }
        sheets.push(sheet);
    }
    (view.title, sheets)
}
const CHANGED: &str = "The design was changed after this result was made.";

impl Series {
    /// "Hinge 1: speed (°/s)", from the name of the graph and the unit on its axis.
    fn title(&self) -> String {
        let unit = self
            .y_label
            .rfind('(')
            .filter(|_| self.y_label.ends_with(')'));
        match unit {
            Some(at) => format!("{} {}", self.name, &self.y_label[at..]),
            None if self.y_label == self.name || self.y_label.is_empty() => self.name.clone(),
            None => format!("{}, {}", self.name, self.y_label),
        }
    }
}

// ---- material selections

#[derive(Deserialize)]
struct Selections {
    format: String,
    catalog: String,
    items: Map<String, Value>,
}
/// A file saved from the website says which branch the selections came from.
#[derive(Deserialize)]
struct Saved {
    document: Selections,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Item {
    name: String,
    kind: String,
    quantity: f64,
    function: String,
    family: String,
    low_k: f64,
    high_k: f64,
    limits: Vec<Limit>,
    objectives: Vec<Objective>,
    assignment: Option<Assignment>,
    #[serde(default)]
    custom_materials: Vec<Grade>,
}
#[derive(Deserialize)]
struct Limit {
    #[serde(default = "yes")]
    enabled: bool,
    #[serde(default)]
    label: String,
    axis: String,
    direction: String,
    value: f64,
    unit: String,
}
#[derive(Deserialize)]
struct Objective {
    axis: String,
    direction: String,
    weight: f64,
}
#[derive(Deserialize)]
struct Assignment {
    #[serde(default)]
    status: String,
    grade: String,
    condition: String,
    rationale: String,
    tests: String,
}
#[derive(Deserialize)]
struct Grade {
    id: String,
    name: String,
}
fn yes() -> bool {
    true
}

fn materials(master: &[u8]) -> Result<Vec<Sheet>, String> {
    let file = match read::<Saved>(master) {
        Ok(saved) => saved.document,
        Err(_) => read::<Selections>(master)?,
    };
    known(&file.format, "engacademi.eamat")?;
    let mut sheet = Sheet::new(
        "Materials",
        [
            "Item",
            "Kind",
            "Quantity",
            "Function",
            "Family",
            "Lowest temperature (K)",
            "Highest temperature (K)",
            "Limits",
            "Goals",
            "Material",
            "Status",
            "Condition",
            "Reason",
            "Tests",
            "Catalog",
        ],
    );
    for item in file.items.into_values() {
        let item: Item = serde_json::from_value(item).map_err(|_| UNKNOWN)?;
        let limits = item
            .limits
            .iter()
            .filter(|limit| limit.enabled)
            .map(|limit| {
                let name = if limit.label.is_empty() {
                    &limit.axis
                } else {
                    &limit.label
                };
                let side = if limit.direction == "min" {
                    "at least"
                } else {
                    "at most"
                };
                format!("{name} {side} {} {}", limit.value, limit.unit)
                    .trim()
                    .to_string()
            });
        let goals = item.objectives.iter().map(|goal| {
            let side = if goal.direction == "min" {
                "low"
            } else {
                "high"
            };
            format!("{side} {}, weight {}", goal.axis, goal.weight)
        });
        sheet.say(&item.name);
        sheet.say(&item.kind);
        sheet.count(item.quantity);
        sheet.say(&item.function);
        sheet.say(&item.family);
        sheet.count(item.low_k);
        sheet.count(item.high_k);
        sheet.say(&limits.collect::<Vec<_>>().join("; "));
        sheet.say(&goals.collect::<Vec<_>>().join("; "));
        let own = |id: &str| item.custom_materials.iter().find(|grade| grade.id == id);
        match &item.assignment {
            Some(choice) => {
                sheet.say(own(&choice.grade).map_or(&choice.grade, |grade| &grade.name));
                for words in [
                    &choice.status,
                    &choice.condition,
                    &choice.rationale,
                    &choice.tests,
                ] {
                    sheet.say(words);
                }
            }
            None => (0..5).for_each(|_| sheet.say("")),
        }
        sheet.say(&file.catalog);
        sheet.end();
    }
    Ok(vec![sheet])
}

// ---- mechanical studies

#[derive(Deserialize)]
struct Study {
    content: Content,
}
#[derive(Deserialize)]
struct Content {
    format: String,
    records: Records,
}
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "PascalCase")]
struct Records {
    simulation: Simulation,
    animation: Animation,
    manufacture: Manufacture,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Simulation {
    part: Option<Part>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Animation {
    played: Option<Kept>,
}
#[derive(Default, Deserialize)]
#[serde(default)]
struct Manufacture {
    checked: Option<Kept>,
    printed: Option<Kept>,
}
/// The last run of a study, with the result a project page would show.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Kept {
    at: String,
    #[serde(default)]
    out_of_date: bool,
    figure: Option<KeptFigure>,
}
#[derive(Deserialize)]
struct KeptFigure {
    view: View,
}
#[derive(Deserialize)]
struct Part {
    design: String,
    solved: Option<Solved>,
}
#[derive(Deserialize)]
struct Solved {
    at: String,
    #[serde(default)]
    eaf: Option<String>,
    #[serde(default)]
    file: Option<Beside>,
    names: Called,
    #[serde(default)]
    levels: Vec<Level>,
    #[serde(default)]
    notes: Vec<String>,
    #[serde(default)]
    stale: bool,
}
#[derive(Deserialize)]
struct Beside {
    name: String,
}
/// What the person called the bodies and the load cases.
#[derive(Deserialize)]
struct Called {
    bodies: HashMap<String, String>,
    items: HashMap<String, String>,
}
/// One run of a study that was solved with smaller and smaller elements.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Level {
    #[serde(rename = "sizeMM")]
    size: f64,
    nodes: f64,
    max_stress_pa: f64,
    #[serde(rename = "maxMoveMM")]
    max_move: f64,
    safety: Option<f64>,
}

fn study(master: &[u8], notes: &mut Vec<String>) -> Result<Vec<Sheet>, String> {
    let study: Study = read(master)?;
    known(&study.content.format, "engacademi.mechanical.studies.v1")?;
    let Records {
        simulation,
        animation,
        manufacture,
    } = study.content.records;
    let mut results = Vec::new();
    let mut without = None;
    if let Some(Part {
        design,
        solved: Some(run),
    }) = simulation.part
    {
        match (&run.eaf, &run.file) {
            (Some(packed), _) => results.push((
                format!("Simulation of {design}"),
                solved(&design, packed, &run)?,
            )),
            (None, Some(file)) => {
                without = Some(format!(
                    "keeps its solved numbers in {}, which only the website reads",
                    file.name
                ))
            }
            (None, None) => {}
        }
    }
    for kept in [animation.played, manufacture.checked, manufacture.printed]
        .into_iter()
        .flatten()
    {
        if let Some(figure) = kept.figure {
            results.push(view(View {
                made: kept.at,
                stale: kept.out_of_date,
                ..figure.view
            }));
        }
    }
    match (results.is_empty(), without) {
        (true, None) => {
            Err("has no results yet. Run it in Mechanical and save it again to get tables".into())
        }
        (true, Some(why)) => Err(why),
        (false, without) => {
            notes.extend(without.map(|why| format!("The simulation in this study {why}.")));
            Ok(together(results))
        }
    }
}

/// Where an array lies behind the header of a solved result.
#[derive(Deserialize)]
struct Array {
    r#type: String,
    components: usize,
    offset: usize,
    count: usize,
}
#[derive(Deserialize)]
struct Header {
    engine: Solver,
    bodies: Vec<Named>,
    #[serde(default)]
    cases: Vec<Case>,
    #[serde(default)]
    modes: Vec<Mode>,
    arrays: HashMap<String, Array>,
}
#[derive(Deserialize)]
struct Solver {
    solver: Option<String>,
}
#[derive(Deserialize)]
struct Named {
    id: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Case {
    id: String,
    max_von_mises_pa: f64,
    #[serde(rename = "maxDisplacementMM")]
    max_displacement: f64,
    #[serde(default)]
    safety_factor: Option<f64>,
    #[serde(default)]
    min_k: Option<f64>,
    #[serde(default)]
    max_k: Option<f64>,
}
#[derive(Deserialize)]
struct Mode {
    hz: Option<f64>,
    factor: Option<f64>,
}
/// Numbers of one kind, a few for each node or element.
struct Numbers<'a> {
    bytes: &'a [u8],
    size: usize,
    whole: bool,
    components: usize,
    count: usize,
}
impl Numbers<'_> {
    fn at(&self, row: usize, column: usize) -> f64 {
        let at = (row * self.components + column) * self.size;
        let bytes = &self.bytes[at..at + self.size];
        match *bytes {
            [a, b, c, d] if !self.whole => f32::from_le_bytes([a, b, c, d]).into(),
            [a, b, c, d] => u32::from_le_bytes([a, b, c, d]).into(),
            [a, b] => u16::from_le_bytes([a, b]).into(),
            [a, ..] => a.into(),
            [] => 0.0,
        }
    }
}

/// The solved numbers of a part: every node of every load case and shape, as the website's own table has them.
fn solved(design: &str, packed: &str, run: &Solved) -> Result<Vec<Sheet>, String> {
    let damaged = || "holds solved numbers that Trunk cannot read".to_string();
    let packed = STANDARD.decode(packed).map_err(|_| damaged())?;
    let mut bytes = Vec::new();
    if packed.starts_with(&[0x1f, 0x8b]) {
        let mut data = GzDecoder::new(&packed[..]).take(SOLVED + 1);
        data.read_to_end(&mut bytes).map_err(|_| damaged())?;
    } else {
        bytes = packed;
    }
    if bytes.len() as u64 > SOLVED {
        return Err(TOO_LARGE.into());
    }
    let rest = bytes.strip_prefix(b"EAF1").ok_or_else(damaged)?;
    let (size, rest) = rest.split_first_chunk::<4>().ok_or_else(damaged)?;
    let size = u32::from_le_bytes(*size) as usize;
    let header: Header =
        serde_json::from_slice(rest.get(..size).ok_or_else(damaged)?).map_err(|_| damaged())?;
    let data = bytes
        .get((8 + size).next_multiple_of(8)..)
        .ok_or_else(damaged)?;
    let numbers = |name: &str, components: usize| -> Result<Option<Numbers>, String> {
        let Some(array) = header.arrays.get(name) else {
            return Ok(None);
        };
        let (size, whole) = match array.r#type.as_str() {
            "f32" => (4, false),
            "u32" => (4, true),
            "u16" => (2, true),
            "u8" => (1, true),
            _ => return Err(damaged()),
        };
        let length = array
            .count
            .checked_mul(array.components)
            .and_then(|n| n.checked_mul(size));
        let end = length
            .and_then(|length| length.checked_add(array.offset))
            .ok_or_else(damaged)?;
        if array.components == 0 || components != 0 && array.components != components {
            return Err(damaged());
        }
        let bytes = data.get(array.offset..end).ok_or_else(damaged)?;
        Ok(Some(Numbers {
            bytes,
            size,
            whole,
            components: array.components,
            count: array.count,
        }))
    };
    let nodes = numbers("nodes", 3)?.ok_or_else(damaged)?;
    let for_nodes = |name: String, components: usize| {
        let found = numbers(&name, components)?;
        if found
            .as_ref()
            .is_some_and(|found| found.count != nodes.count)
        {
            return Err(damaged());
        }
        Ok(found)
    };
    // A node belongs to the body of the elements around it.
    let mut body = vec![0_usize; nodes.count];
    if let (Some(elements), Some(of)) = (numbers("elements", 0)?, numbers("elementBody", 1)?) {
        for element in 0..elements.count.min(of.count) {
            for corner in 0..elements.components {
                if let Some(body) = body.get_mut(elements.at(element, corner) as usize) {
                    *body = of.at(element, 0) as usize;
                }
            }
        }
    }
    let called = |names: &HashMap<String, String>, id: &str| {
        names.get(id).cloned().unwrap_or_else(|| id.into())
    };
    let bodies: Vec<String> = header
        .bodies
        .iter()
        .map(|body| called(&run.names.bodies, &body.id))
        .collect();

    let mut summary = Summary::new();
    summary.words("Title", &format!("Simulation of {design}"));
    summary.words(
        "Solver",
        header.engine.solver.as_deref().unwrap_or_default(),
    );
    summary.words("Made", &run.at);
    if run.stale {
        summary.words("Note", CHANGED);
    }
    run.notes
        .iter()
        .for_each(|note| summary.words("Note", note));
    let mut sheets = Vec::new();
    let mut views = Vec::new();
    for case in &header.cases {
        let name = called(&run.names.items, &case.id);
        summary.number(
            &format!("{name}: highest stress"),
            Some(short(case.max_von_mises_pa / 1e6)),
            "MPa",
        );
        summary.number(
            &format!("{name}: largest movement"),
            Some(short(case.max_displacement)),
            "mm",
        );
        summary.number(
            &format!("{name}: safety factor"),
            case.safety_factor.map(short),
            "",
        );
        summary.number(
            &format!("{name}: lowest temperature"),
            case.min_k.map(celsius),
            "°C",
        );
        summary.number(
            &format!("{name}: highest temperature"),
            case.max_k.map(celsius),
            "°C",
        );
        views.push((name, case.id.clone()));
    }
    for (at, mode) in header.modes.iter().enumerate() {
        let name = format!("Shape {}", at + 1);
        summary.number(&format!("{name}: frequency"), mode.hz.map(short), "Hz");
        summary.number(&format!("{name}: load factor"), mode.factor.map(short), "");
        views.push((name, format!("mode{at}")));
    }
    sheets.push(summary.0);
    if run.levels.len() > 1 {
        let head = [
            "Element size (mm)",
            "Nodes",
            "Highest stress (MPa)",
            "Largest movement (mm)",
            "Safety factor",
        ];
        let mut sheet = Sheet::new("Smaller and smaller elements", head);
        for level in &run.levels {
            let row = [
                Some(level.size),
                Some(level.nodes),
                Some(level.max_stress_pa / 1e6),
                Some(level.max_move),
                level.safety,
            ];
            row.iter()
                .for_each(|number| sheet.count(short(number.unwrap_or(f64::NAN))));
            sheet.end();
        }
        sheets.push(sheet);
    }
    let mut written = 0;
    for (name, id) in views {
        let moves = for_nodes(format!("{id}.u"), 3)?;
        let stress = for_nodes(format!("{id}.stress"), 6)?;
        let heat = for_nodes(format!("{id}.t"), 1)?;
        let mut head = vec!["Node", "Body", "X (mm)", "Y (mm)", "Z (mm)"];
        if moves.is_some() {
            head.extend(["Move X (mm)", "Move Y (mm)", "Move Z (mm)"]);
        }
        if stress.is_some() {
            head.extend([
                "Stress XX (MPa)",
                "Stress YY (MPa)",
                "Stress ZZ (MPa)",
                "Shear XY (MPa)",
                "Shear YZ (MPa)",
                "Shear XZ (MPa)",
                "Von Mises (MPa)",
            ]);
        }
        if heat.is_some() {
            head.push("Temperature (°C)");
        }
        let mut sheet = Sheet::new(&name, head);
        for (node, &of) in body.iter().enumerate() {
            sheet.count((node + 1) as f64);
            sheet.say(bodies.get(of).map_or("", String::as_str));
            (0..3).for_each(|axis| sheet.count(short(nodes.at(node, axis))));
            if let Some(moves) = &moves {
                (0..3).for_each(|axis| sheet.count(short(moves.at(node, axis))));
            }
            if let Some(stress) = &stress {
                let s: [f64; 6] = std::array::from_fn(|k| stress.at(node, k) / 1e6);
                s.iter().for_each(|&part| sheet.count(short(part)));
                let apart = (s[0] - s[1]).powi(2) + (s[1] - s[2]).powi(2) + (s[2] - s[0]).powi(2);
                let shear = s[3].powi(2) + s[4].powi(2) + s[5].powi(2);
                sheet.count(short((apart / 2.0 + 3.0 * shear).sqrt()));
            }
            if let Some(heat) = &heat {
                sheet.count(celsius(heat.at(node, 0)));
            }
            sheet.end();
            if written + sheet.text.len() > LARGEST {
                return Err(TOO_LARGE.into());
            }
        }
        written += sheet.text.len();
        sheets.push(sheet);
    }
    Ok(sheets)
}
/// The solver keeps its numbers in single precision, and more than seven digits would only look exact.
fn short(number: f64) -> f64 {
    format!("{number:.6e}").parse().unwrap_or(f64::NAN)
}
fn celsius(kelvin: f64) -> f64 {
    short(short(kelvin) - 273.15)
}
