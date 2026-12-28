//! A circuit that came from KiCad files is that KiCad project on a computer, with all its sheets.
mod common;
use common::files;
use serde_json::Value;
use sha2::{Digest, Sha256};
use trunk_files::{Back, Back2, Choices, Kind, Problem, Written};

/// The example of the website with a sheet inside a sheet, imported there and saved.
const DESIGN: &[u8] = include_bytes!("fixtures/nested-amplifiers.easim.json");
const NAME: &str = "Two amplifiers.easim.json";

type Edited<'a> = &'a [(&'a str, Option<&'a str>)];
fn write(master: &[u8]) -> Written {
    files().write(NAME, master, &Choices::default()).unwrap()
}
fn names(written: &Written) -> Vec<&str> {
    written.files.iter().map(|f| f.name.as_str()).collect()
}
fn text(written: &Written, name: &str) -> String {
    let file = written.files.iter().find(|file| file.name == name);
    String::from_utf8(file.unwrap().bytes.clone()).unwrap()
}
/// Every working file as it is, except for the edited ones.
fn back(master: &[u8], edited: Edited) -> Result<Back2, Problem> {
    let mut all: Vec<(String, Option<Vec<u8>>)> = write(master)
        .files
        .into_iter()
        .map(|file| (file.name, Some(file.bytes)))
        .collect();
    for (name, now) in edited {
        let now = now.map(|text| text.as_bytes().to_vec());
        match all.iter_mut().find(|(known, _)| known == name) {
            Some(file) => file.1 = now,
            None => all.push((name.to_string(), now)),
        }
    }
    files().read_back(NAME, master, &Choices::default(), &all)
}
fn sealed(master: &[u8]) -> bool {
    let file: Value = serde_json::from_slice(master).unwrap();
    let digest = Sha256::digest(file["design"].to_string().as_bytes());
    let digest: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
    file["designSha256"] == digest
}
const MAIN: &str = "Two amplifiers/assembly.kicad_sch";
const SHEET: &str = "Two amplifiers/amp.kicad_sch";

#[test]
fn every_sheet_is_a_file_of_its_own_and_calls_the_others_by_name() {
    let written = write(DESIGN);
    assert_eq!(written.kinds, [Kind::Circuit]);
    assert_eq!(written.notes, [""; 0]);
    assert_eq!(written.files[0].name, MAIN);
    assert_eq!(names(&written).len(), 3);
    assert!(names(&written).contains(&SHEET));
    assert!(written.files.iter().all(|file| file.back == Back::Merged));
    for file in &written.files[1..] {
        let own = file.name.rsplit('/').next().unwrap();
        let called = written
            .files
            .iter()
            .any(|other| String::from_utf8_lossy(&other.bytes).contains(&format!("\"{own}\"")));
        assert!(called, "{own}");
    }
    // The same bytes on every computer, and what was not edited is what was imported.
    assert_eq!(write(DESIGN), written);
    let same = back(DESIGN, &[]).unwrap();
    assert_eq!(same.master, DESIGN);
}

#[test]
fn an_edit_of_one_sheet_changes_nothing_else() {
    let before = write(DESIGN);
    let sheet = text(&before, SHEET);
    let edited = sheet.replace("\"LM358\"", "\"LM258\"");
    assert_ne!(edited, sheet);
    let next = back(DESIGN, &[(SHEET, Some(&edited))]).unwrap();
    assert!(sealed(&next.master) && next.loses.is_empty() && next.absorbed.is_empty());
    let after = write(&next.master);
    for file in &before.files {
        let wanted = if file.name == SHEET {
            &edited
        } else {
            &text(&before, &file.name)
        };
        assert_eq!(&text(&after, &file.name), wanted, "{}", file.name);
    }
    // Line ends of Windows are no change.
    let windows = back(DESIGN, &[(SHEET, Some(&sheet.replace('\n', "\r\n")))]).unwrap();
    assert_eq!(windows.master, DESIGN);
}

fn sheet_box(name: &str, file: &str) -> String {
    format!("(sheet (at 20 20) (size 30 20) (uuid \"00000000-0000-4000-8000-000000000901\") (property \"Sheetname\" \"{name}\" (at 20 19 0)) (property \"Sheetfile\" \"{file}\" (at 20 41 0)))")
}
const EMPTY: &str = "(kicad_sch (version 20231120) (generator \"eeschema\") (uuid \"00000000-0000-4000-8000-000000000900\") (paper \"A4\") (lib_symbols))\n";

