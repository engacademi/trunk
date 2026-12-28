//! Taking back the last revision, and reversing one that others have.
#![cfg(all(unix, feature = "development-api"))]
mod support;
use serde_json::json;
use std::{fs, os::unix::fs::PermissionsExt};
use support::world::{Copy, World};

const BOARD: &str = include_str!("../crates/files/tests/fixtures/rlc.kicad_pcb");

fn board() -> String {
    json!({"format": "engacademi.pcb.project.v1", "design": {"title": "RLC"}, "document": {"format": "engacademi.kicad.document.v1",
        "board": BOARD, "project": "{\"net_settings\":{}}", "rules": null, "bindings": {}, "components": [], "circuitHash": null}})
    .to_string()
}
fn head(copy: &Copy) -> String {
    copy.git(&["rev-parse", "HEAD"]).trim().to_owned()
}
fn clean(copy: &Copy) {
    assert_eq!(copy.json(&["status"])["files"], json!([]));
    assert_eq!(copy.git(&["status", "--short"]), "");
}

#[test]
fn the_last_revision_is_taken_back_and_its_changes_stay() {
    let (world, path) = World::new();
    let ada = world.at(&path);
    // What was pushed belongs to everybody.
    let refused = ada.bad(&["undo"], 4);
    assert!(refused.contains("trunk revert HEAD"), "{refused}");

    let before = head(&ada);
    ada.write("amp.cir", "R1 in out 2k\n.end\n");
    ada.write("new.txt", "new\n");
    ada.ok(&["commit", "-m", "Heavier"]);
    let said = ada.ok(&["undo"]);
    assert!(
        said.starts_with("Took back ")
            && said.contains("“Heavier”. Its changes are in your files and not committed."),
        "{said}"
    );
    assert_eq!(
        (head(&ada), ada.read("amp.cir")),
        (before.clone(), "R1 in out 2k\n.end\n".into())
    );
    let status = ada.ok(&["status"]);
    assert!(
        status.contains("M  amp.cir\n") && status.contains("A  new.txt\n"),
        "{status}"
    );
    ada.ok(&["commit", "-m", "Heavier, with a better name"]);
    clean(&ada);
    ada.bad(&["switch", "nowhere"], 1);

    // A merge goes away as a whole, and only without other changes in the files.
    ada.ok(&["branch", "idea", "HEAD~1"]);
    let mine = head(&ada);
    ada.ok(&["switch", "idea"]);
    ada.save("idea.txt", "idea\n", "An idea");
    ada.ok(&["switch", "main"]);
    ada.ok(&["merge", "idea"]);
    ada.write("README.md", "Edited\n");
    assert!(ada.bad(&["undo"], 4).contains("README.md"));
    ada.ok(&["restore", "--worktree", "--", "README.md"]);
    assert!(ada
        .ok(&["undo"])
        .contains("Your files are as they were before it."));
    assert_eq!((head(&ada), ada.1.join("idea.txt").exists()), (mine, false));
    clean(&ada);

    // The very first revision of a project, and nothing after it.
    let alone = world.at(&world.folder.path().join("alone"));
    fs::create_dir(&alone.1).unwrap();
    alone.ok(&["init"]);
    alone.ok(&["identity", "Ada", "ada@example.org"]);
    alone.save("a.txt", "a\n", "First");
    alone.ok(&["undo"]);
    assert!(alone.ok(&["status"]).contains("A  a.txt\n"));
    assert!(alone.bad(&["undo"], 1).contains("nothing to take back"));
    alone.ok(&["commit", "-m", "First again"]);
}

