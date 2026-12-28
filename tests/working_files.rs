//! Designs as the files other programs open: cloned, edited, saved, pushed, pulled, merged and moved.
#![cfg(feature = "development-api")]
mod support;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{path::PathBuf, process::Stdio, time::Duration};
use support::{
    service::Fault,
    world::{Copy, World},
};

const BOARD: &str = include_str!("../crates/files/tests/fixtures/rlc.kicad_pcb");
/// The same board, opened and saved in KiCad 10.
const SAVED_BOARD: &str = include_str!("../crates/files/tests/fixtures/rlc.saved.kicad_pcb");
const LOGIC: &str = include_str!("../crates/files/tests/fixtures/clocked-register.easim.json");
const CIRCUIT: &str = include_str!("../crates/files/tests/fixtures/rectifier.easim.json");
/// Its schematic, saved by KiCad without a change.
const SAVED_SHEET: &str = include_str!("../crates/files/tests/fixtures/rectifier.saved.kicad_sch");
/// A chip with its firmware, so a schematic and a source file.
const CHIP: &str = include_str!("../crates/files/tests/fixtures/attiny-follower.easim.json");
const PROJECT: &str = r#"{"net_settings":{"classes":[{"name":"Default","clearance":0.3,"track_width":0.25}]},"text_variables":{"REV":"B"}}"#;

fn board(text: &str) -> String {
    json!({"format": "engacademi.pcb.project.v1", "design": {"title": "RLC"}, "document": {"format": "engacademi.kicad.document.v1",
        "board": text, "project": PROJECT, "rules": null, "bindings": {}, "components": [], "circuitHash": null}})
    .to_string()
}
fn sources(files: Value) -> String {
    let design = json!({"schemaVersion": 1, "id": "portable-design", "title": "x", "nodes": [], "edges": [], "industry": {"version": 1, "files": files}});
    let mut file: Value = serde_json::from_str(LOGIC).unwrap();
    file["designSha256"] = Sha256::digest(design.to_string())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
        .into();
    file["design"] = design;
    serde_json::to_string_pretty(&file).unwrap()
}
fn uart(top: &str) -> String {
    let file = |path: &str, text: &str| json!({"path": path, "encoding": "utf8", "content": text});
    sources(json!([
        file("rtl/top.v", top),
        file("rtl/uart.v", "module uart; endmodule\n")
    ]))
}
/// The board with its first part one unit further.
fn moved(board: &str) -> String {
    board.replacen("(at ", "(at 1", 1)
}

/// Ada's copy, with a board and a logic design next to ordinary files, and all of it on the project.
fn designs() -> (World, PathBuf) {
    let (world, path) = World::new();
    let ada = world.at(&path);
    ada.write("Boards/rlc.eapcb.json", board(BOARD));
    ada.write("Logic/uart.easim.json", uart("module top; endmodule\n"));
    ada.ok(&["commit", "-m", "Board and logic"]);
    ada.ok(&["push"]);
    (world, path)
}

fn exists(copy: &Copy, name: &str) -> bool {
    copy.1.join(name).exists()
}
/// The file that Git holds for a design, in the last revision.
fn master(copy: &Copy, name: &str) -> Value {
    serde_json::from_str(&copy.git(&["show", &format!("HEAD:{name}")])).unwrap()
}
/// Trunk and stock Git both see nothing to save, and no design lies in the folder as its master.
fn settled(copy: &Copy) {
    let status = copy.json(&["status"]);
    assert_eq!(status["files"], json!([]), "{status}");
    assert_eq!(copy.git(&["status", "--short"]), "");
    let masters = copy.git(&["ls-files", "*.eapcb.json", "*.easim.json"]);
    assert!(masters.lines().all(|name| !exists(copy, name)), "{masters}");
}

#[test]
fn a_copy_has_the_files_that_other_programs_open() {
    let (world, ada) = designs();
    let (ada, bo) = (world.at(&ada), world.clone("bo"));
    for copy in [&ada, &bo] {
        assert_eq!(copy.read("Boards/rlc.kicad_pcb"), BOARD);
        assert!(copy.read("Boards/rlc.kicad_pro").contains("track_width"));
        assert_eq!(copy.read("Logic/uart/rtl/top.v"), "module top; endmodule\n");
        settled(copy);
    }
    let shown = bo.ok(&["show", "HEAD"]);
    assert!(
        shown.contains("A\tBoards/rlc.kicad_pcb")
            && shown.contains("A\tLogic/uart/rtl/top.v")
            && !shown.contains("easim"),
        "{shown}"
    );
}

#[test]
fn an_edit_in_kicad_reaches_the_other_copy() {
    let (world, ada) = designs();
    let (ada, bo) = (world.at(&ada), world.clone("bo"));
    let edited = moved(SAVED_BOARD);
    bo.write("Boards/rlc.kicad_pcb", &edited);
    assert!(bo.ok(&["status"]).contains(" M Boards/rlc.kicad_pcb\n"));
    assert!(
        bo.ok(&["diff"]).contains("Boards/rlc.kicad_pcb\n  "),
        "{}",
        bo.ok(&["diff"])
    );
    bo.ok(&["commit", "-m", "Move a part"]);
    assert_eq!(
        master(&bo, "Boards/rlc.eapcb.json")["document"]["board"],
        edited
    );
    assert_eq!(
        bo.read("Boards/rlc.kicad_pcb"),
        edited,
        "the author's file stays as KiCad wrote it"
    );
    settled(&bo);
    bo.ok(&["push"]);

    let said = ada.ok(&["pull"]);
    assert!(said.contains("M  Boards/rlc.kicad_pcb"), "{said}");
    assert_eq!(ada.read("Boards/rlc.kicad_pcb"), edited);
    settled(&ada);
    ada.git(&["fsck", "--full", "--strict"]);
}

