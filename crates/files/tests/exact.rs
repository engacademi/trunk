//! Boards, drawings, models and sources leave a design and come back without a byte changed.
mod common;
use base64::{engine::general_purpose::STANDARD, Engine};
use common::{cad, checkpoint, choose, files, imported, names, read, sha, BRACKET, SHAFT};
use serde_json::{json, Value};
use trunk_files::{belongs, is_master, Back, Back2, Choices, Kind, Problem, Written};

const BOARD: &str = include_str!("fixtures/rlc.kicad_pcb");
/// The same board and a project with two settings, opened and saved in KiCad 10.
const SAVED_BOARD: &str = include_str!("fixtures/rlc.saved.kicad_pcb");
const SAVED_PROJECT: &str = include_str!("fixtures/rlc.saved.kicad_pro");
const PROJECT: &str = r#"{"net_settings":{"classes":[{"name":"Default","clearance":0.3,"track_width":0.25}]},"text_variables":{"REV":"B"}}"#;
const PLATE: &str = include_str!("fixtures/plate.dxf");
const LOGIC: &[u8] = include_bytes!("fixtures/clocked-register.easim.json");
const CHIP: &[u8] = include_bytes!("fixtures/attiny-follower.easim.json");

fn board(project: &str, rules: Option<&str>, extra: Value) -> Vec<u8> {
    let mut document = json!({"format": "engacademi.kicad.document.v1", "board": BOARD, "project": project, "rules": rules,
        "bindings": {"r1": {"id": "x", "footprint": "R", "pins": {}}}, "components": [], "circuitHash": null});
    for (key, value) in extra.as_object().unwrap() {
        document[key] = value.clone();
    }
    json!({"format": "engacademi.pcb.project.v1", "design": {"title": "RLC"}, "document": document})
        .to_string()
        .into_bytes()
}
fn simulation(design: Value) -> Vec<u8> {
    let mut file: Value = serde_json::from_slice(LOGIC).unwrap();
    file["designSha256"] = sha(design.to_string().as_bytes()).into();
    file["design"] = design;
    serde_json::to_vec_pretty(&file).unwrap()
}
fn sources(files: Value) -> Value {
    json!({"schemaVersion": 1, "id": "portable-design", "title": "x", "nodes": [], "edges": [], "industry": {"version": 1, "files": files}})
}

fn write(name: &str, master: &[u8]) -> Written {
    files().write(name, master, &Choices::default()).unwrap()
}
fn edit(
    name: &str,
    master: &[u8],
    choices: &Choices,
    changes: &[(&str, Option<&[u8]>)],
) -> Result<Back2, Problem> {
    common::edit(&files(), name, master, choices, changes)
}
fn change(name: &str, master: &[u8], file: &str, now: &[u8]) -> Vec<u8> {
    edit(name, master, &Choices::default(), &[(file, Some(now))])
        .unwrap()
        .master
}
#[test]
fn every_form_returns_the_same_bytes_when_nothing_changed() {
    let forms = [
        (
            "b.eapcb.json",
            board(PROJECT, Some("(version 1)\n"), json!({})),
        ),
        ("p.eacad.json", checkpoint("plate.dxf", PLATE.as_bytes())),
        (
            "m.eacad.json",
            cad(Some(("plate.DXF", PLATE.as_bytes())), Some(BRACKET)),
        ),
        ("i.eacad.json", cad(None, Some(&imported(SHAFT)))),
        ("logic.easim.json", LOGIC.to_vec()),
        ("chip.easim.json", CHIP.to_vec()),
        ("damaged.easim.json", b"{\"format\":".to_vec()),
        (
            "study.studies.json",
            b"{\"hash\":\"\",\"content\":{}}".to_vec(),
        ),
    ];
    for (name, master) in &forms {
        for light in [false, true] {
            let mut choices = Choices::default();
            if light {
                Kind::ALL
                    .into_iter()
                    .for_each(|kind| choices.set(kind, "light").unwrap());
            }
            assert!(is_master(name));
            let first = files().write(name, master, &choices).unwrap();
            assert_eq!(first, files().write(name, master, &choices).unwrap());
            if light {
                assert_eq!(
                    (names(&first), &first.files[0].bytes),
                    (vec![*name], master)
                );
            }
            assert_eq!(
                edit(name, master, &choices, &[]).unwrap(),
                Back2 {
                    master: master.clone(),
                    ..Back2::default()
                },
                "{name}"
            );
        }
    }
}