#[test]
fn an_earlier_revision_is_reversed_by_a_new_one() {
    let (world, path) = World::new();
    let ada = world.at(&path);
    ada.write("amp.cir", "R1 in out 2k\n.end\n");
    ada.write("old.txt", "old\n");
    ada.ok(&["commit", "-m", "Heavier"]);
    let heavier = head(&ada);
    ada.save("README.md", "Later\n", "Later work");
    ada.ok(&["push"]);
    ada.write("README.md", "Not saved\n");
    assert!(ada.bad(&["revert", &heavier], 4).contains("README.md"));
    ada.ok(&["restore", "--worktree", "--", "README.md"]);

    let done = ada.json(&["revert", &heavier[..8]]);
    assert_eq!(
        (
            done["reversed"].as_str(),
            done["files"].as_array().unwrap().len()
        ),
        (Some(&*heavier), 2)
    );
    assert!(ada.read("amp.cir").starts_with("R1 in out 1k\n") && !ada.1.join("old.txt").exists());
    assert_eq!(ada.read("README.md"), "Later\n");
    assert_eq!(
        ada.git(&["log", "-1", "--format=%B"]).trim(),
        format!("Reverse \"Heavier\"\n\nThis reverses revision {heavier}.")
    );
    clean(&ada);
    ada.ok(&["push"]);
    assert!(ada
        .bad(&["revert", &heavier], 1)
        .contains("nothing to reverse"));

    // Where a later revision changed the same lines, a person has to choose.
    ada.save("amp.cir", "R1 in out 5k\n.end\n", "Five");
    let five = head(&ada);
    ada.save("amp.cir", "R1 in out 6k\n.end\n", "Six");
    let six = head(&ada);
    let refused = ada.bad(&["revert", &five], 4);
    assert!(
        refused.contains("Later revisions changed amp.cir too")
            && refused.contains("trunk restore --source"),
        "{refused}"
    );
    assert_eq!(
        (head(&ada), ada.read("amp.cir")),
        (six, "R1 in out 6k\n.end\n".into())
    );
    clean(&ada);
}

#[test]
fn designs_are_taken_back_and_reversed_as_the_files_people_edit() {
    let (world, path) = World::new();
    let ada = world.at(&path);
    ada.write("rlc.eapcb.json", board());
    ada.ok(&["commit", "-m", "Board"]);
    ada.ok(&["push"]);
    let bo = world.clone("bo");
    let moved = BOARD.replacen("(at ", "(at 1", 1);
    ada.write("rlc.kicad_pcb", &moved);
    ada.ok(&["commit", "-m", "Move a part"]);
    ada.ok(&["undo"]);
    assert_eq!(ada.read("rlc.kicad_pcb"), moved);
    assert!(ada.ok(&["status"]).contains("M  rlc.kicad_pcb\n"));
    ada.ok(&["commit", "-m", "Move a part"]);
    ada.ok(&["push"]);
    let said = ada.ok(&["revert", "HEAD"]);
    assert!(said.ends_with("\nM  rlc.kicad_pcb\n"), "{said}");
    assert_eq!(ada.read("rlc.kicad_pcb"), BOARD);
    clean(&ada);
    ada.ok(&["push"]);
    bo.ok(&["pull"]);
    assert_eq!(bo.read("rlc.kicad_pcb"), BOARD);
    clean(&bo);
}

#[test]
fn a_hook_has_its_say_when_a_revision_is_reversed() {
    let (world, path) = World::new();
    let ada = world.at(&path);
    ada.save("amp.cir", "R1 in out 2k\n.end\n", "Heavier");
    let before = head(&ada);
    let hook = path.join(".git/hooks/commit-msg");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    let says = |lines: &str| {
        fs::write(&hook, format!("#!/bin/sh\n{lines}\n")).unwrap();
        fs::set_permissions(&hook, fs::Permissions::from_mode(0o755)).unwrap();
    };
    says("echo 'No ticket number.' >&2; exit 1");
    assert!(ada
        .bad(&["revert", "HEAD"], 1)
        .contains("No ticket number."));
    assert_eq!(
        (head(&ada), ada.read("amp.cir")),
        (before, "R1 in out 2k\n.end\n".into())
    );
    clean(&ada);
    says("echo 'Ticket: 7' >> \"$1\"");
    ada.ok(&["revert", "HEAD"]);
    assert!(ada.read("amp.cir").starts_with("R1 in out 1k\n"));
    assert!(ada.git(&["log", "-1", "--format=%B"]).contains("Ticket: 7"));
    clean(&ada);
}

#[test]
fn a_merge_says_whose_work_came_in() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let bo = world.clone("bo");
    bo.save("notes.md", "One\n", "First note");
    bo.save("more.md", "Two\n", "Second note");
    bo.ok(&["push"]);
    ada.save("README.md", "Amplifier, second try\n", "Title");
    ada.ok(&["pull", "--merge"]);
    let log = ada.git(&["log", "-1", "--format=%s%n%b"]);
    assert_eq!(
        log.trim(),
        "Combine with changes by bo\n- Second note\n- First note"
    );
    ada.ok(&["branch", "side"]);
    ada.save("README.md", "Amplifier, third try\n", "Title again");
    ada.ok(&["switch", "side"]);
    ada.save("side.md", "Side\n", "Aside");
    ada.ok(&["merge", "main"]);
    assert_eq!(
        ada.git(&["log", "-1", "--format=%s"]).trim(),
        "Merge main into side"
    );
}