#[test]
fn a_circuit_edited_in_kicad_and_as_a_netlist_reaches_the_other_copy() {
    let (world, path) = World::new();
    let ada = world.at(&path);
    ada.write("Power/rectifier.easim.json", CIRCUIT);
    ada.write("Chips/attiny-follower.easim.json", CHIP);
    ada.ok(&["commit", "-m", "Rectifier, and a chip with its firmware"]);
    ada.ok(&["push"]);
    let bo = world.clone("bo");
    for copy in [&ada, &bo] {
        assert!(copy
            .read("Power/rectifier.kicad_sch")
            .contains("\"Value\" \"1k\""));
        assert!(copy
            .read("Chips/attiny-follower.kicad_sch")
            .contains("ATtiny"));
        assert!(copy.read("Chips/attiny-follower.c").contains("main"));
        settled(copy);
    }

    // KiCad makes files of its own beside a schematic, and saves it in its own way.
    for file in [
        "rectifier.kicad_pro",
        "rectifier.kicad_prl",
        "~rectifier.kicad_sch.lck",
        "~rectifier.kicad_pro.lck",
        "#auto_saved_files#",
    ] {
        bo.write(&format!("Power/{file}"), "{}");
    }
    bo.write("Power/rectifier.kicad_sch", SAVED_SHEET);
    settled(&bo);

    let edited = SAVED_SHEET.replacen("\"Value\" \"1k\"", "\"Value\" \"2.2k\"", 1);
    bo.write("Power/rectifier.kicad_sch", &edited);
    let firmware = bo.read("Chips/attiny-follower.c") + "// checked\n";
    bo.write("Chips/attiny-follower.c", &firmware);
    let sheet = bo.read("Chips/attiny-follower.kicad_sch");
    bo.write(
        "Chips/attiny-follower.kicad_sch",
        sheet.replacen("\"Value\" \"1k\"", "\"Value\" \"4.7k\"", 1),
    );
    let status = bo.ok(&["status"]);
    assert_eq!(status.matches("\n M ").count(), 3, "{status}");
    bo.ok(&["commit", "-m", "Lighter loads"]);
    // The folder has what everybody gets, and the same edit saved once more is no change.
    let sheet = bo.read("Power/rectifier.kicad_sch");
    assert!(sheet != edited && sheet.contains("\"Value\" \"2.2k\""));
    settled(&bo);
    bo.write("Power/rectifier.kicad_sch", &edited);
    settled(&bo);
    bo.ok(&["push"]);

    ada.ok(&["pull"]);
    assert_eq!(ada.read("Power/rectifier.kicad_sch"), sheet);
    assert_eq!(ada.read("Chips/attiny-follower.c"), firmware);
    assert!(ada
        .read("Chips/attiny-follower.kicad_sch")
        .contains("\"Value\" \"4.7k\""));

    // The same circuit as a netlist. What a design cannot keep is asked about, and is not lost.
    ada.ok(&["formats", "set", "circuit", "cir"]);
    let netlist = ada.read("Power/rectifier.cir");
    assert!(netlist.contains("\nR1 VP1 0 2.2k\n") && !exists(&ada, "Power/rectifier.kicad_sch"));
    let edited = netlist.replace("R1 VP1 0 2.2k", "* measured\nR1 VP1 0 3.3k");
    ada.write("Power/rectifier.cir", &edited);
    let refused = ada.bad(&["commit", "-m", "Measured load"], 4);
    assert!(
        refused.contains("a comment") && refused.contains("--accept"),
        "{refused}"
    );
    assert_eq!(ada.read("Power/rectifier.cir"), edited);
    let done = ada.json(&["commit", "-m", "Measured load", "--accept"]);
    assert_eq!(
        ada.read("Power/rectifier.cir"),
        netlist.replace("2.2k", "3.3k")
    );
    let note = done["notes"][0].as_str().unwrap();
    let kept = note
        .split(" is kept in ")
        .nth(1)
        .unwrap()
        .trim_end_matches('.');
    assert_eq!(std::fs::read_to_string(kept).unwrap(), edited);
    settled(&ada);
    ada.ok(&["push"]);
    bo.ok(&["pull"]);
    assert!(bo.read("Power/rectifier.cir").contains("\nR1 VP1 0 3.3k\n"));
    bo.ok(&["formats", "set", "circuit", "kicad_sch"]);
    assert!(bo
        .read("Power/rectifier.kicad_sch")
        .contains("\"Value\" \"3.3k\""));
    settled(&bo);
}

#[test]
fn two_people_change_different_parts_of_one_circuit_without_a_question() {
    const SHEET: &str = "Power/rectifier.kicad_sch";
    let (world, path) = World::new();
    let ada = world.at(&path);
    ada.write("Power/rectifier.easim.json", CIRCUIT);
    ada.ok(&["commit", "-m", "Rectifier"]);
    ada.ok(&["push"]);
    let bo = world.clone("bo");
    let value = |of: &str| format!("\"Value\" \"{of}\"");
    let set = |copy: &Copy, old: &str, new: &str| {
        let sheet = copy.read(SHEET);
        assert!(sheet.contains(&value(old)), "{old}");
        copy.write(SHEET, sheet.replacen(&value(old), &value(new), 1));
        copy.ok(&["commit", "-m", &format!("{old} is {new}")]);
    };
    set(&ada, "1k", "2.2k");
    ada.ok(&["push"]);
    set(&bo, "100u", "220u");
    let would = bo.bad(&["pull"], 4);
    assert!(
        would.contains("in different places, so trunk pull --merge combines them"),
        "{would}"
    );
    bo.ok(&["pull", "--merge"]);
    let both = bo.read(SHEET);
    assert!(both.contains(&value("2.2k")) && both.contains(&value("220u")));
    settled(&bo);
    bo.ok(&["push"]);
    ada.ok(&["pull"]);
    assert_eq!(ada.read(SHEET), both);
    settled(&ada);

    // The same part on both sides is for a person to settle.
    set(&ada, "2.2k", "3.3k");
    ada.ok(&["push"]);
    set(&bo, "2.2k", "4.7k");
    assert!(bo.bad(&["pull", "--merge"], 4).contains(SHEET));
    bo.ok(&["resolve", SHEET, "--mine"]);
    bo.ok(&["merge", "--continue"]);
    let mine = bo.read(SHEET);
    assert!(mine.contains(&value("4.7k")) && mine.contains(&value("220u")));
    settled(&bo);
}

