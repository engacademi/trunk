//! Circuits leave as KiCad schematics or SPICE files, and what people change there comes back.
mod common;
use common::files;
use serde_json::Value;
use sha2::{Digest, Sha256};
use trunk_files::{Back, Back2, Choices, Kind, Problem, Written};

/// A circuit saved on the website: two sources, two diodes, a load, a probe, and a transient analysis.
const DESIGN: &[u8] = include_bytes!("fixtures/rectifier.easim.json");
/// Its schematic, saved by KiCad 10.0.9 without a change.
const SAVED: &str = include_str!("fixtures/rectifier.saved.kicad_sch");
/// Its schematic after two edits in KiCad's window: R1 is 2.2k, and C1 was dragged away with its wires.
const EDITED: &str = include_str!("fixtures/rectifier.edited.kicad_sch");
const CHIP: &[u8] = include_bytes!("fixtures/attiny-follower.easim.json");
const NAME: &str = "rectifier.easim.json";

fn sha(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}
fn spice() -> Choices {
    let mut choices = Choices::default();
    choices.set(Kind::Circuit, "cir").unwrap();
    choices
}
fn write(master: &[u8], choices: &Choices) -> Written {
    files().write(NAME, master, choices).unwrap()
}
fn text(written: &Written) -> String {
    String::from_utf8(written.files[0].bytes.clone()).unwrap()
}
fn back(master: &[u8], choices: &Choices, now: Option<&str>) -> Result<Back2, Problem> {
    let name = &write(master, choices).files[0].name;
    let edited = [(name.clone(), now.map(|text| text.as_bytes().to_vec()))];
    files().read_back(NAME, master, choices, &edited)
}
fn node<'a>(master: &'a Value, reference: &str) -> &'a Value {
    let nodes = master["design"]["nodes"].as_array().unwrap();
    let found = nodes
        .iter()
        .find(|node| node["params"]["reference"] == reference);
    found.unwrap_or_else(|| panic!("no {reference}"))
}
/// The checksum the website asks for when it opens the file.
fn sealed(master: &Value) -> bool {
    master["designSha256"] == sha(master["design"].to_string().as_bytes())
}

#[test]
fn a_circuit_is_a_schematic_that_kicad_simulates_or_a_netlist() {
    let written = write(DESIGN, &Choices::default());
    assert_eq!(written.kinds, [Kind::Circuit]);
    assert_eq!(written.notes, [""; 0]);
    assert_eq!(written.files.len(), 1);
    assert_eq!(written.files[0].name, "rectifier.kicad_sch");
    assert_eq!(written.files[0].back, Back::Merged);
    let sheet = text(&written);
    assert!(sheet.starts_with("(kicad_sch\n\t(version 20260306)\n\t(generator \"eeschema\")"));
    for part in [
        "(text \".tran 0.00005 0.12 0 0.00005\"",
        "(property \"Sim.Params\" \"dc=0 ac=0 ampl=5 f=50\"",
        "(label \"VP1\"",
        "(lib_id \"power:GND\")",
        "(project \"rectifier\"",
    ] {
        assert!(sheet.contains(part), "{part}");
    }
    let netlist = write(DESIGN, &spice());
    assert_eq!(netlist.files[0].name, "rectifier.cir");
    let netlist = text(&netlist);
    assert_eq!(
        netlist.lines().next(),
        Some("* Full-wave rectifier with center-tap equivalent")
    );
    assert!(
        netlist.contains("\nR1 VP1 0 1k\n") && netlist.ends_with("\n.end\n"),
        "{netlist}"
    );
}

/// The website's test `trunk-files.test.mjs` expects the same two checksums from a browser's engine.
#[test]
fn every_computer_makes_the_bytes_the_website_makes() {
    let seen: Vec<String> = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..3)
            .map(|_| {
                scope.spawn(|| {
                    [Choices::default(), spice()]
                        .map(|choices| sha(text(&write(DESIGN, &choices)).as_bytes()))
                        .join(" ")
                })
            })
            .collect();
        runs.into_iter().map(|run| run.join().unwrap()).collect()
    });
    let wanted = include_str!("fixtures/rectifier.sha256").trim();
    assert_eq!(
        seen, [wanted; 3],
        "raise VERSION when this changes on purpose"
    );
}

#[test]
fn a_file_that_was_only_saved_again_gives_the_same_design() {
    for text in [SAVED.to_string(), SAVED.replace('\n', "\r\n")] {
        let same = back(DESIGN, &Choices::default(), Some(&text)).unwrap();
        assert!(same.master == DESIGN && same.notes.is_empty() && same.loses.is_empty());
    }
    let netlist = text(&write(DESIGN, &spice()));
    let restyled = netlist
        .replace('\n', "\r\n")
        .replace("R1 VP1 0 1k", "r1   vp1 0\r\n+ 1000");
    assert!(back(DESIGN, &spice(), Some(&restyled)).unwrap().master == DESIGN);
}

