//! What the desktop app asks of the library, beyond what the commands ask.
#![cfg(all(unix, feature = "development-api"))]
mod support;
use serde_json::json;
use std::{fs, path::Path};
use support::world::World;
use trunk::{
    cloud::{Changed, Difference, Which},
    sync::{self, What},
    working_files::Take,
    Kind, Project, Session, Task,
};

const BOARD: &str = include_str!("../crates/files/tests/fixtures/rlc.kicad_pcb");
const SOURCE: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\neight\n";

fn board() -> String {
    json!({"format": "engacademi.pcb.project.v1", "design": {"title": "RLC"}, "document": {"format": "engacademi.kicad.document.v1",
        "board": BOARD, "project": "{\"net_settings\":{}}", "rules": null, "bindings": {}, "components": [], "circuitHash": null}})
    .to_string()
}
fn session(world: &World) -> Session {
    std::env::set_var("TRUNK_TOKEN", support::TOKEN);
    std::env::set_var("TRUNK_API_URL", &world.service.address);
    Session::restore().unwrap()
}
fn text(project: &Project, path: &str, which: Which) -> Option<String> {
    let bytes = project.contents(Path::new(path), which).unwrap();
    bytes.map(|b| String::from_utf8(b).unwrap())
}

/// One world for all of it, because the session comes from this process's environment.
#[test]
fn both_sides_of_a_project_and_what_a_person_decides() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    for name in ["apart.c", "same.c", "notes.md", "gone.c"] {
        ada.write(name, SOURCE);
    }
    ada.write("rlc.eapcb.json", board());
    ada.ok(&["commit", "-m", "Files that two people edit"]);
    ada.ok(&["push"]);
    let bo = world.clone("bo");
    let (session, quiet) = (session(&world), Task::quiet());
    let project = Project::open(&bo.1).unwrap();
    assert_eq!(
        project.identity(),
        Some(("bo".into(), "copy@example.org".into()))
    );
    assert!(
        project.can_undo().unwrap().is_none(),
        "the cloud has everything"
    );
    let parted = project.log(None, 1).unwrap().remove(0).commit;

    // Ada pushes changes. Bo has others: one commit, and edits that are not committed.
    ada.write("apart.c", SOURCE.replace("one", "1"));
    ada.write("same.c", SOURCE.replace("one", "Ada"));
    ada.write("notes.md", SOURCE.replace("one", "Ada"));
    ada.write("gone.c", SOURCE.replace("one", "Ada"));
    ada.ok(&["commit", "-m", "Ada's lines"]);
    ada.ok(&["push"]);
    bo.write("apart.c", SOURCE.replace("eight", "8"));
    bo.write("same.c", SOURCE.replace("one", "Bo"));
    bo.write("notes.md", SOURCE.replace("one", "Bo"));
    fs::remove_file(bo.1.join("gone.c")).unwrap();
    bo.ok(&["commit", "-m", "Bo's lines"]);
    let moved = BOARD.replacen("(at ", "(at 2", 1);
    bo.write("rlc.kicad_pcb", &moved);

    // Whether two versions fit together is known before anybody pulls, and so is the version that both began with.
    trunk::cloud::refresh(&project, Ok(&session), &quiet).unwrap();
    let beside = project.beside_cloud().unwrap();
    assert_eq!(
        (beside.role.as_str(), beside.base.as_deref()),
        ("editor", Some(parted.as_str()))
    );
    let file = |name: &str| -> Difference {
        beside
            .files
            .iter()
            .find(|f| f.path == Path::new(name))
            .unwrap()
            .clone()
    };
    assert_eq!(
        ["apart.c", "same.c", "notes.md", "gone.c", "rlc.kicad_pcb"]
            .map(|name| (file(name).changed, file(name).combines)),
        [
            (Changed::Both, Some(true)),
            (Changed::Both, Some(false)),
            (Changed::Both, Some(false)),
            (Changed::Both, Some(false)),
            (Changed::Here, None)
        ]
    );
    assert_eq!(
        text(&project, "same.c", Which::Before).as_deref(),
        Some(SOURCE)
    );
    assert_eq!(text(&project, "gone.c", Which::Working), None);
    // A design has one file in Git, and that one has the edit too, although nobody committed it.
    assert_eq!(
        text(&project, "rlc.kicad_pcb", Which::Before).as_deref(),
        Some(BOARD)
    );
    let now: serde_json::Value =
        serde_json::from_str(&text(&project, "rlc.eapcb.json", Which::Working).unwrap()).unwrap();
    assert_eq!(now["document"]["board"], moved);
    let before: serde_json::Value =
        serde_json::from_str(&text(&project, "rlc.eapcb.json", Which::Committed).unwrap()).unwrap();
    assert_eq!(before["document"]["board"], BOARD);

    // The last commit can be taken back while nobody else has it.
    bo.ok(&["commit", "-m", "Moved a part"]);
    assert_eq!(project.can_undo().unwrap().unwrap().subject, "Moved a part");

    // Both versions of ordinary files stay, the cloud's under a name that is free. Where Bo deleted the file, Ada's is all there is.
    bo.write("same (cloud).c", "something else\n");
    bo.ok(&["commit", "-m", "A name that is taken"]);
    let stopped = sync::pull(&project, &session, true, &quiet).unwrap_err();
    assert_eq!(stopped.kind(), Kind::Conflict, "{stopped}");
    assert!(
        project.can_undo().unwrap().is_none(),
        "a merge is not finished"
    );
    let open: Vec<_> = project
        .conflicts()
        .unwrap()
        .into_iter()
        .map(|f| f.path)
        .collect();
    assert_eq!(open.len(), 3, "{open:?}");
    project.resolve(&open, Take::Both).unwrap();
    project.finish_merge().unwrap();
    assert_eq!(
        [
            "same.c",
            "same (cloud).c",
            "same (cloud 2).c",
            "notes.md",
            "notes (cloud).md",
            "gone.c"
        ]
        .map(|name| bo.read(name).lines().next().unwrap().to_owned()),
        ["Bo", "something else", "Ada", "Bo", "Ada", "Ada"]
    );
    assert!(!bo.1.join("gone (cloud).c").exists());
    assert_eq!(bo.git(&["status", "--short"]), "");
    sync::push(&project, &session, What::Branch(None), false, &quiet).unwrap();
    assert!(project.can_undo().unwrap().is_none());

    // A merge that nobody has yet is taken back only while no edit would be lost with it.
    ada.ok(&["pull"]);
    ada.save("notes.md", "Ada again\n", "Ada's next line");
    ada.ok(&["push"]);
    bo.save("apart.c", "Bo again\n", "Bo's next line");
    sync::pull(&project, &session, true, &quiet).unwrap();
    assert!(project.can_undo().unwrap().is_some());
    bo.write("apart.c", "an edit\n");
    assert!(project.can_undo().unwrap().is_none());
}