#[test]
fn a_board_is_a_kicad_project_named_after_its_design() {
    let project = r#"{"meta":{"filename":"old.kicad_pro","version":3},"schematic":{"top_level_sheets":[{"filename":"board.kicad_sch","name":"Root"}]}}"#;
    let master = board(project, Some("(version 1)"), json!({}));
    let written = write("Größe 'A' 2.eapcb.json", &master);
    assert_eq!(
        names(&written),
        [
            "Größe 'A' 2.kicad_pcb",
            "Größe 'A' 2.kicad_pro",
            "Größe 'A' 2.kicad_dru"
        ]
    );
    assert_eq!(written.files[0].bytes, BOARD.as_bytes());
    assert_eq!(
        String::from_utf8_lossy(&written.files[1].bytes),
        project
            .replace("old.kicad_pro", "Größe 'A' 2.kicad_pro")
            .replace("board.kicad_sch", "Größe 'A' 2.kicad_sch")
    );
    assert_eq!(written.kinds, [Kind::Board]);
}

#[test]
fn saving_a_board_in_kicad_without_a_change_is_no_change() {
    let master = board(PROJECT, None, json!({}));
    let saved: [(&str, Option<&[u8]>); 2] = [
        ("amp.kicad_pcb", Some(SAVED_BOARD.as_bytes())),
        ("amp.kicad_pro", Some(SAVED_PROJECT.as_bytes())),
    ];
    assert_eq!(
        edit("amp.eapcb.json", &master, &Choices::default(), &saved)
            .unwrap()
            .master,
        master
    );
    let windows = SAVED_BOARD.replace('\n', "\r\n");
    assert_eq!(
        change(
            "amp.eapcb.json",
            &master,
            "amp.kicad_pcb",
            windows.as_bytes()
        ),
        master
    );
}

#[test]
fn an_edited_board_changes_only_what_was_edited() {
    let master = board(PROJECT, None, json!({}));
    let moved = SAVED_BOARD.replacen("(at ", "(at 1", 1);
    let after = read(&change(
        "amp.eapcb.json",
        &master,
        "amp.kicad_pcb",
        moved.replace('\n', "\r\n").as_bytes(),
    ));
    let mut expected = read(&master);
    expected["document"]["board"] = moved.into();
    assert_eq!(after, expected);

    let wider = SAVED_PROJECT.replace("\"track_width\": 0.25", "\"track_width\": 0.5");
    assert_ne!(wider, SAVED_PROJECT);
    let after = read(&change(
        "amp.eapcb.json",
        &master,
        "amp.kicad_pro",
        wider.as_bytes(),
    ));
    let project: Value =
        serde_json::from_str(after["document"]["project"].as_str().unwrap()).unwrap();
    assert_eq!(project["net_settings"]["classes"][0]["track_width"], 0.5);
    assert_eq!(
        project["meta"]["filename"], "board.kicad_pro",
        "the name on this computer stays here"
    );

    // KiCad makes the rules file when somebody writes the first rule. It is new, and it belongs to the board.
    assert!(belongs("amp.eapcb.json", "amp.kicad_dru"));
    let after = change(
        "amp.eapcb.json",
        &master,
        "amp.kicad_dru",
        b"(version 1)\n(rule a)\n",
    );
    assert_eq!(read(&after)["document"]["rules"], "(version 1)\n(rule a)\n");
    let gone = edit(
        "amp.eapcb.json",
        &after,
        &Choices::default(),
        &[("amp.kicad_dru", None), ("amp.kicad_pro", None)],
    )
    .unwrap();
    assert_eq!(gone.master, master);
}