#[test]
fn what_was_changed_in_kicad_changes_in_the_design_and_nothing_else() {
    let next = back(DESIGN, &Choices::default(), Some(EDITED)).unwrap();
    assert!(next.notes.is_empty() && next.loses.is_empty());
    let (was, now): (Value, Value) = (
        serde_json::from_slice(DESIGN).unwrap(),
        serde_json::from_slice(&next.master).unwrap(),
    );
    assert!(sealed(&now));
    assert_eq!(node(&now, "R1")["params"]["values"]["value"], "2.2k");
    assert_eq!(node(&now, "C1")["position"]["x"], 1260);
    // Everything else is what it was, also what KiCad knows nothing of.
    for reference in ["V1", "V2", "D1", "D2", "G1", "VP1"] {
        assert_eq!(node(&now, reference), node(&was, reference));
    }
    assert_eq!(now["design"]["edges"], was["design"]["edges"]);
    assert_eq!(now["workspace"], was["workspace"]);
    // The wires as they were drawn there are kept, and the next person gets the very same drawing.
    let again = text(&write(&next.master, &Choices::default()));
    assert!(
        back(&next.master, &Choices::default(), Some(EDITED))
            .unwrap()
            .master
            == next.master
    );
    assert!(
        back(&next.master, &Choices::default(), Some(&again))
            .unwrap()
            .master
            == next.master
    );
}

#[test]
fn a_difference_has_a_name_a_size_and_a_unit() {
    let next = back(DESIGN, &Choices::default(), Some(EDITED)).unwrap();
    let said = |was: &[u8], is: &[u8]| files().describe(NAME, Some(was), Some(is));
    let there = said(DESIGN, &next.master);
    println!("{there:#?}");
    assert_eq!(
        there[0],
        "R1 · Resistor: resistance 1 kΩ → 2.2 kΩ, +1.2 kΩ (+120%)"
    );
    assert!(there[1].ends_with("only in the drawing") && there.len() == 2);
    let back_again = said(&next.master, DESIGN);
    assert_eq!(
        back_again[0],
        "R1 · Resistor: resistance 2.2 kΩ → 1 kΩ, −1.2 kΩ (−54.5%)"
    );
}

#[test]
fn a_new_value_leaves_the_design_light() {
    let sheet = text(&write(DESIGN, &Choices::default()));
    let next = back(
        DESIGN,
        &Choices::default(),
        Some(&sheet.replacen("\"Value\" \"1k\"", "\"Value\" \"4.7k\"", 1)),
    )
    .unwrap();
    let was = std::str::from_utf8(DESIGN).unwrap();
    let now = std::str::from_utf8(&next.master).unwrap();
    let changed: Vec<_> = was
        .lines()
        .zip(now.lines())
        .filter(|(was, now)| was != now)
        .collect();
    assert_eq!(was.lines().count(), now.lines().count());
    assert_eq!(changed.len(), 2, "the value and the checksum");
    assert!(changed[0].1.contains("4.7k") || changed[1].1.contains("4.7k"));
}

#[test]
fn a_changed_netlist_comes_back_and_says_what_it_cannot_keep() {
    let netlist = text(&write(DESIGN, &spice()));
    let edited = netlist
        .replace(
            "R1 VP1 0 1k",
            "R1 VP1 0 470\n* a heavier load\nR9 VP1 0 10k",
        )
        .replace(
            ".tran 0.00005 0.12 0 0.00005",
            ".tran 10u 0.2\n.print tran v(vp1)",
        );
    let next = back(DESIGN, &spice(), Some(&edited)).unwrap();
    let now: Value = serde_json::from_slice(&next.master).unwrap();
    assert!(sealed(&now));
    assert_eq!(node(&now, "R1")["params"]["values"]["value"], "470");
    assert_eq!(node(&now, "R9")["params"]["device"], "resistor");
    assert_eq!(now["workspace"]["analysis"]["duration"], 0.2);
    assert_eq!(next.loses.len(), 2, "{:?}", next.loses);
    assert!(next.loses[0].contains(".print") && next.loses[1].contains("a comment"));
    let again = text(&write(&next.master, &spice()));
    assert!(again.contains("\nR9 VP1 0 10k\n"), "{again}");
}

