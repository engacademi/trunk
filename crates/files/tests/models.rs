//! 3D models as STEP files, with a stand-in for the 3D engine and, when it is at hand, with the real one.
mod common;
use common::{cad, choose, edit, files, imported, names, read, sha, BRACKET, SHAFT};
use serde_json::{json, Value};
#[cfg(unix)]
use std::path::PathBuf;
use std::{fs, sync::OnceLock};
use trunk_files::{Back, Choices, Files, Kind};

/// The bracket as SolidCraft 0.42.0 writes it, and that file read and saved again by OpenCascade 8, the kernel of
/// FreeCAD and KiCad.
const MADE: &str = include_str!("fixtures/bracket.step");
const RESAVED: &str = include_str!("fixtures/bracket.resaved.step");
/// Two brackets side by side, and the same design as an archive that SolidCraft saved.
const PAIR: &str = include_str!("fixtures/pair.step");
const PAIR_SAVED: &[u8] = include_bytes!("fixtures/pair.saved.sc");
const NAME: &str = "bracket.eacad.json";

fn step() -> Choices {
    Choices::default()
}
/// The design of the first model in a master.
fn model(master: &[u8]) -> Value {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let design = STANDARD.decode(read(master)["drawing"]["data"].as_str().unwrap());
    serde_json::from_str(read(&design.unwrap())["model"]["text"].as_str().unwrap()).unwrap()
}
/// The pair as SolidCraft imports it, with the second part at `x`.
fn pair(x: f64) -> String {
    let at = |x: f64| {
        json!([
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [x, 0.0, 0.0, 1.0]
        ])
    };
    let part = |id: u8, name: &str, parent: u8| json!({"id": id, "name": name, "parent": parent});
    let place = |id: u8, name: &str, x: f64| json!({"id": id + 1, "component": id, "parent": u8::from(id > 1), "name": format!("{name}:1"), "transform": at(x), "grounded": id == 1});
    json!({"format": "solidcraft/57", "name": "pair", "units": "mm", "params": [], "next_id": 8,
        "features": [{"id": 7, "name": "pair", "suppressed": false, "body_names": ["left", "right"], "component": 1, "inserted": true,
            "type": "import", "file": "pair.step", "step": PAIR, "components": [{"name": "pair", "transform": at(0.0), "children": [
                {"name": "left", "transform": at(0.0), "bodies": [0]}, {"name": "right", "transform": at(95.0), "bodies": [1]}]}]}],
        "components": [part(1, "pair", 0), part(3, "left", 1), part(5, "right", 1)],
        "occurrences": [place(1, "pair", 0.0), place(3, "left", 0.0), place(5, "right", x)],
        "body_components": {"left": 3, "right": 5}, "body_offsets": {"right": at(-95.0)}}).to_string()
}

#[test]
fn a_model_stays_a_solidcraft_design_until_the_engine_is_there() {
    let master = cad(None, Some(BRACKET));
    let written = files().write(NAME, &master, &step()).unwrap();
    assert_eq!(names(&written), ["bracket.sc"]);
    assert_eq!(written.files[0].bytes, BRACKET.as_bytes());
    assert_eq!(written.notes, ["bracket.step needs the 3D engine, which is not on this computer yet. bracket.sc is the 3D model with its editable steps."]);
    let downloads = files().engine_downloads();
    if let Some(last) = downloads.last() {
        // A small archive of Trunk's comes first where there is one, and the official one is always there.
        assert!(last
            .url
            .starts_with("https://github.com/tangency-labs/solidcraft/releases/download/v0.42.0/"));
        assert!(downloads.iter().all(|download| download.size <= last.size));
        assert!(files().needs_engine(NAME, &master, &step()));
    }
    // Nothing to convert.
    let drawing = cad(Some(("plate.dwg", b"AC1032")), None);
    for (master, choices) in [
        (&master, choose(Kind::Model, "sc")),
        (&master, choose(Kind::Model, "light")),
        (&cad(None, Some(&imported(SHAFT))), step()),
        (&drawing, step()),
        (&b"{}".to_vec(), step()),
    ] {
        assert!(!files().needs_engine(NAME, master, &choices));
    }
    assert!(!files().needs_engine("bracket.easim.json", &master, &step()));
}