#[test]
fn a_board_that_cannot_come_back_stops_with_a_reason() {
    let master = board(PROJECT, None, json!({}));
    let cases: [(&str, Option<&[u8]>, &str); 5] = [
        (
            "amp.kicad_pcb",
            Some(&BOARD.as_bytes()[..9000]),
            "amp.kicad_pcb is not a complete KiCad board.",
        ),
        (
            "amp.kicad_pcb",
            Some(b"\xff\xfe"),
            "amp.kicad_pcb is not a text file any more.",
        ),
        (
            "amp.kicad_pcb",
            Some(b"(kicad_sch (version 1))"),
            "amp.kicad_pcb is not a complete KiCad board.",
        ),
        (
            "amp.kicad_pro",
            Some(b"{\"a\":"),
            "amp.kicad_pro is not a complete KiCad project.",
        ),
        (
            "amp.kicad_pcb",
            None,
            "amp.kicad_pcb was deleted, but its design is still here.",
        ),
    ];
    for (file, now, why) in cases {
        let problem = edit(
            "amp.eapcb.json",
            &master,
            &Choices::default(),
            &[(file, now)],
        )
        .unwrap_err();
        assert!(problem.message.starts_with(why), "{problem}");
        assert_eq!(problem.file.as_deref(), Some(file));
    }
    let huge = format!("(kicad_pcb (gr_text \"{}\"))", "x".repeat(8 << 20));
    let problem = edit(
        "amp.eapcb.json",
        &master,
        &Choices::default(),
        &[("amp.kicad_pcb", Some(huge.as_bytes()))],
    )
    .unwrap_err();
    assert!(problem.message.contains("too large"), "{problem}");
}

#[test]
fn an_imported_kicad_project_keeps_its_files_in_a_folder() {
    let encode = |text: &str| STANDARD.encode(text);
    let archive = json!({"archiveFiles": {"boardPath": "hw/fc.kicad_pcb", "projectPath": "hw/fc.kicad_pro", "rulesPath": "hw/fc.kicad_dru",
        "files": {"hw/fc.kicad_sch": encode("(kicad_sch)"), "hw/power.kicad_sch": encode("(kicad_sch 2)"), "docs/aux.txt": encode("read me")}}});
    let master = board(PROJECT, None, archive);
    let written = write("esc.eapcb.json", &master);
    assert_eq!(
        names(&written),
        [
            "esc/hw/esc.kicad_pcb",
            "esc/hw/esc.kicad_pro",
            "esc/hw/esc.kicad_sch",
            "esc/hw/power.kicad_sch",
            "esc/docs/aux_.txt"
        ]
    );
    let back = edit(
        "esc.eapcb.json",
        &master,
        &Choices::default(),
        &[
            ("esc/hw/power.kicad_sch", Some(b"(kicad_sch 3)")),
            ("esc/docs/aux_.txt", None),
            ("esc/hw/motor.kicad_sch", Some(b"(kicad_sch 4)")),
        ],
    )
    .unwrap();
    assert_eq!(back.absorbed, ["esc/hw/motor.kicad_sch"]);
    let files = read(&back.master)["document"]["archiveFiles"]["files"].clone();
    assert_eq!(
        files,
        json!({"hw/fc.kicad_sch": encode("(kicad_sch)"), "hw/power.kicad_sch": encode("(kicad_sch 3)"), "hw/motor.kicad_sch": encode("(kicad_sch 4)")})
    );
}