#[test]
fn sheets_come_and_go_with_the_project() {
    let main = text(&write(DESIGN), MAIN);
    let more = main.trim_end().strip_suffix(')').unwrap().to_string()
        + &sheet_box("More", "more.kicad_sch")
        + "\n)\n";
    // A sheet that is not there is asked for by its name beside the design.
    let asked = back(DESIGN, &[(MAIN, Some(&more))]).unwrap_err();
    assert_eq!(asked.missing, ["Two amplifiers/more.kicad_sch"]);
    assert_eq!(asked.message, "Two amplifiers shows a sheet that is not there: Two amplifiers/more.kicad_sch. Put it into the folder, or take it out in KiCad.");
    let new = "Two amplifiers/more.kicad_sch";
    let (notes, other) = ("Two amplifiers/notes.txt", "Two amplifiers/other.kicad_sch");
    let next = back(
        DESIGN,
        &[
            (MAIN, Some(&more)),
            (new, Some(EMPTY)),
            (notes, Some("mine")),
            (other, Some(EMPTY)),
        ],
    )
    .unwrap();
    assert_eq!(next.absorbed, [new]);
    let after = write(&next.master);
    assert_eq!((names(&after).len(), text(&after, new)), (4, EMPTY.into()));
    // Taken out in KiCad, and its file deleted.
    let last = back(&next.master, &[(MAIN, Some(&main)), (new, None)]).unwrap();
    assert_eq!(names(&write(&last.master)).len(), 3);
    let lost = back(DESIGN, &[(SHEET, None)]).unwrap_err();
    assert!(
        lost.message.contains("amp.kicad_sch was deleted, but") && lost.missing.is_empty(),
        "{lost}"
    );
}

/// The design after somebody replaced the words of one of its sheets in KiCad.
fn edited(sheet: &str, was: &str, now: &str) -> Vec<u8> {
    let text = text(&write(DESIGN), sheet);
    let next = text.replace(was, now);
    assert_ne!(next, text);
    back(DESIGN, &[(sheet, Some(&next))]).unwrap().master
}
#[test]
fn two_people_on_different_sheets_are_joined() {
    let mine = edited(SHEET, "\"LM358\"", "\"LM258\"");
    let theirs = edited(MAIN, "\"Left\"", "\"First\"");
    let merge = |a: &[u8], b: &[u8]| files().merge(NAME, DESIGN, a, b).unwrap();
    for both in [merge(&mine, &theirs), merge(&theirs, &mine)] {
        let both = both.unwrap();
        assert!(sealed(&both));
        let (now, mine, theirs) = (write(&both), write(&mine), write(&theirs));
        assert_eq!(names(&now).len(), 3);
        assert_eq!(text(&now, SHEET), text(&mine, SHEET));
        assert_eq!(text(&now, MAIN), text(&theirs, MAIN));
    }
    // Two values for one part: a person has to choose.
    let other = edited(SHEET, "\"LM358\"", "\"LM2904\"");
    assert_eq!(merge(&mine, &other), None);
}

#[test]
fn what_cannot_be_read_stops_with_a_sentence() {
    for (now, said) in [
        (
            "(kicad_sch (version 1)",
            "assembly.kicad_sch cannot be read: Unclosed KiCad expression.",
        ),
        ("", "assembly.kicad_sch cannot be read:"),
        ("(kicad_pcb)", "assembly.kicad_sch"),
    ] {
        let problem = back(DESIGN, &[(MAIN, Some(now))]).unwrap_err();
        assert!(
            problem.message.contains(said) && problem.message.ends_with('.'),
            "{problem}"
        );
        assert_eq!(problem.file.as_deref(), Some(MAIN));
    }
}

#[test]
fn a_damaged_project_stays_an_eng_academi_file() {
    let mut file: Value = serde_json::from_slice(DESIGN).unwrap();
    file["design"]["nativeProject"]["files"][0]["data"] = "AAAA".into();
    let written = write(file.to_string().as_bytes());
    assert_eq!(names(&written), [NAME]);
    assert!(
        written.notes[0].contains("Two amplifiers stays an Eng Academi file: "),
        "{:?}",
        written.notes
    );
}

#[test]
fn a_netlist_needs_a_model_for_every_part() {
    let mut choices = Choices::default();
    choices.set(Kind::Circuit, "cir").unwrap();
    let written = files().write(NAME, DESIGN, &choices).unwrap();
    assert_eq!(names(&written), [NAME]);
    assert!(
        written.notes[0].contains("has no simulation model"),
        "{:?}",
        written.notes
    );
}