#[test]
fn what_cannot_come_back_stops_with_the_file_and_the_reason() {
    let sheet = text(&write(DESIGN, &Choices::default()));
    let child = "(sheet (at 10 10) (size 10 10) (uuid \"6f1f7a52-1111-4222-8333-444455556666\") (property \"Sheetname\" \"S\" (at 0 0 0)) (property \"Sheetfile\" \"s.kicad_sch\" (at 0 0 0)))\n\t(sheet_instances";
    for (now, why) in [
        (None, "was deleted"),
        (
            Some(sheet[..sheet.len() / 2].to_string()),
            "is not a complete KiCad schematic",
        ),
        (
            Some("(kicad_pcb)".to_string()),
            "is not a complete KiCad schematic",
        ),
        (
            Some(format!("(kicad_sch {}", "(".repeat(100_000))),
            "is not a complete KiCad schematic",
        ),
        (
            Some(sheet.replacen("(sheet_instances", child, 1)),
            "has child sheets",
        ),
        (Some(sheet.replace("\"R1\"", "\"R?\"")), "Annotate"),
        (
            Some(sheet.replace("\"D2\"", "\"D1\"")),
            "two parts named D1",
        ),
    ] {
        let problem = back(DESIGN, &Choices::default(), now.as_deref()).unwrap_err();
        assert_eq!(problem.file.as_deref(), Some("rectifier.kicad_sch"));
        assert!(
            problem.message.starts_with("rectifier.kicad_sch ") && problem.message.contains(why),
            "{problem}"
        );
    }
    let netlist = text(&write(DESIGN, &spice()));
    let unknown = netlist.replace("\n.end", "\n.options reltol=1\n.end");
    let line = unknown
        .lines()
        .position(|line| line.starts_with(".options"))
        .unwrap()
        + 1;
    let problem = back(DESIGN, &spice(), Some(&unknown)).unwrap_err();
    assert_eq!(
        problem.message,
        format!(
            "rectifier.cir has something in line {line} that the website cannot use: .options."
        )
    );
}

#[test]
fn a_part_without_a_model_is_drawn_but_not_simulated() {
    let mut design: Value = serde_json::from_slice(CHIP).unwrap();
    let nodes = design["design"]["nodes"].as_array_mut().unwrap();
    let chip = nodes
        .iter_mut()
        .find(|node| node["params"]["definition"]["kicad"].is_object())
        .unwrap();
    let reference = chip["params"]["reference"].as_str().unwrap().to_string();
    chip["params"]["definition"]["kicad"]["simulation"] = "unmodeled".into();
    let design = design.to_string().into_bytes();
    let sheet = write(&design, &Choices::default());
    assert_eq!(sheet.files[0].name, "rectifier.kicad_sch");
    assert!(
        sheet.notes[0].contains(&format!("{reference} has no simulation model")),
        "{:?}",
        sheet.notes
    );
    assert!(text(&sheet).contains("(exclude_from_sim yes)"));
    // SPICE has no way to say that, so there is the Eng Academi file, and a sentence why.
    let netlist = write(&design, &spice());
    assert_eq!(netlist.files[0].name, NAME);
    assert_eq!(netlist.files[0].bytes, design);
    assert!(
        netlist.notes[0].contains("Choose one on the website"),
        "{:?}",
        netlist.notes
    );
}

#[test]
fn a_design_that_would_not_open_on_the_website_stays_as_it_is() {
    let text = std::str::from_utf8(DESIGN).unwrap();
    for broken in [
        text.replace("\"voltage-sine\"", "\"flux-capacitor\""),
        text.replace("\"schemaVersion\": 1", "\"schemaVersion\": 9"),
        text.replacen("\"reference\": \"D1\"", "\"reference\": \"D2\"", 1),
    ] {
        assert_ne!(broken, text);
        let written = write(broken.as_bytes(), &Choices::default());
        assert_eq!(written.files[0].bytes, broken.as_bytes());
        assert!(
            !written.notes.is_empty() && !written.notes[0].contains("report"),
            "{:?}",
            written.notes
        );
    }
}

#[test]
fn two_people_change_one_circuit() {
    let merge = |ours: &[u8], theirs: &[u8]| files().merge(NAME, DESIGN, ours, theirs).unwrap();
    // One worked in KiCad's window, and the other one in a SPICE file.
    let ours = back(DESIGN, &Choices::default(), Some(EDITED))
        .unwrap()
        .master;
    let netlist = |from: &str, to: &str| {
        let text = text(&write(DESIGN, &spice()));
        let changed = text.replace(from, to);
        assert_ne!(changed, text);
        back(DESIGN, &spice(), Some(&changed)).unwrap().master
    };
    let theirs = netlist("100u", "47u");
    for master in [merge(&ours, &theirs), merge(&theirs, &ours)] {
        let design: Value = serde_json::from_slice(&master.unwrap()).unwrap();
        assert!(sealed(&design));
        assert_eq!(node(&design, "R1")["params"]["values"]["value"], "2.2k");
        assert_eq!(node(&design, "C1")["params"]["values"]["value"], "47u");
        assert_eq!(node(&design, "C1")["position"]["x"], 1260);
        assert_eq!(
            design["workspace"],
            serde_json::from_slice::<Value>(DESIGN).unwrap()["workspace"]
        );
    }
    // Two values for one part, or a file that nobody can read, need a person.
    assert_eq!(merge(&ours, &netlist("0 1k", "0 3k")), None);
    assert_eq!(merge(&ours, b"{}"), None);
}