#[test]
fn a_board_finds_its_models_under_its_own_name() {
    let model = "ISO-10303-21;\nEND-ISO-10303-21;\n";
    let (digest, footprint) = (sha(model.as_bytes()), "(footprint \"X\")");
    let project = json!({"engacademi_footprint_assets": {sha(footprint.as_bytes()): {"source": footprint, "models": {"m": {"sha256": digest, "format": "step", "source": model}}}}});
    let mut master = read(&board(&project.to_string(), None, json!({})));
    let text = BOARD.replacen(
        "(footprint",
        &format!("(footprint (model \"${{KIPRJMOD}}/EngAcademiModels/{digest}.step\")"),
        1,
    );
    master["document"]["board"] = text.clone().into();
    let master = master.to_string().into_bytes();
    let written = write("amp 2.eapcb.json", &master);
    let local = format!("amp 2/EngAcademiModels/{digest}.step");
    let found = written
        .files
        .iter()
        .find(|file| file.name == local)
        .unwrap();
    assert_eq!(
        (&found.bytes[..], found.back),
        (model.as_bytes(), Back::Copy)
    );
    let shown = String::from_utf8(written.files[0].bytes.clone()).unwrap();
    assert!(shown.contains(&format!("${{KIPRJMOD}}/{local}")));
    let moved = shown.replacen("(thickness 1.6)", "(thickness 1.2)", 1);
    let after = read(&change(
        "amp 2.eapcb.json",
        &master,
        "amp 2.kicad_pcb",
        moved.as_bytes(),
    ));
    assert_eq!(
        after["document"]["board"],
        text.replacen("(thickness 1.6)", "(thickness 1.2)", 1)
    );
    let back = edit(
        "amp 2.eapcb.json",
        &master,
        &Choices::default(),
        &[(&local, Some(b"changed"))],
    )
    .unwrap();
    assert_eq!(back.master, master);
    assert!(
        back.notes[0].contains("made for viewing"),
        "{:?}",
        back.notes
    );
}

#[test]
fn a_drawing_leaves_and_returns_as_it_was_saved() {
    let master = checkpoint("plate.dxf", PLATE.as_bytes());
    let written = write("plate.eacad.json", &master);
    assert_eq!(
        (names(&written), &written.files[0].bytes[..]),
        (vec!["plate.dxf"], PLATE.as_bytes())
    );
    let again = PLATE
        .replace('\n', "\r\n")
        .replace("\r\n8\r\n", "\r\n5\r\n2F\r\n8\r\n");
    assert_ne!(again, PLATE);
    assert_eq!(
        change("plate.eacad.json", &master, "plate.dxf", again.as_bytes()),
        master,
        "new object numbers are no change"
    );
    let metres = PLATE.replacen("$INSUNITS\n70\n4", "$INSUNITS\n70\n6", 1);
    assert_eq!(
        read(&change(
            "plate.eacad.json",
            &master,
            "plate.dxf",
            metres.as_bytes()
        ))["sha256"],
        sha(metres.as_bytes())
    );
    let now = PLATE.replacen(
        "ENTITIES",
        "ENTITIES\n0\nCIRCLE\n8\n0\n10\n5\n20\n5\n40\n1",
        1,
    );
    let after = read(&change(
        "plate.eacad.json",
        &master,
        "plate.dxf",
        now.as_bytes(),
    ));
    assert_eq!(after["drawing"]["data"], STANDARD.encode(&now));
    assert_eq!(after["sha256"], sha(now.as_bytes()));
    let cut = &now.as_bytes()[..now.len() / 2];
    let problem = edit(
        "plate.eacad.json",
        &master,
        &Choices::default(),
        &[("plate.dxf", Some(cut))],
    )
    .unwrap_err();
    assert_eq!(problem.message, "plate.dxf is not a complete drawing.");
}