#[test]
fn a_design_follows_its_files_when_they_are_renamed_or_moved() {
    let (world, ada) = designs();
    let (ada, bo) = (world.at(&ada), world.clone("bo"));
    ada.write("rectifier.easim.json", CIRCUIT);
    ada.ok(&["commit", "-m", "Rectifier"]);
    ada.ok(&["push"]);
    bo.ok(&["pull"]);
    let moved_to = |from: &str, to: &str| {
        std::fs::create_dir_all(bo.1.join(to).parent().unwrap()).unwrap();
        std::fs::rename(bo.1.join(from), bo.1.join(to)).unwrap();
    };

    // Moved to another folder in a file manager: the same bytes. The project file of the board follows.
    moved_to("Boards/rlc.kicad_pcb", "Filters/rlc.kicad_pcb");
    // A folder of sources under another name.
    moved_to("Logic/uart", "Logic/serial");
    // Saved in KiCad under another name with a new value, and the old file deleted.
    let sheet = SAVED_SHEET
        .replace("(project \"rectifier\"", "(project \"supply\"")
        .replacen("\"Value\" \"1k\"", "\"Value\" \"2.2k\"", 1);
    bo.write("supply.kicad_sch", sheet);
    std::fs::remove_file(bo.1.join("rectifier.kicad_sch")).unwrap();

    let status = bo.ok(&["status"]);
    for line in [
        "R  Boards/rlc.kicad_pcb -> Filters/rlc.kicad_pcb",
        "R  Logic/uart/rtl/top.v -> Logic/serial/rtl/top.v",
        "RM rectifier.kicad_sch -> supply.kicad_sch",
    ] {
        assert!(status.contains(line), "{status}");
    }
    assert!(!status.contains("??") && !exists(&bo, "Boards"), "{status}");
    assert!(bo.read("Filters/rlc.kicad_pro").contains("track_width"));
    bo.ok(&["commit", "-m", "Better names"]);
    settled(&bo);
    assert_eq!(
        bo.git(&["ls-files", "*.json"]),
        "Filters/rlc.eapcb.json\nLogic/serial.easim.json\nsupply.easim.json\n"
    );
    bo.ok(&["push"]);

    // Ada worked in one of them meanwhile. Her change ends up under the new name.
    ada.write("Boards/rlc.kicad_pcb", moved(BOARD));
    ada.ok(&["commit", "-m", "Move a part"]);
    ada.ok(&["pull", "--merge"]);
    assert_eq!(ada.read("Filters/rlc.kicad_pcb"), moved(BOARD));
    assert!(ada.read("supply.kicad_sch").contains("\"Value\" \"2.2k\""));
    assert!(!exists(&ada, "Boards") && !exists(&ada, "rectifier.kicad_sch"));
    settled(&ada);
}

#[test]
fn only_a_file_that_is_the_same_design_makes_a_deletion_a_rename() {
    let (world, ada) = designs();
    let ada = world.at(&ada);
    ada.write("rectifier.easim.json", CIRCUIT);
    ada.ok(&["add", "rectifier.easim.json"]);
    let status = ada.ok(&["status"]);
    assert!(status.contains("A  rectifier.kicad_sch"), "{status}");
    ada.ok(&["commit", "-m", "Rectifier"]);
    let sheet = ada.read("rectifier.kicad_sch");
    // A copy beside the design is a file of its own, and so is another schematic.
    ada.write("copy.kicad_sch", &sheet);
    assert!(ada.ok(&["status"]).contains("?? copy.kicad_sch"));
    std::fs::remove_file(ada.1.join("copy.kicad_sch")).unwrap();
    std::fs::remove_file(ada.1.join("rectifier.kicad_sch")).unwrap();
    let other = sheet
        .replace("-9", "-1")
        .replace("-8", "-2")
        .replace("-a", "-3")
        .replace("-b", "-4");
    ada.write("other.kicad_sch", other);
    let status = ada.ok(&["status"]);
    assert!(
        status.contains(" D rectifier.kicad_sch") && status.contains("?? other.kicad_sch"),
        "{status}"
    );
    ada.ok(&["restore", "--worktree", "--", "rectifier.kicad_sch"]);
    std::fs::remove_file(ada.1.join("other.kicad_sch")).unwrap();
    settled(&ada);

    // There and back again is no change at all.
    let to = |from: &str, to: &str| std::fs::rename(ada.1.join(from), ada.1.join(to)).unwrap();
    to("rectifier.kicad_sch", "supply.kicad_sch");
    assert!(ada
        .ok(&["status"])
        .contains("R  rectifier.kicad_sch -> supply.kicad_sch"));
    to("supply.kicad_sch", "rectifier.kicad_sch");
    settled(&ada);
    assert_eq!(ada.read("rectifier.kicad_sch"), sheet);
}

#[test]
fn the_project_file_that_kicad_makes_for_a_schematic_is_in_nobodys_way() {
    let (world, path) = World::new();
    let ada = world.at(&path);
    ada.ok(&["branch", "power"]);
    ada.ok(&["switch", "power"]);
    ada.write("rectifier.easim.json", CIRCUIT);
    ada.ok(&["commit", "-m", "Rectifier"]);
    ada.write("rectifier.kicad_pro", "{}");
    settled(&ada);
    // On a branch without the schematic it is still not a new file.
    ada.ok(&["switch", "main"]);
    assert!(exists(&ada, "rectifier.kicad_pro") && !exists(&ada, "rectifier.kicad_sch"));
    settled(&ada);
    // A board of the same name brings a project file, and that one is part of the design.
    ada.ok(&["switch", "power"]);
    ada.write("rectifier.eapcb.json", board(BOARD));
    ada.ok(&["commit", "-m", "Its board"]);
    assert!(exists(&ada, "rectifier.kicad_pcb"));
    assert!(ada.read("rectifier.kicad_pro").contains("track_width"));
    settled(&ada);
}

#[test]
fn opening_and_saving_without_a_change_is_no_change() {
    let (world, ada) = designs();
    let ada = world.at(&ada);
    ada.write("Boards/rlc.kicad_pcb", SAVED_BOARD);
    let status = ada.json(&["status"]);
    assert_eq!(status["files"], json!([]), "{status}");
    assert!(ada
        .bad(&["commit", "-m", "Nothing"], 1)
        .contains("nothing to save"));
    // It is no reason to hold up a move either, and the design leaves no file behind.
    ada.git(&["branch", "before", "HEAD~1"]);
    ada.ok(&["switch", "before"]);
    assert!(
        !exists(&ada, "Boards"),
        "{}",
        ada.git(&["status", "--short", "--ignored"])
    );
    ada.ok(&["switch", "main"]);
    assert_eq!(ada.read("Boards/rlc.kicad_pcb"), BOARD);
    settled(&ada);
}