#[test]
fn an_imported_step_file_is_given_back_as_it_came() {
    let master = cad(None, Some(&imported(SHAFT)));
    let written = files().write("shaft.eacad.json", &master, &step()).unwrap();
    assert_eq!(
        (
            names(&written),
            &written.files[0].bytes[..],
            written.files[0].back
        ),
        (vec!["shaft.step"], SHAFT.as_bytes(), Back::Exact)
    );
    let change = |now: &str| {
        edit(
            &files(),
            "shaft.eacad.json",
            &master,
            &step(),
            &[("shaft.step", Some(now.as_bytes()))],
        )
    };
    let longer = SHAFT.replace("100.", "120.");
    assert_ne!(longer, SHAFT);
    assert_eq!(
        change(&longer).unwrap().master,
        cad(None, Some(&imported(&longer)))
    );
    // The same data, saved at another time by a program with other line ends.
    let again = SHAFT
        .replacen("FILE_NAME('", "FILE_NAME('again ", 1)
        .replace(",#", ", #")
        .replace('\n', "\r\n");
    assert_ne!(again, SHAFT);
    assert_eq!(change(&again).unwrap().master, master);
    assert!(change(&SHAFT[..SHAFT.len() / 2])
        .unwrap_err()
        .message
        .contains("not a complete STEP file"));
}

#[test]
fn an_assembly_is_the_imported_file_until_a_part_is_moved() {
    let still = files()
        .write("pair.eacad.json", &cad(None, Some(&pair(95.0))), &step())
        .unwrap();
    assert_eq!(
        (names(&still), &still.files[0].bytes[..]),
        (vec!["pair.step"], PAIR.as_bytes())
    );
    let moved = files()
        .write("pair.eacad.json", &cad(None, Some(&pair(100.0))), &step())
        .unwrap();
    assert_eq!(
        names(&moved),
        ["pair.sc"],
        "the engine has to make this file"
    );
}

#[test]
fn solidcraft_saves_its_design_in_an_archive() {
    // Saved by SolidCraft 0.42.0 from the same design, without a change.
    let archive = include_bytes!("fixtures/bracket.saved.sc");
    let (master, sc) = (cad(None, Some(BRACKET)), choose(Kind::Model, "sc"));
    let change = |now: &[u8]| edit(&files(), NAME, &master, &sc, &[("bracket.sc", Some(now))]);
    assert_eq!(change(archive).unwrap().master, master);
    for cut in [10, 700, archive.len() - 1] {
        assert!(change(&archive[..cut]).is_err());
    }
    let mut damaged = archive.to_vec();
    damaged[400] ^= 1;
    assert!(change(&damaged).is_err());

    // An imported part lies beside the document there, and inside it in a design of the website.
    let back = change(PAIR_SAVED).unwrap();
    let now = model(&back.master);
    assert_eq!(now["features"][0]["step"], PAIR);
    assert_eq!(
        (now["features"][0].get("step_blob"), &now["name"]),
        (None, &json!("bracket.sc"))
    );
    let written = files().write(NAME, &back.master, &step()).unwrap();
    assert_eq!(
        (names(&written), &written.files[0].bytes[..]),
        (vec!["bracket.step"], PAIR.as_bytes())
    );
}

#[test]
fn a_model_whose_other_type_was_written_still_comes_back() {
    let master = cad(None, Some(BRACKET));
    let read_back = |name: &str, now: &str| {
        files().read_back(
            NAME,
            &master,
            &choose(Kind::Model, "stl"),
            &[(name.into(), Some(now.as_bytes().to_vec()))],
        )
    };
    let longer = BRACKET.replace("10 mm", "12 mm");
    assert_eq!(
        read_back("bracket.sc", &longer).unwrap().master,
        cad(None, Some(&longer))
    );
    let problem = read_back("bracket.step", RESAVED).unwrap_err();
    assert_eq!(problem.file.as_deref(), Some("bracket.step"));
    assert!(problem.message.contains("needs the 3D engine"), "{problem}");
}