/// Somebody starts to edit and only then thinks of a branch for it.
#[test]
fn edits_come_along_to_a_branch_that_ends_at_the_same_revision() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let (project, quiet) = (Project::open(&ada.1).unwrap(), Task::quiet());
    ada.write("amp.cir", "R1 in out 2k\n.end\n");
    ada.write("new.txt", "new\n");
    ada.ok(&["add", "new.txt"]);
    let before = ada.git(&["status", "--short"]);
    project.create_branch("idea", None).unwrap();
    project.switch("idea", &quiet).unwrap();
    assert_eq!(project.current_branch().unwrap().as_deref(), Some("idea"));
    assert_eq!(ada.git(&["status", "--short"]), before);
    assert_eq!(ada.read("amp.cir"), "R1 in out 2k\n.end\n");
    // From here on the two differ, and an edit would be in the way.
    ada.ok(&["commit", "-m", "An idea"]);
    ada.write("amp.cir", "R1 in out 3k\n.end\n");
    let refused = project.switch("main", &quiet).unwrap_err();
    assert_eq!(
        (refused.kind(), refused.files()),
        (Kind::Conflict, &["amp.cir".to_owned()][..]),
        "{refused}"
    );
}

#[test]
fn the_history_of_one_file_goes_through_renames_and_leaves_out_the_rest() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let project = Project::open(&ada.1).unwrap();
    ada.save("motor.c", SOURCE, "The motor");
    ada.save("other.c", "other\n", "Something else");
    ada.ok(&["branch", "idea"]);
    ada.save("motor.c", &SOURCE.replace("one", "1"), "Faster");
    fs::create_dir(ada.1.join("firmware")).unwrap();
    fs::rename(ada.1.join("motor.c"), ada.1.join("firmware/drive.c")).unwrap();
    ada.ok(&["commit", "-m", "A folder for the firmware"]);
    ada.save("firmware/drive.c", &SOURCE.replace("one", "I"), "Slower");
    ada.ok(&["switch", "idea"]);
    ada.save("other.c", "an idea\n", "An idea about the other file");
    ada.ok(&["switch", "main"]);
    ada.ok(&["merge", "idea"]);

    let said = |path: &str, limit| -> Vec<(String, String)> {
        let found = project.log_file(None, Path::new(path), limit).unwrap();
        found
            .into_iter()
            .map(|(r, then)| (r.subject, then.to_str().unwrap().to_owned()))
            .collect()
    };
    let line = |subject: &str, path: &str| (subject.to_owned(), path.to_owned());
    assert_eq!(
        said("firmware/drive.c", 10),
        [
            line("Slower", "firmware/drive.c"),
            line("A folder for the firmware", "firmware/drive.c"),
            line("Faster", "motor.c"),
            line("The motor", "motor.c")
        ]
    );
    assert_eq!(said("firmware/drive.c", 1).len(), 1);
    // A deleted file still has a history, and a file that never was has none.
    assert_eq!(said("motor.c", 10)[0].0, "A folder for the firmware");
    assert!(said("nothing.c", 10).is_empty());
    assert_eq!(
        said("other.c", 10).len(),
        2,
        "the merge itself changed nothing in it"
    );
}