#[test]
fn a_file_added_or_deleted_in_another_program_is_part_of_its_design() {
    let (world, ada) = designs();
    let ada = world.at(&ada);
    ada.write("Logic/uart/rtl/fifo.v", "module fifo; endmodule\n");
    std::fs::remove_file(ada.1.join("Logic/uart/rtl/uart.v")).unwrap();
    ada.write("Logic/notes.txt", "Mine\n");
    ada.ok(&["commit", "-m", "A buffer instead"]);
    let files = master(&ada, "Logic/uart.easim.json")["design"]["industry"]["files"].clone();
    let names: Vec<_> = files
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["path"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["rtl/top.v", "rtl/fifo.v"]);
    assert_eq!(
        ada.git(&["ls-files", "Logic"]),
        "Logic/notes.txt\nLogic/uart.easim.json\n"
    );
    assert!(exists(&ada, "Logic/uart/rtl/fifo.v") && !exists(&ada, "Logic/uart/rtl/uart.v"));
    settled(&ada);
}

#[test]
fn a_broken_file_stops_the_commit_before_anything_changes() {
    let (world, ada) = designs();
    let ada = world.at(&ada);
    let before = ada.git(&["rev-parse", "HEAD"]);
    ada.write("Boards/rlc.kicad_pcb", &BOARD[..9000]);
    ada.write("amp.cir", "R1 in out 9k\n");
    let words = ada.bad(&["commit", "-m", "Half a board"], 4);
    assert!(
        words.contains("rlc.kicad_pcb is not a complete KiCad board.")
            && words.contains("Nothing was saved.")
            && words.contains("trunk add --plain Boards/rlc.kicad_pcb"),
        "{words}"
    );
    assert_eq!(
        (
            ada.git(&["rev-parse", "HEAD"]),
            ada.git(&["diff", "--cached", "--name-only"])
        ),
        (before, String::new())
    );
    assert!(ada.ok(&["status"]).contains(" M Boards/rlc.kicad_pcb"));
    assert!(ada.ok(&["diff"]).contains("not a complete KiCad board"));

    // Kept as it is, it is an ordinary file, and the design goes on under another name.
    ada.ok(&["add", "--plain", "Boards/rlc.kicad_pcb"]);
    ada.ok(&["commit", "-m", "Keep the draft"]);
    assert_eq!(
        ada.git(&["show", "HEAD:Boards/rlc.kicad_pcb"]),
        &BOARD[..9000]
    );
    assert_eq!(
        (
            ada.read("Boards/rlc 2.kicad_pcb").as_str(),
            ada.read("Boards/rlc.kicad_pcb").as_str()
        ),
        (BOARD, &BOARD[..9000])
    );
    assert!(exists(&ada, "Boards/rlc 2.kicad_pro") && !exists(&ada, "Boards/rlc.kicad_pro"));
    settled(&ada);
}

#[test]
fn different_designs_changed_on_both_sides_are_combined() {
    let (world, ada) = designs();
    let (ada, bo) = (world.at(&ada), world.clone("bo"));
    ada.write("Boards/rlc.kicad_pcb", moved(SAVED_BOARD));
    ada.ok(&["commit", "-m", "Move"]);
    ada.ok(&["push"]);
    bo.write("Logic/uart/rtl/top.v", "module top; wire a; endmodule\n");
    bo.ok(&["commit", "-m", "Wire"]);
    let words = bo.bad(&["pull"], 4);
    assert!(
        words.contains("No file was changed on both sides, so trunk pull --merge combines them."),
        "{words}"
    );
    bo.ok(&["pull", "--merge"]);
    assert_eq!(
        (
            bo.read("Boards/rlc.kicad_pcb"),
            bo.read("Logic/uart/rtl/top.v").as_str()
        ),
        (moved(SAVED_BOARD), "module top; wire a; endmodule\n")
    );
    settled(&bo);
    bo.ok(&["push"]);
    ada.ok(&["pull"]);
    settled(&ada);
}

/// Ada and Bo both moved the same part, by different amounts, and Bo pulls.
fn both_changed() -> (World, PathBuf, PathBuf) {
    let (world, ada) = designs();
    let (ada, bo) = (world.at(&ada), world.clone("bo"));
    ada.write("Boards/rlc.kicad_pcb", moved(SAVED_BOARD));
    ada.write("README.md", "Ada\n");
    ada.ok(&["commit", "-m", "Ada's place"]);
    ada.ok(&["push"]);
    bo.write("Boards/rlc.kicad_pcb", moved(&moved(SAVED_BOARD)));
    bo.write("Logic/uart/rtl/top.v", "module top; wire a; endmodule\n");
    bo.ok(&["commit", "-m", "Bo's place"]);
    let words = bo.bad(&["pull"], 4);
    assert!(
        words.contains("Boards/rlc.kicad_pcb changed on both sides. Run trunk pull --merge"),
        "{words}"
    );
    let words = bo.bad(&["pull", "--merge"], 4);
    assert!(
        words.contains("Both sides changed Boards/rlc.kicad_pcb.")
            && words.contains("--mine, --cloud or --both"),
        "{words}"
    );
    let (ada, bo) = (ada.1, bo.1);
    (world, ada, bo)
}

#[test]
fn one_design_changed_on_both_sides_is_shown_twice_and_settled_by_a_person() {
    let mine = moved(&moved(SAVED_BOARD));
    for (choice, board, second) in [
        ("--mine", &mine, false),
        ("--cloud", &moved(SAVED_BOARD), false),
        ("--both", &mine, true),
    ] {
        let (world, _, bo) = both_changed();
        let bo = world.at(&bo);
        assert_eq!(
            (
                &bo.read("Boards/rlc.kicad_pcb"),
                &bo.read("Boards/rlc (cloud).kicad_pcb")
            ),
            (&mine, &moved(SAVED_BOARD))
        );
        assert!(bo.ok(&["status"]).contains("UU Boards/rlc.kicad_pcb"));
        assert_eq!(bo.read("README.md"), "Ada\n");
        bo.ok(&["resolve", "Boards/rlc.kicad_pcb", choice]);
        bo.ok(&["merge", "--continue"]);
        assert_eq!(&bo.read("Boards/rlc.kicad_pcb"), board, "{choice}");
        assert_eq!(
            exists(&bo, "Boards/rlc (cloud).kicad_pcb"),
            second,
            "{choice}"
        );
        assert_eq!(
            bo.git(&["ls-files", "Boards"]).lines().count(),
            if second { 2 } else { 1 }
        );
        settled(&bo);
        bo.ok(&["push"]);
        settled(&world.clone("cy"));
    }
}