/// The stand-in, once for all tests: a program that is still being written cannot be started.
#[cfg(unix)]
fn stand_in(name: &str) -> (Files, PathBuf) {
    static MADE_ONCE: OnceLock<PathBuf> = OnceLock::new();
    let program = MADE_ONCE.get_or_init(|| {
        let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("engine");
        fs::create_dir_all(&folder).unwrap();
        let program = folder.join("solidcraft-cli");
        fs::write(&program, include_str!("fixtures/engine.sh")).unwrap();
        fs::set_permissions(
            &program,
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        program
    });
    let cache = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    let folder = cache.join("solidcraft-0.42.0");
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    std::os::unix::fs::symlink(program, folder.join("solidcraft-cli")).unwrap();
    fs::write(folder.join("made.step"), MADE).unwrap();
    (Files::with_engine_in(&cache), folder)
}

#[test]
#[cfg(unix)]
fn a_designed_model_is_a_step_file() {
    let (files, _) = stand_in("designed");
    let master = cad(None, Some(BRACKET));
    assert!(!files.needs_engine(NAME, &master, &step()));
    let written = files.write(NAME, &master, &step()).unwrap();
    assert_eq!(
        (
            names(&written),
            &written.files[0].bytes[..],
            written.files[0].back
        ),
        (vec!["bracket.step"], MADE.as_bytes(), Back::Replaces)
    );
    assert!(written.notes.is_empty());

    let change = |now: &str| {
        edit(
            &files,
            NAME,
            &master,
            &step(),
            &[("bracket.step", Some(now.as_bytes()))],
        )
        .unwrap()
    };
    // The same data under another date, and the same shape in the words of another program.
    let again = change(
        &MADE
            .replacen("FILE_NAME('bracket.step'", "FILE_NAME('b.step'", 1)
            .replace('\n', "\r\n"),
    );
    assert_eq!(
        (again.master, again.notes, again.loses),
        (master.clone(), vec![], vec![])
    );
    let resaved = change(RESAVED);
    assert_eq!((&resaved.master, resaved.loses.len()), (&master, 0));
    assert_eq!(resaved.notes, ["bracket.step has the shape it had, so the 3D model keeps its editable steps. Other changes in that file, such as names and colours, are not taken over."]);

    // Another shape takes the place of the model, and whoever has the design next gets the very same file.
    let taller = RESAVED.replace("10.)", "12.)");
    assert_ne!(taller, RESAVED);
    let changed = change(&taller);
    assert_eq!(changed.loses, ["bracket.step takes the place of the 3D model. Its 2 editable steps stay in the version before."]);
    assert_eq!(model(&changed.master)["name"], "bracket.sc");
    let next = files.write(NAME, &changed.master, &step()).unwrap();
    assert_eq!(
        (names(&next), &next.files[0].bytes[..], next.files[0].back),
        (vec!["bracket.step"], taller.as_bytes(), Back::Exact)
    );
    let gone = edit(&files, NAME, &master, &step(), &[("bracket.step", None)]).unwrap_err();
    assert!(gone.message.contains("was deleted"), "{gone}");
}

#[test]
#[cfg(unix)]
fn a_copy_of_a_model_is_only_for_viewing() {
    let (files, _) = stand_in("copies");
    let (master, stl) = (cad(None, Some(BRACKET)), choose(Kind::Model, "stl"));
    let written = files.write(NAME, &master, &stl).unwrap();
    assert_eq!(
        (names(&written), written.files[0].back),
        (vec!["bracket.stl"], Back::Copy)
    );
    let back = edit(
        &files,
        NAME,
        &master,
        &stl,
        &[("bracket.stl", Some(b"solid"))],
    )
    .unwrap();
    assert_eq!((back.master, back.notes.len()), (master, 1));
}

/// What the desktop app shows of a model in a file of its own.
#[test]
#[cfg(unix)]
fn a_shape_can_be_shown_once_the_engine_is_here() {
    let (ready, _) = stand_in("shown");
    for (name, bytes) in [("arm.STEP", MADE), ("arm.stp", MADE), ("arm.sc", BRACKET)] {
        assert!(files().mesh(name, bytes.as_bytes()).is_none(), "{name}");
        let mesh = ready.mesh(name, bytes.as_bytes()).unwrap().unwrap();
        assert!(!mesh.is_empty(), "{name}");
    }
    for name in ["arm.stl", "arm.kicad_pcb", "step"] {
        assert!(ready.mesh(name, b"solid").is_none(), "{name}");
    }
}

/// The engine also runs lists of commands, and those could name other files of this computer.
#[test]
#[cfg(unix)]
fn the_engine_is_only_given_designs() {
    let (files, folder) = stand_in("commands");
    let commands = r#"[{"command": "file.export", "path": "/tmp/stolen.step"}]"#;
    let written = files
        .write(NAME, &cad(None, Some(commands)), &step())
        .unwrap();
    assert_eq!(
        (names(&written), written.notes.len()),
        (vec!["bracket.sc"], 1)
    );
    assert!(
        !folder.join("given.json").exists(),
        "the engine was not asked"
    );

    let mut mixed: Value = serde_json::from_str(BRACKET).unwrap();
    mixed["commands"] = serde_json::from_str(commands).unwrap();
    // A second meaning that only another reader of JSON would see.
    let twice = mixed
        .to_string()
        .replacen('{', r#"{"format": "commands/1", "#, 1);
    files
        .write(NAME, &cad(None, Some(&twice)), &step())
        .unwrap();
    let given = fs::read_to_string(folder.join("given.json")).unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(&given).unwrap(),
        serde_json::from_str::<Value>(BRACKET).unwrap()
    );
    assert!(!given.contains("commands"));
}

/// SolidCraft's own program from its official archive, which `TRUNK_ENGINE` names.
fn real() -> &'static Files {
    static FILES: OnceLock<Files> = OnceLock::new();
    FILES.get_or_init(|| {
        let files = Files::with_engine_in(concat!(env!("CARGO_TARGET_TMPDIR"), "/real"));
        if files.needs_engine(NAME, &cad(None, Some(BRACKET)), &step()) {
            let archive = std::env::var_os("TRUNK_ENGINE")
                .expect("TRUNK_ENGINE names the archive of the 3D engine");
            files
                .install_engine(&mut fs::File::open(archive).unwrap())
                .unwrap();
        }
        files
    })
}