#[test]
fn a_drawing_and_a_model_share_one_design() {
    let dwg = b"AC1032\0\0binary \xff\0";
    let master = cad(Some(("plate.dwg", dwg)), Some(BRACKET));
    let choices = choose(Kind::Model, "sc");
    let written = files().write("part.eacad.json", &master, &choices).unwrap();
    assert_eq!(
        (names(&written), written.kinds.clone()),
        (
            vec!["part.dwg", "part.sc"],
            vec![Kind::Drawing, Kind::Model]
        )
    );
    let (longer, drawn) = (BRACKET.replace("10 mm", "12 mm"), b"AC1032\0\0other");
    assert_ne!(longer, BRACKET);
    let back = edit(
        "part.eacad.json",
        &master,
        &choices,
        &[
            ("part.sc", Some(longer.as_bytes())),
            ("part.dwg", Some(drawn)),
        ],
    )
    .unwrap();
    assert_eq!(back.master, cad(Some(("plate.dwg", drawn)), Some(&longer)));
    let huge = [&b"AC1032"[..], &[1; 3 << 20]].concat();
    let problem = edit(
        "part.eacad.json",
        &master,
        &choices,
        &[("part.dwg", Some(&huge))],
    )
    .unwrap_err();
    assert!(problem.message.contains("up to 3 MB"), "{problem}");
}

#[test]
fn sources_go_to_a_folder_and_one_source_beside_the_design() {
    let written = write("clocked.easim.json", LOGIC);
    assert_eq!(
        names(&written),
        ["clocked/logic_circuit.sv", "clocked/generated_stimulus.sv"]
    );
    let text = String::from_utf8(written.files[0].bytes.clone()).unwrap();
    let now = text.replace("logic_circuit", "logic_circuit /* ünïcode \"quoted\" */");
    let after = change(
        "clocked.easim.json",
        LOGIC,
        "clocked/logic_circuit.sv",
        now.as_bytes(),
    );
    let (was, is) = (read(LOGIC), read(&after));
    assert_eq!(is["design"]["digital"]["sourceFiles"][0]["text"], now);
    assert_eq!(
        is["design"]["digital"]["sourceFiles"][1],
        was["design"]["digital"]["sourceFiles"][1]
    );
    assert_eq!(is["designSha256"], sha(is["design"].to_string().as_bytes()));
    // Only two lines of the file differ: the source and the checksum.
    let lines = |bytes: &[u8]| {
        String::from_utf8_lossy(bytes)
            .lines()
            .map(str::to_string)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        lines(LOGIC)
            .iter()
            .zip(&lines(&after))
            .filter(|(a, b)| a != b)
            .count(),
        2
    );

    let one = simulation(sources(
        json!([{"path": "exercise/rtl/top.vhd", "encoding": "utf8", "content": "entity a"}]),
    ));
    let written = write("top level.easim.json", &one);
    assert_eq!(
        (names(&written), written.kinds.clone()),
        (vec!["top level.vhd"], vec![Kind::Code])
    );
}

#[test]
fn an_imported_project_gains_loses_and_changes_files() {
    let files = json!([
        {"path": "rtl/top.v", "encoding": "utf8", "content": "module top;\nendmodule\n"},
        {"path": "rtl/old.v", "encoding": "utf8", "content": "module old;\nendmodule\n"},
        {"path": "wave.png", "encoding": "base64", "content": STANDARD.encode([0u8, 255, 1])},
    ]);
    let master = simulation(sources(files));
    let back = edit(
        "lab.easim.json",
        &master,
        &Choices::default(),
        &[
            (
                "lab/rtl/top.v",
                Some(b"module top;\r\n  wire a;\r\nendmodule\r\n"),
            ),
            ("lab/rtl/old.v", None),
            ("lab/rtl/new.v", Some(b"module new;")),
            ("lab.log", Some(b"not part of it")),
        ],
    )
    .unwrap();
    assert_eq!(back.absorbed, ["lab/rtl/new.v"]);
    assert_eq!(
        back.master,
        simulation(sources(json!([
            {"path": "rtl/top.v", "encoding": "utf8", "content": "module top;\n  wire a;\nendmodule\n"},
            {"path": "wave.png", "encoding": "base64", "content": STANDARD.encode([0u8, 255, 1])},
            {"path": "rtl/new.v", "encoding": "utf8", "content": "module new;"},
        ])))
    );
    let same = change(
        "lab.easim.json",
        &master,
        "lab/rtl/top.v",
        b"module top;\r\nendmodule\r\n",
    );
    assert_eq!(same, master, "Windows line ends alone are no change");
    let big = "x".repeat(3 << 20);
    let problem = edit(
        "lab.easim.json",
        &master,
        &Choices::default(),
        &[("lab/rtl/top.v", Some(big.as_bytes()))],
    )
    .unwrap_err();
    assert!(problem.message.contains("up to 3 MB"), "{problem}");
}