#[test]
fn a_merge_with_a_design_in_conflict_can_be_given_up() {
    let (world, _, bo) = both_changed();
    let bo = world.at(&bo);
    bo.ok(&["merge", "--abort"]);
    assert_eq!(bo.read("Boards/rlc.kicad_pcb"), moved(&moved(SAVED_BOARD)));
    assert_eq!(bo.read("README.md"), "Amplifier\n");
    assert!(!exists(&bo, "Boards/rlc (cloud).kicad_pcb"));
    settled(&bo);
}

#[test]
fn edits_during_a_merge_are_part_of_my_version() {
    let (world, _, bo) = both_changed();
    let bo = world.at(&bo);
    let combined = moved(&moved(&moved(SAVED_BOARD)));
    bo.write("Boards/rlc.kicad_pcb", &combined);
    bo.ok(&["resolve", "--", "Boards/rlc.kicad_pcb"]);
    bo.ok(&["merge", "--continue"]);
    assert_eq!(
        master(&bo, "Boards/rlc.eapcb.json")["document"]["board"],
        combined
    );
    settled(&bo);
}

#[test]
fn a_design_deleted_on_one_side_and_changed_on_the_other_needs_a_person() {
    for (choice, kept) in [("--mine", false), ("--cloud", true)] {
        let (world, ada) = designs();
        let (ada, bo) = (world.at(&ada), world.clone("bo"));
        ada.write("Boards/rlc.kicad_pcb", moved(SAVED_BOARD));
        ada.ok(&["commit", "-m", "Move"]);
        ada.ok(&["push"]);
        std::fs::remove_dir_all(bo.1.join("Boards")).unwrap();
        assert!(bo.ok(&["status"]).contains(" D Boards/rlc.kicad_pcb"));
        bo.ok(&["commit", "-m", "Without a board"]);
        settled(&bo);
        let words = bo.bad(&["pull", "--merge"], 4);
        assert!(words.contains("Boards/rlc (cloud).kicad_pcb"), "{words}");
        bo.ok(&["resolve", "Boards/rlc (cloud).kicad_pcb", choice]);
        bo.ok(&["merge", "--continue"]);
        assert_eq!(
            (
                exists(&bo, "Boards/rlc.kicad_pcb"),
                exists(&bo, "Boards/rlc (cloud).kicad_pcb")
            ),
            (kept, false),
            "{choice}"
        );
        settled(&bo);
    }
}

#[test]
fn staging_restoring_and_shelving_know_working_files() {
    let (world, ada) = designs();
    let ada = world.at(&ada);
    let edited = moved(SAVED_BOARD);
    ada.write("Boards/rlc.kicad_pcb", &edited);
    ada.write("amp.cir", "R1 in out 9k\n");
    ada.ok(&["add", "Boards/rlc.kicad_pcb"]);
    assert!(
        ada.ok(&["status"])
            .contains("M  Boards/rlc.kicad_pcb\n M amp.cir\n"),
        "{}",
        ada.ok(&["status"])
    );
    assert!(ada
        .ok(&["diff", "--staged"])
        .contains("Boards/rlc.kicad_pcb"));
    ada.ok(&["restore", "--staged", "Boards/rlc.kicad_pcb"]);
    assert!(ada.ok(&["status"]).contains(" M Boards/rlc.kicad_pcb"));
    assert_eq!(ada.read("Boards/rlc.kicad_pcb"), edited);

    ada.ok(&["stash", "push", "-m", "Later"]);
    settled(&ada);
    assert_eq!(ada.read("Boards/rlc.kicad_pcb"), BOARD);
    ada.ok(&["stash", "pop"]);
    let status = ada.json(&["status"]);
    assert_eq!(status["files"].as_array().unwrap().len(), 2, "{status}");
    assert_eq!(ada.read("Boards/rlc.kicad_pcb"), edited);

    ada.ok(&["commit", "-m", "Move"]);
    ada.write("Boards/rlc.kicad_pcb", "gone wrong");
    ada.ok(&["restore", "--worktree", "--", "Boards"]);
    assert_eq!(ada.read("Boards/rlc.kicad_pcb"), edited);
    settled(&ada);
    ada.ok(&[
        "restore",
        "--source",
        "HEAD~1",
        "--",
        "Boards/rlc.kicad_pcb",
    ]);
    assert_eq!(ada.read("Boards/rlc.kicad_pcb"), BOARD);
    assert!(ada.ok(&["status"]).contains(" M Boards/rlc.kicad_pcb"));
    ada.ok(&[
        "export-file",
        "HEAD",
        "Boards/rlc.kicad_pcb",
        "--output",
        "../new.kicad_pcb",
    ]);
    assert_eq!(
        std::fs::read_to_string(ada.1.join("../new.kicad_pcb")).unwrap(),
        edited
    );
}

/// Git cannot stage again what a revision has by now, and takes another way.
#[test]
fn shelved_designs_come_back_after_a_part_was_committed() {
    let (world, ada) = designs();
    let ada = world.at(&ada);
    let edited = moved(SAVED_BOARD);
    ada.write("Boards/rlc.kicad_pcb", &edited);
    std::fs::remove_dir_all(ada.1.join("Logic/uart")).unwrap();
    ada.write("amp.cir", "R1 in out 9k\n");
    ada.ok(&["add", "amp.cir"]);
    ada.ok(&["stash", "push", "-m", "Later"]);
    settled(&ada);
    ada.write("amp.cir", "R1 in out 9k\n");
    ada.ok(&["commit", "-m", "Resistor"]);
    ada.ok(&["stash", "pop"]);
    let status = ada.json(&["status"]);
    assert_eq!(status["files"].as_array().unwrap().len(), 2, "{status}");
    assert_eq!(ada.read("Boards/rlc.kicad_pcb"), edited);
    assert!(!exists(&ada, "Logic/uart/rtl/top.v"));
    ada.ok(&["commit", "-m", "Move the part and remove the logic"]);
    settled(&ada);
}