#[test]
#[ignore = "needs the 3D engine: set TRUNK_ENGINE to one of its archives"]
fn the_real_engine_writes_every_type_the_same_each_time() {
    let master = cad(None, Some(BRACKET));
    let make = |id: &str| {
        real()
            .write(NAME, &master, &choose(Kind::Model, id))
            .unwrap()
    };
    assert_eq!(make("step").files[0].bytes, MADE.as_bytes());
    for (id, start) in [
        ("stl", &b""[..]),
        ("3mf", b"PK\x03\x04"),
        ("obj", b""),
        ("glb", b"glTF"),
    ] {
        let made = make(id);
        assert_eq!(
            (names(&made), &made.notes),
            (vec![&*format!("bracket.{id}")], &vec![])
        );
        assert!(
            made.files[0].bytes.starts_with(start) && made.files[0].bytes.len() > 1000,
            "{id}"
        );
        assert_eq!(
            sha(&made.files[0].bytes),
            sha(&make(id).files[0].bytes),
            "{id}"
        );
    }
}

#[test]
#[ignore = "needs the 3D engine: set TRUNK_ENGINE to one of its archives"]
fn the_real_engine_tells_a_changed_shape_from_a_file_saved_again() {
    let master = cad(None, Some(BRACKET));
    let change = |now: &[u8]| {
        edit(
            real(),
            NAME,
            &master,
            &step(),
            &[("bracket.step", Some(now))],
        )
        .unwrap()
    };
    let resaved = change(RESAVED.as_bytes());
    assert_eq!(
        (&resaved.master, resaved.notes.len(), resaved.loses.len()),
        (&master, 1, 0)
    );

    let taller = cad(None, Some(&BRACKET.replace("10 mm", "12 mm")));
    let taller = real()
        .write(NAME, &taller, &step())
        .unwrap()
        .files
        .remove(0)
        .bytes;
    let changed = change(&taller);
    assert_eq!(changed.loses.len(), 1);
    let next = real().write(NAME, &changed.master, &step()).unwrap();
    assert_eq!(
        (names(&next), next.files[0].back),
        (vec!["bracket.step"], Back::Exact)
    );
    assert_eq!(next.files[0].bytes, taller);

    // A part that was moved in an assembly has the corners and the volume it had.
    let two = cad(None, Some(&pair(100.0)));
    let made = real()
        .write("pair.eacad.json", &two, &step())
        .unwrap()
        .files
        .remove(0);
    assert_eq!(
        (made.name.as_str(), made.back),
        ("pair.step", Back::Replaces)
    );
    let made = String::from_utf8(made.bytes).unwrap();
    let moved = made.replace("(100.0,0.0,0.0)", "(110.0,0.0,0.0)");
    assert_ne!(moved, made);
    let back = edit(
        real(),
        "pair.eacad.json",
        &two,
        &step(),
        &[("pair.step", Some(moved.as_bytes()))],
    )
    .unwrap();
    assert_eq!(back.loses.len(), 1);

    let problem = edit(
        real(),
        NAME,
        &master,
        &step(),
        &[(
            "bracket.step",
            Some(b"ISO-10303-21;\nHEADER;\nENDSEC;\nDATA;\nENDSEC;\nEND-ISO-10303-21;\n"),
        )],
    )
    .unwrap_err();
    assert_eq!(problem.file.as_deref(), Some("bracket.step"), "{problem}");
}