#[test]
fn a_program_inside_a_chip_is_a_file() {
    let written = write("follower.easim.json", CHIP);
    let program = written
        .files
        .iter()
        .find(|file| file.name == "follower.c")
        .unwrap();
    let text = String::from_utf8(program.bytes.clone()).unwrap();
    let now = text.replace("while(1)", "for(;;)");
    assert_ne!(now, text);
    let after = read(&change(
        "follower.easim.json",
        CHIP,
        "follower.c",
        now.as_bytes(),
    ));
    let binding = &after["design"]["nodes"][0]["params"]["definition"]["kicad"]["simulation"];
    let source = binding["modelSource"].as_str().unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(source).unwrap()["firmware"]["content"],
        now
    );
    assert_eq!(binding["modelHash"], sha(source.as_bytes()));
    assert_eq!(
        after["designSha256"],
        sha(after["design"].to_string().as_bytes())
    );
}

#[test]
fn the_eng_academi_file_can_be_edited_but_not_together_with_its_files() {
    let master = cad(Some(("plate.dxf", PLATE.as_bytes())), Some(BRACKET));
    let choices = choose(Kind::Drawing, "light");
    let mut both = choices.clone();
    both.set(Kind::Model, "sc").unwrap();
    let other = cad(Some(("plate.dxf", b"0\nEOF\n")), Some(BRACKET));
    let written = files().write("p.eacad.json", &master, &both).unwrap();
    assert_eq!(names(&written), ["p.sc", "p.eacad.json"]);
    assert_eq!(
        edit(
            "p.eacad.json",
            &master,
            &both,
            &[("p.eacad.json", Some(&other))]
        )
        .unwrap()
        .master,
        other
    );
    let changed = BRACKET.replace("10 mm", "12 mm");
    let problem = edit(
        "p.eacad.json",
        &master,
        &both,
        &[
            ("p.eacad.json", Some(&other)),
            ("p.sc", Some(changed.as_bytes())),
        ],
    )
    .unwrap_err();
    assert!(problem.message.contains("both changed"), "{problem}");
    assert!(edit(
        "p.eacad.json",
        &master,
        &both,
        &[("p.eacad.json", Some(b"{"))]
    )
    .is_err());
}

#[test]
fn hostile_designs_stay_in_their_folder() {
    let escape = simulation(sources(
        json!([{"path": "../../.bashrc", "encoding": "utf8", "content": "x"}, {"path": "a", "encoding": "utf8", "content": "x"}]),
    ));
    let written = write("x.easim.json", &escape);
    assert_eq!(names(&written), ["x.easim.json"]);
    assert_eq!(
        written.notes,
        ["This design names a file outside its folder."]
    );
    let hooks = simulation(sources(
        json!([{"path": ".git/hooks/post-checkout", "encoding": "utf8", "content": "x"}, {"path": "A.v", "encoding": "utf8", "content": "1"}, {"path": "a.V", "encoding": "utf8", "content": "2"}]),
    ));
    assert_eq!(
        names(&write("x.easim.json", &hooks)),
        ["x/_.git/hooks/post-checkout", "x/A.v", "x/a 2.V"]
    );
    let deep = "[".repeat(200_000);
    for text in [
        deep.as_str(),
        "",
        "null",
        "{}",
        "[]",
        "{\"schema\":1}",
        "{\"format\":\"engacademi.pcb.project.v1\"}",
    ] {
        for name in [
            "x.easim.json",
            "x.eapcb.json",
            "x.eacad.json",
            "x.eadesign.json",
            "x.eamat.json",
            "x.eawave.json",
            "x.eafigure.json",
            "x.studies.json",
        ] {
            assert_eq!(
                write(name, text.as_bytes()).files[0].bytes,
                text.as_bytes(),
                "{name} {text:.40}"
            );
        }
    }
    assert!(files()
        .write("notes.txt", b"", &Choices::default())
        .is_err());
}