#[test]
fn local_edits_stay_when_the_design_moves_on() {
    let (world, ada) = designs();
    let (ada, bo) = (world.at(&ada), world.clone("bo"));
    ada.write("Boards/rlc.kicad_pcb", moved(SAVED_BOARD));
    ada.ok(&["commit", "-m", "Move"]);
    ada.ok(&["push"]);
    bo.write("Logic/uart/rtl/top.v", "module top; wire mine; endmodule\n");
    bo.ok(&["pull"]);
    assert_eq!(
        (
            bo.read("Boards/rlc.kicad_pcb"),
            bo.read("Logic/uart/rtl/top.v").as_str()
        ),
        (moved(SAVED_BOARD), "module top; wire mine; endmodule\n")
    );

    ada.write("Logic/uart/rtl/top.v", "module top; wire ada; endmodule\n");
    ada.ok(&["commit", "-m", "Wire"]);
    ada.ok(&["push"]);
    let words = bo.bad(&["pull"], 4);
    assert!(
        words.contains("You changed Logic/uart/rtl/top.v and have not committed it"),
        "{words}"
    );
    assert_eq!(
        bo.read("Logic/uart/rtl/top.v"),
        "module top; wire mine; endmodule\n"
    );
}

#[test]
fn files_in_the_way_are_never_replaced() {
    let (world, ada) = designs();
    let (ada, bo) = (world.at(&ada), world.clone("bo"));
    // Bo has a file of her own where the new board wants to be, and Ada adds an ordinary one where a board is.
    bo.write("Boards/amp.kicad_pcb", "mine");
    ada.write("Boards/amp.eapcb.json", board(BOARD));
    ada.write("plan.easim.json", uart("module plan; endmodule\n"));
    ada.ok(&["commit", "-m", "Second board"]);
    ada.ok(&["push"]);
    bo.ok(&["pull"]);
    assert_eq!(
        (
            bo.read("Boards/amp.kicad_pcb").as_str(),
            bo.read("Boards/amp 2.kicad_pcb").as_str()
        ),
        ("mine", BOARD)
    );
    assert!(exists(&bo, "Boards/amp 2.kicad_pro"));
    assert_eq!(
        bo.ok(&["status"]).lines().nth(1),
        Some("?? Boards/amp.kicad_pcb")
    );

    let blob = ada.git(&["rev-parse", "HEAD:amp.cir"]);
    ada.git(&[
        "update-index",
        "--add",
        "--cacheinfo",
        &format!("100644,{},plan", blob.trim()),
    ]);
    ada.git(&["commit", "-qm", "A file called plan"]);
    ada.write("Boards/rlc.kicad_pcb", "a draft");
    ada.ok(&["add", "--plain", "Boards/rlc.kicad_pcb"]);
    ada.ok(&["commit", "--staged", "-m", "A draft"]);
    ada.ok(&["push"]);
    bo.write("Boards/amp 2.kicad_pcb", moved(SAVED_BOARD));
    bo.ok(&["pull"]);
    assert!(bo.read("plan").starts_with("R1 in out") && exists(&bo, "plan 2/rtl/top.v"));
    assert_eq!(
        (
            bo.read("Boards/rlc.kicad_pcb").as_str(),
            bo.read("Boards/rlc 2.kicad_pcb").as_str()
        ),
        ("a draft", BOARD)
    );
    assert!(!exists(&bo, "Boards/rlc.kicad_pro"));
    assert_eq!(bo.read("Boards/amp 2.kicad_pcb"), moved(SAVED_BOARD));
    std::fs::remove_file(bo.1.join("Boards/amp.kicad_pcb")).unwrap();
    bo.ok(&["commit", "-m", "Mine too"]);
    assert_eq!(
        master(&bo, "Boards/amp.eapcb.json")["document"]["board"],
        moved(SAVED_BOARD)
    );
    settled(&bo);
}

#[test]
fn stock_git_may_move_designs_too() {
    let (world, ada) = designs();
    let ada = world.at(&ada);
    ada.ok(&["branch", "tune"]);
    ada.write("Boards/rlc.kicad_pcb", moved(SAVED_BOARD));
    ada.ok(&["commit", "-m", "Move"]);
    ada.git(&["switch", "-q", "tune"]);
    assert_eq!(ada.ok(&["status"]).lines().next(), Some("On tune"));
    assert_eq!(ada.read("Boards/rlc.kicad_pcb"), BOARD);
    settled(&ada);
    ada.write("Boards/rlc.kicad_pcb", moved(&moved(SAVED_BOARD)));
    ada.git(&["switch", "-q", "main"]);
    // Git knew nothing of the edit. It is still here, and it is combined with the version of this branch.
    assert!(ada.ok(&["status"]).contains(" M Boards/rlc.kicad_pcb"));
    assert_eq!(ada.read("Boards/rlc.kicad_pcb"), moved(&moved(SAVED_BOARD)));
    let words = ada.bad(&["commit", "-m", "Both"], 4);
    assert!(
        words.contains("Git checked out another version of it"),
        "{words}"
    );
    ada.ok(&["restore", "--worktree", "--", "Boards/rlc.kicad_pcb"]);
    assert_eq!(ada.read("Boards/rlc.kicad_pcb"), moved(SAVED_BOARD));
    settled(&ada);
}

#[test]
fn a_design_downloaded_from_the_website_replaces_the_one_here() {
    let (world, ada) = designs();
    let ada = world.at(&ada);
    ada.write("Boards/rlc.eapcb.json", board(&moved(BOARD)));
    assert!(ada.ok(&["status"]).contains(" M Boards/rlc.eapcb.json"));
    ada.ok(&["commit", "-m", "From the website"]);
    assert_eq!(ada.read("Boards/rlc.kicad_pcb"), moved(BOARD));
    settled(&ada);
    // Both at once are two versions of one design.
    ada.write("Boards/rlc.eapcb.json", board(BOARD));
    ada.write("Boards/rlc.kicad_pcb", moved(SAVED_BOARD));
    let words = ada.bad(&["commit", "-m", "Which"], 4);
    assert!(
        words.contains("were both changed, and they are the same design"),
        "{words}"
    );
    assert_eq!(ada.read("Boards/rlc.kicad_pcb"), moved(SAVED_BOARD));
}

#[test]
fn a_local_project_keeps_its_designs_as_they_are_until_it_is_linked() {
    let (world, _) = World::new();
    let folder = world.folder.path().join("local");
    std::fs::create_dir(&folder).unwrap();
    let local = world.at(&folder);
    local.ok(&["init"]);
    local.ok(&["identity", "Lo", "lo@example.org"]);
    local.write("rlc.eapcb.json", board(BOARD));
    local.write("uart.easim.json", uart("module top; endmodule\n"));
    local.ok(&["commit", "-m", "Local"]);
    assert!(exists(&local, "rlc.eapcb.json") && !exists(&local, "rlc.kicad_pcb"));
    local.write("uart.easim.json", uart("module top; wire a; endmodule\n"));
    local.ok(&["link", "motor"]);
    assert!(exists(&local, "rlc.kicad_pcb") && !exists(&local, "rlc.eapcb.json"));
    // The change that was not saved yet stays where it was made.
    let status = local.ok(&["status"]);
    assert!(
        status.contains(" M uart.easim.json") && !status.contains("rlc"),
        "{status}"
    );
    local.ok(&["commit", "-m", "Wire"]);
    assert_eq!(
        local.read("uart/rtl/top.v"),
        "module top; wire a; endmodule\n"
    );
    settled(&local);
}

#[test]
fn a_move_of_many_designs_can_be_killed_at_any_moment() {
    let (world, ada) = designs();
    let ada = world.at(&ada);
    for n in 0..60 {
        ada.write(
            &format!("Boards/b{n}.eapcb.json"),
            board(&BOARD.replace("rlc", &format!("b{n}"))),
        );
        ada.write(
            &format!("Logic/l{n}.easim.json"),
            uart(&format!("module l{n}; endmodule\n")),
        );
        ada.write(&format!("notes {n}.txt"), "main\n".repeat(300));
    }
    ada.ok(&["commit", "-m", "Many"]);
    ada.ok(&["branch", "other"]);
    ada.ok(&["switch", "other"]);
    for n in 0..60 {
        let file = format!("Boards/b{n}.kicad_pcb");
        ada.write(&file, moved(&ada.read(&file)));
        ada.write(
            &format!("Logic/l{n}/rtl/top.v"),
            format!("module l{n}; wire other; endmodule\n"),
        );
        ada.write(&format!("notes {n}.txt"), "other\n".repeat(300));
    }
    std::fs::remove_dir_all(ada.1.join("Logic/l7")).unwrap();
    ada.ok(&["commit", "-m", "Other"]);
    settled(&ada);
    let mut interrupted = 0;
    for round in 0..30u64 {
        let target = if ada.git(&["branch", "--show-current"]).trim() == "main" {
            "other"
        } else {
            "main"
        };
        let mut child = world
            .trunk(&ada.1)
            .args(["switch", target])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        // From the moment it starts to change files, a little later in each round.
        while !exists(&ada, ".git/trunk/update.json") && child.try_wait().unwrap().is_none() {
            std::hint::spin_loop();
        }
        std::thread::sleep(Duration::from_millis(round * 2));
        child.kill().unwrap();
        child.wait().unwrap();
        interrupted += u32::from(exists(&ada, ".git/trunk/update.json"));
        settled(&ada);
        let on = ada.git(&["branch", "--show-current"]);
        let (board, wire) = (
            ada.read("Boards/b3.kicad_pcb"),
            ada.read("Logic/l3/rtl/top.v"),
        );
        assert_eq!(
            (
                board.contains("(at 1"),
                wire.contains("other"),
                exists(&ada, "Logic/l7")
            ),
            if on.trim() == "main" {
                (BOARD.contains("(at 1"), false, true)
            } else {
                (true, true, false)
            },
            "round {round}"
        );
    }
    assert!(
        interrupted > 3,
        "only {interrupted} of 30 rounds stopped in the middle"
    );
}

#[test]
fn a_person_who_wants_the_eng_academi_files_gets_and_keeps_them() {
    let (world, ada) = designs();
    let (ada, bo) = (world.at(&ada), world.clone("bo"));
    bo.write("Boards/rlc.kicad_pcb", moved(SAVED_BOARD));
    assert!(bo
        .bad(&["formats", "set", "board", "light"], 4)
        .contains("Boards/rlc.kicad_pcb"));
    bo.ok(&["restore", "--worktree", "--", "Boards/rlc.kicad_pcb"]);
    bo.ok(&["formats", "set", "board", "light"]);
    assert!(
        exists(&bo, "Boards/rlc.eapcb.json")
            && !exists(&bo, "Boards/rlc.kicad_pcb")
            && !exists(&bo, "Boards/rlc.kicad_pro")
    );
    assert_eq!(
        (
            bo.json(&["status"])["files"].clone(),
            bo.git(&["status", "--short"])
        ),
        (json!([]), String::new())
    );

    // Staging, taking back and editing again is ordinary work with an ordinary file.
    let edited = board(&moved(BOARD));
    bo.write("Boards/rlc.eapcb.json", &edited);
    bo.ok(&["add", "Boards/rlc.eapcb.json"]);
    bo.ok(&["restore", "--staged", "Boards/rlc.eapcb.json"]);
    assert_eq!(bo.read("Boards/rlc.eapcb.json"), edited);
    bo.ok(&["add", "Boards/rlc.eapcb.json"]);
    let again = board(&moved(&moved(BOARD)));
    bo.write("Boards/rlc.eapcb.json", &again);
    assert!(bo.ok(&["status"]).contains("MM Boards/rlc.eapcb.json"));
    assert_eq!(bo.read("Boards/rlc.eapcb.json"), again);
    bo.ok(&["commit", "-m", "Move"]);
    bo.ok(&["push"]);
    // Both copies are this person's, so the other one follows the choice too.
    ada.ok(&["pull"]);
    assert_eq!(
        (
            ada.read("Boards/rlc.eapcb.json"),
            exists(&ada, "Boards/rlc.kicad_pcb")
        ),
        (again, false)
    );

    // Both sides change it. Bo's stays, and Ada's lies beside it.
    ada.write("Boards/rlc.eapcb.json", board(&moved(SAVED_BOARD)));
    ada.ok(&["commit", "-m", "Back"]);
    ada.ok(&["push"]);
    bo.write("Boards/rlc.eapcb.json", board(BOARD));
    bo.ok(&["commit", "-m", "Also back"]);
    bo.bad(&["pull", "--merge"], 4);
    assert_eq!(bo.read("Boards/rlc.eapcb.json"), board(BOARD));
    assert!(bo
        .read("Boards/rlc (cloud).eapcb.json")
        .contains("kicad_pcb"));
    bo.ok(&["resolve", "Boards/rlc.eapcb.json", "--cloud"]);
    bo.ok(&["merge", "--continue"]);
    let board: Value = serde_json::from_str(&bo.read("Boards/rlc.eapcb.json")).unwrap();
    assert_eq!(
        (
            board["document"]["board"].as_str(),
            exists(&bo, "Boards/rlc (cloud).eapcb.json")
        ),
        (Some(moved(SAVED_BOARD).as_str()), false)
    );
    assert_eq!(
        (
            bo.json(&["status"])["files"].clone(),
            bo.git(&["status", "--short"])
        ),
        (json!([]), String::new())
    );
    bo.ok(&["formats", "set", "board", "kicad"]);
    assert_eq!(bo.read("Boards/rlc.kicad_pcb"), moved(SAVED_BOARD));
    settled(&bo);
}