#[test]
fn a_huge_design_is_left_alone() {
    let mut master = board(PROJECT, None, json!({}));
    master.resize(100 << 20, b' ');
    let written = write("b.eapcb.json", &master);
    assert_eq!(names(&written), ["b.eapcb.json"]);
    assert!(written.files[0].bytes == master);
    assert_eq!(
        written.notes,
        ["b.eapcb.json is larger than 40 MB, so Trunk keeps the Eng Academi file."]
    );
}

#[test]
fn a_change_on_one_side_needs_no_person() {
    let files = files();
    let base = board(PROJECT, None, json!({}));
    let ours = change(
        "a.eapcb.json",
        &base,
        "a.kicad_dru",
        b"(version 1)\n(rule a)\n",
    );
    let theirs = change(
        "a.eapcb.json",
        &base,
        "a.kicad_dru",
        b"(version 1)\n(rule b)\n",
    );
    let merge =
        |ours: &[u8], theirs: &[u8]| files.merge("a.eapcb.json", &base, ours, theirs).unwrap();
    assert_eq!(merge(&ours, &base).as_ref(), Some(&ours));
    assert_eq!(merge(&base, &theirs).as_ref(), Some(&theirs));
    assert_eq!(merge(&ours, &ours).as_ref(), Some(&ours));
    assert_eq!(merge(&ours, &theirs), None);
}

#[test]
fn a_change_is_told_by_the_files_it_is_in() {
    let files = files();
    let was = board(PROJECT, None, json!({}));
    let is = change(
        "a.eapcb.json",
        &was,
        "a.kicad_dru",
        b"(version 1)\n(rule a)\n",
    );
    assert_eq!(
        files.describe("a.eapcb.json", Some(&was), Some(&is)),
        ["a.kicad_dru added"]
    );
    assert_eq!(
        files.describe("a.eapcb.json", Some(&is), Some(&was)),
        ["a.kicad_dru removed"]
    );
    assert_eq!(
        files.describe("a.eapcb.json", None, Some(&was)),
        ["a.kicad_pcb added", "a.kicad_pro added"]
    );
    let text =
        String::from_utf8_lossy(LOGIC).replacen("\"title\": \"Clocked", "\"title\": \"clocked", 1);
    assert_eq!(
        files.describe("a.easim.json", Some(LOGIC), Some(text.as_bytes())),
        ["Design: name Clocked register test → clocked register test"]
    );
    // The same design in another spelling. Nothing about it can be named.
    let spaced = [LOGIC, b"\n\n"].concat();
    assert_eq!(
        files.describe("a.easim.json", Some(LOGIC), Some(&spaced)),
        ["a.easim.json changed"]
    );
    assert!(files
        .describe("a.easim.json", Some(LOGIC), Some(LOGIC))
        .is_empty());
}

#[test]
fn choices_of_a_newer_server_are_left_out() {
    let choices: Choices =
        serde_json::from_str(r#"{"circuit":"cir","board":"altium","hologram":"x"}"#).unwrap();
    assert_eq!(
        (choices.get(Kind::Circuit), choices.get(Kind::Board)),
        ("cir", "kicad")
    );
    assert_eq!(
        serde_json::to_string(&choices).unwrap(),
        r#"{"circuit":"cir"}"#
    );
    let mut choices = Choices::default();
    assert_eq!(
        choices.set(Kind::Board, "altium").unwrap_err(),
        "“altium” is not a type for board. Choose kicad, light."
    );
}