#[test]
fn file_types_are_the_same_on_the_website_and_on_every_computer() {
    let (world, ada) = designs();
    let ada = world.at(&ada);
    assert!(
        ada.ok(&["formats"]).contains("* kicad "),
        "{}",
        ada.ok(&["formats"])
    );
    // Chosen on the website, it arrives with the next look, although no branch moved.
    {
        let mut state = world.service.state();
        state.types.insert("board".into(), "light".into());
        state.types_version = 1;
    }
    let out = ada.run(&["pull"]);
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "main is up to date with the project.\n"
    );
    assert!(String::from_utf8(out.stderr)
        .unwrap()
        .contains("You chose other file types on the website."));
    assert!(exists(&ada, "Boards/rlc.eapcb.json") && !exists(&ada, "Boards/rlc.kicad_pcb"));
    world.service.requests("");
    ada.ok(&["fetch"]);
    assert_eq!(world.service.requests("types=1"), 1);

    // Chosen without a connection, it applies at once and travels with the next sync.
    world.service.fault("trunk/file-types", Fault::Hang);
    assert!(ada
        .ok(&["formats", "set", "board", "kicad"])
        .contains("The website cannot be told right now."));
    assert!(
        exists(&ada, "Boards/rlc.kicad_pcb")
            && ada.ok(&["formats"]).contains("not on the website yet")
    );
    ada.ok(&["pull"]);
    assert_eq!(world.service.requests("PUT"), 2);
    assert_eq!(world.service.state().types["board"], "kicad");
    assert!(
        exists(&ada, "Boards/rlc.kicad_pcb")
            && !ada.ok(&["formats"]).contains("not on the website yet")
    );
    settled(&ada);
    assert!(ada
        .bad(&["formats", "set", "board", "gerber"], 2)
        .contains("is not a type for board"));
}

#[test]
fn a_file_made_for_viewing_is_never_saved_and_never_lost() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let with_model = |board_text: &str, source: &str| {
        let mut master: Value = serde_json::from_str(&board(board_text)).unwrap();
        let project = json!({"engacademi_footprint_assets": {"x": {"models": {"m": {"sha256": "ab".repeat(32), "format": "step", "source": source}}}}});
        master["document"]["project"] = project.to_string().into();
        master.to_string()
    };
    ada.write("rlc.eapcb.json", with_model(BOARD, "ISO-10303-21;\n"));
    ada.ok(&["commit", "-m", "A board with a 3D model"]);
    let model = format!("rlc/EngAcademiModels/{}.step", "ab".repeat(32));
    assert_eq!(ada.read(&model), "ISO-10303-21;\n");
    settled(&ada);
    ada.write(&model, "mine\n");
    assert!(ada
        .ok(&["status"])
        .contains(".step was made for viewing. Your change in it is not saved with the design.\n"));
    assert!(ada
        .bad(&["commit", "-m", "A model"], 1)
        .contains("was made for viewing"));
    ada.write(
        "rlc.eapcb.json",
        with_model(&moved(BOARD), "ISO-10303-21; newer\n"),
    );
    ada.ok(&["commit", "-m", "A newer one from the website"]);
    ada.ok(&["branch", "new"]);
    ada.write(&model, "mine\n");
    ada.git(&["branch", "old", "HEAD~1"]);
    ada.ok(&["switch", "old"]);
    assert_eq!(ada.read(&model), "ISO-10303-21;\n");
    let kept = ada.1.join(".git/trunk/kept");
    let folder = std::fs::read_dir(&kept)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(
        std::fs::read_to_string(folder.join(&model)).unwrap(),
        "mine\n"
    );
}

#[cfg(unix)]
#[test]
fn a_design_is_not_written_through_a_link_that_came_with_the_project() {
    let (world, ada) = designs();
    let ada = world.at(&ada);
    let mine = world.folder.path().join("mine.txt");
    std::fs::write(&mine, "mine\n").unwrap();
    // The name that Trunk gives a file while it writes it.
    std::os::unix::fs::symlink(&mine, ada.1.join("Boards/.rlc.kicad_pcb.trunk-part")).unwrap();
    ada.git(&["add", "-f", "Boards/.rlc.kicad_pcb.trunk-part"]);
    ada.git(&[
        "-c",
        "user.name=Eve",
        "-c",
        "user.email=eve@example.org",
        "commit",
        "-qm",
        "A link",
    ]);
    ada.ok(&["push"]);
    let bo = world.clone("bo");
    assert!(exists(&bo, "Boards/rlc.kicad_pcb"));
    assert_eq!(std::fs::read_to_string(&mine).unwrap(), "mine\n");
}
