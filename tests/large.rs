//! Files of 8 MiB and more: a card in Git, and the contents in boxes that go straight to the storage of the project.
#![cfg(feature = "development-api")]
mod support;
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs::{self, File, FileTimes},
    path::{Path, PathBuf},
    process::Stdio,
    time::{Duration, Instant},
};
use support::{
    service::Fault,
    world::{Copy, World},
};

const MIB: usize = 1 << 20;

/// Lines like those of a STEP file, the same in every run.
fn step(mut seed: u64, size: usize) -> Vec<u8> {
    let mut text = Vec::with_capacity(size + 60);
    let mut n = 0;
    while text.len() < size {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        n += 1;
        text.extend_from_slice(
            format!(
                "#{n}=CARTESIAN_POINT('',({}.{},0.));\n",
                seed >> 44,
                seed >> 30 & 1023
            )
            .as_bytes(),
        );
    }
    text.truncate(size);
    text
}

/// Bytes that do not get smaller, the same in every run.
fn noise(mut seed: u64, size: usize) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(size + 8);
    while bytes.len() < size {
        seed = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (seed ^ (seed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        bytes.extend_from_slice(&(z ^ (z >> 31)).to_le_bytes());
    }
    bytes.truncate(size);
    bytes
}

fn same(copy: &Copy, name: &str, contents: &[u8]) -> bool {
    fs::read(copy.1.join(name)).is_ok_and(|now| now == contents)
}

/// What the storage service took and gave: requests, and bytes that arrived there.
fn boxes(world: &World) -> usize {
    fs::read_dir(world.service.store.path().join("boxes")).map_or(0, Iterator::count)
}
fn stored(world: &World) -> u64 {
    let entries = fs::read_dir(world.service.store.path().join("boxes")).unwrap();
    entries
        .map(|entry| entry.unwrap().metadata().unwrap().len())
        .sum()
}

#[test]
fn a_large_file_travels_beside_git() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let mut model = step(1, 9 * MIB + 5);
    ada.write("cad/model.step", &model);
    assert!(ada.ok(&["status"]).contains("?? cad/"));
    let said = ada.ok(&["commit", "-m", "First model"]);
    assert!(
        said.contains("1 file changed\n") && said.contains("cad/model.step: 9.4 MB\n"),
        "{said}"
    );
    let card = ada.git(&["cat-file", "-p", "HEAD:cad/model.step"]);
    assert!(
        card.starts_with("version https://git-lfs.github.com/spec/v1\noid sha256:")
            && card.ends_with(&format!("\nsize {}\n", model.len())),
        "{card}"
    );
    assert!(!ada.ok(&["status"]).contains("model"));
    assert_eq!(ada.git(&["status", "--porcelain"]), "");

    let said = ada.ok(&["push"]);
    assert!(
        said.contains("Pushed 1 commit to main.") && said.contains("cad/model.step, "),
        "{said}"
    );
    assert!(
        world.service.state().packs.last().unwrap().len() < 1000,
        "the contents went another way"
    );
    assert_eq!(
        boxes(&world),
        2,
        "one box with the pieces, and one with the plan"
    );
    let first = stored(&world);
    assert!(
        first < model.len() as u64 / 2,
        "{first} bytes for {}",
        model.len()
    );

    let bo = world.clone("bo");
    assert!(same(&bo, "cad/model.step", &model));
    assert_eq!(bo.git(&["status", "--porcelain"]), "");
    assert!(bo.ok(&["status"]).contains("Up to date with the project"));

    // A small change travels small, in both directions.
    model.splice(4 * MIB..4 * MIB, *b"#1=ONE_MORE_LINE;\n");
    bo.write("cad/model.step", &model);
    assert!(bo.ok(&["status"]).contains(" M cad/model.step\n"));
    let said = bo.ok(&["commit", "-m", "One line more"]);
    assert!(
        said.contains("cad/model.step: 9.4 MB, ") && said.contains(" KB of it new"),
        "{said}"
    );
    bo.ok(&["push"]);
    assert!(
        stored(&world) - first < 400_000,
        "{} bytes for one line",
        stored(&world) - first
    );
    world.service.requests("");
    let said = ada.ok(&["pull"]);
    assert!(said.contains("M  cad/model.step"), "{said}");
    assert!(same(&ada, "cad/model.step", &model));
    assert!(
        world.service.requests("GET /box/") <= 2,
        "the plan, and the pieces that are new"
    );
    assert_eq!(ada.git(&["status", "--porcelain"]), "");
    let shown = ada.json(&["show", "HEAD"]);
    assert_eq!(shown["files"][0]["new_size"], json!(model.len()));
    assert_eq!(
        (&shown["files"][0]["large"], &shown["files"][0]["binary"]),
        (&json!(true), &json!(true))
    );
    assert!(ada.ok(&["show", "HEAD"]).contains(" KB of it new"));
}

fn set_time(path: &Path, time: std::time::SystemTime) {
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_times(FileTimes::new().set_modified(time))
        .unwrap();
}

#[test]
fn a_file_that_did_not_change_is_not_read() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let model = step(2, 8 * MIB);
    ada.write("model.step", &model);
    ada.ok(&["commit", "-m", "Exactly the threshold"]);
    assert!(ada
        .git(&["cat-file", "-p", "HEAD:model.step"])
        .starts_with("version "));
    let path = ada.1.join("model.step");
    let clean = |why: &str| assert!(!ada.ok(&["status"]).contains("model.step"), "{why}");
    let mut other = model.clone();
    other[MIB] ^= 1;
    // The same size and time with other contents: whoever does not notice has not read the file.
    let time = path.metadata().unwrap().modified().unwrap();
    fs::write(&path, &other).unwrap();
    set_time(&path, time);
    clean("an unchanged file is known by its time and size");
    // Another time: it is read, and remembered.
    fs::write(&path, &model).unwrap();
    let later = time + Duration::from_secs(1);
    set_time(&path, later - Duration::from_secs(60));
    clean("only the time is another one");
    fs::write(&path, &other).unwrap();
    set_time(&path, later - Duration::from_secs(60));
    clean("it was read once, and not again");
    set_time(&path, later);
    assert!(ada.ok(&["status"]).contains(" M model.step\n"));
    // Another size is a change without reading.
    fs::write(&path, &other[..9]).unwrap();
    assert!(ada.ok(&["status"]).contains(" M model.step\n"));
    fs::remove_file(&path).unwrap();
    assert!(ada.ok(&["status"]).contains(" D model.step\n"));
    ada.ok(&["restore", "--worktree", "--", "model.step"]);
    assert!(same(&ada, "model.step", &model));
    clean("restored");
}

#[test]
fn an_upload_goes_on_where_it_stopped() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let trace = noise(3, 80 * MIB);
    ada.write("trace.bin", &trace);
    ada.ok(&["commit", "-m", "Trace"]);
    // Answers are lost, the storage is busy, and in the end the network is gone.
    world.service.fault("large/start", Fault::LoseAnswer);
    world.service.fault("PUT /box/", Fault::Hang);
    world.service.fault("PUT /box/", Fault::LoseAnswer);
    world
        .service
        .fault("PUT /box/", Fault::Status(503, json!({}), None));
    world.service.fault("large/finish", Fault::LoseAnswer);
    for _ in 0..2 {
        // Once more after the push has looked where the branch is.
        let moved = json!({ "detail": { "code": "stale_ref", "message": "Moved." } });
        let moved = Fault::Status(409, moved, None);
        world.service.fault("trunk/push", moved);
    }
    ada.bad(&["push"], 4);
    assert_eq!(boxes(&world), 4);
    world.service.requests("");
    ada.ok(&["push"]);
    assert_eq!(
        world.service.requests("PUT /box/"),
        0,
        "nothing is sent twice"
    );
    let bo = world.clone("bo");
    assert!(same(&bo, "trace.bin", &trace));

    // Links end while the transfer is on its way, again and again.
    let trace = noise(4, 100 * MIB);
    ada.write("trace.bin", &trace);
    ada.ok(&["commit", "-m", "Another one"]);
    // A link is good for so many requests, whoever sends them. Other connections can use up two before its own is there.
    world.service.state().large.links_last = Some(5);
    ada.ok(&["push"]);
    bo.ok(&["pull"]);
    assert!(same(&bo, "trace.bin", &trace));
    let left: Vec<PathBuf> = fs::read_dir(bo.1.join(".git/trunk/large/parts"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert!(left.is_empty(), "{left:?}");
}

/// Two copies with one large file, and what it holds.
fn shared(seed: u64, size: usize) -> (World, PathBuf, PathBuf, Vec<u8>) {
    let (world, ada) = World::new();
    let model = step(seed, size);
    let copy = world.at(&ada);
    copy.write("model.step", &model);
    copy.ok(&["commit", "-m", "Model"]);
    copy.ok(&["push"]);
    let bo = world.clone("bo").1;
    (world, ada, bo, model)
}

fn offline(copy: &Path, args: &[&str]) -> String {
    let out = support::offline()
        .current_dir(copy)
        .args(args)
        .output()
        .unwrap();
    support::world::good(args, out)
}

#[test]
fn a_person_chooses_when_both_sides_changed_a_large_file() {
    let (world, ada, bo, model) = shared(5, 9 * MIB);
    let (ada, bo) = (world.at(&ada), world.at(&bo));
    let changed = |line: &str| [line.as_bytes(), &model].concat();
    let (mine, theirs) = (changed("#0=BO;\n"), changed("#0=ADA;\n"));
    for take in ["--mine", "--cloud", "--both"] {
        ada.write("model.step", &theirs);
        ada.write("notes.txt", format!("for {take}\n"));
        ada.ok(&["commit", "-m", "Ada's"]);
        ada.ok(&["push"]);
        bo.write("model.step", &mine);
        bo.ok(&["commit", "-m", "Bo's"]);
        let said = bo.bad(&["pull"], 4);
        assert!(said.contains("model.step changed on both sides"), "{said}");
        let said = bo.bad(&["pull", "--merge"], 4);
        assert!(
            said.contains(
                "Choose one with trunk resolve FILE --mine or --cloud, or keep both with --both"
            ),
            "{said}"
        );
        assert!(bo.ok(&["status"]).contains("UU model.step"));
        assert!(
            same(&bo, "model.step", &mine),
            "the folder keeps mine until somebody chooses"
        );
        // Going back changes nothing, and the choice comes again.
        bo.ok(&["merge", "--abort"]);
        assert!(same(&bo, "model.step", &mine) && !bo.ok(&["status"]).contains("model.step"));
        bo.bad(&["pull", "--merge"], 4);
        world.service.requests("");
        bo.ok(&["resolve", "model.step", take]);
        assert_eq!(
            world.service.requests("GET /box/"),
            0,
            "the pull had brought it"
        );
        bo.ok(&["merge", "--continue"]);
        assert!(
            same(
                &bo,
                "model.step",
                if take == "--cloud" { &theirs } else { &mine }
            ),
            "{take}"
        );
        assert_eq!(bo.1.join("model (cloud).step").exists(), take == "--both");
        assert!(take != "--both" || same(&bo, "model (cloud).step", &theirs));
        assert_eq!(bo.read("notes.txt"), format!("for {take}\n"));
        assert_eq!(bo.git(&["status", "--porcelain"]), "");
        // Back to where both were, for the next choice.
        bo.write("model.step", &model);
        bo.ok(&["commit", "-m", "The first one again"]);
        bo.ok(&["push"]);
        ada.ok(&["pull"]);
        assert!(same(&ada, "model.step", &model));
    }
}

#[test]
fn branches_move_large_files_without_a_network() {
    let (world, ada, _, model) = shared(6, 9 * MIB);
    let ada = world.at(&ada);
    ada.ok(&["branch", "side"]);
    offline(&ada.1, &["switch", "side"]);
    let other = [&model[..], b"#1=END;\n"].concat();
    ada.write("model.step", &other);
    fs::create_dir(ada.1.join("more")).unwrap();
    fs::rename(ada.1.join("model.step"), ada.1.join("more/model.step")).unwrap();
    ada.write("second.bin", noise(7, 8 * MIB));
    offline(&ada.1, &["commit", "-m", "Moved, changed, and one more"]);
    offline(&ada.1, &["switch", "main"]);
    assert!(same(&ada, "model.step", &model));
    assert!(!ada.1.join("more").exists() && !ada.1.join("second.bin").exists());
    assert_eq!(
        offline(&ada.1, &["status"])
            .lines()
            .filter(|l| l.contains(".step"))
            .count(),
        0
    );
    offline(&ada.1, &["merge", "side"]);
    assert!(same(&ada, "more/model.step", &other) && same(&ada, "second.bin", &noise(7, 8 * MIB)));
    assert!(!ada.1.join("model.step").exists());
    // Backwards: reversed by a new revision, restored from an old one, and the last commit taken back.
    offline(&ada.1, &["revert", "HEAD"]);
    assert!(same(&ada, "model.step", &model) && !ada.1.join("second.bin").exists());
    offline(
        &ada.1,
        &["restore", "--source", "HEAD~1", "--", "second.bin"],
    );
    assert!(same(&ada, "second.bin", &noise(7, 8 * MIB)));
    assert!(offline(&ada.1, &["status"]).contains("?? second.bin"));
    offline(&ada.1, &["commit", "-m", "Again"]);
    offline(&ada.1, &["undo"]);
    assert!(offline(&ada.1, &["status"]).contains("A  second.bin"));
    offline(&ada.1, &["restore", "--staged", "second.bin"]);
    assert!(offline(&ada.1, &["status"]).contains("?? second.bin"));
    offline(
        &ada.1,
        &[
            "export-file",
            "HEAD~1",
            "more/model.step",
            "--output",
            "../old.step",
        ],
    );
    assert!(fs::read(world.folder.path().join("old.step")).unwrap() == other);
    assert_eq!(ada.git(&["fsck"]), "");
}

#[test]
fn changes_put_aside_come_back() {
    let (world, ada, _, model) = shared(8, 9 * MIB);
    let ada = world.at(&ada);
    let other = [b"#0=FIRST;\n", &model[..]].concat();
    ada.write("model.step", &other);
    ada.write("new.bin", noise(9, 9 * MIB));
    offline(&ada.1, &["stash", "push", "-m", "Later"]);
    assert!(same(&ada, "model.step", &model) && !ada.1.join("new.bin").exists());
    assert!(!offline(&ada.1, &["status"]).contains("model.step"));
    offline(&ada.1, &["stash", "pop"]);
    assert!(same(&ada, "model.step", &other) && same(&ada, "new.bin", &noise(9, 9 * MIB)));
    let status = offline(&ada.1, &["status"]);
    assert!(
        status.contains("model.step\n") && status.contains("A  new.bin\n"),
        "{status}"
    );
    // Nobody can combine two versions, so nothing is lost by trying.
    offline(&ada.1, &["stash", "push", "-m", "Later"]);
    let third = [&model[..], b"#9=LAST;\n"].concat();
    ada.write("model.step", &third);
    ada.ok(&["commit", "-m", "Another version"]);
    let refused = ada.bad(&["stash", "pop"], 4);
    assert!(
        refused.contains("model.step changed since you shelved it"),
        "{refused}"
    );
    assert!(same(&ada, "model.step", &third));
    offline(
        &ada.1,
        &["restore", "--source", "stash@{0}", "--", "model.step"],
    );
    assert!(same(&ada, "model.step", &other));
    offline(&ada.1, &["commit", "-m", "The shelved version"]);
    offline(&ada.1, &["stash", "pop"]);
    assert!(same(&ada, "model.step", &other) && same(&ada, "new.bin", &noise(9, 9 * MIB)));
    let packed = ada.git(&["count-objects", "-v"]);
    let size = packed
        .lines()
        .find_map(|line| line.strip_prefix("size: "))
        .unwrap()
        .parse::<u64>()
        .unwrap();
    assert!(
        size < 200,
        "Git has {size} KB, so no contents of a large file"
    );
}

#[test]
fn a_file_can_stay_in_the_cloud() {
    let (world, _, bo, model) = shared(10, 9 * MIB);
    let bo = world.at(&bo);
    bo.write("trace.bin", noise(11, 9 * MIB));
    bo.ok(&["commit", "-m", "Trace"]);
    bo.bad(&["offload", "trace.bin"], 4);
    bo.ok(&["push"]);
    world.service.requests("");
    let said = world
        .trunk(world.folder.path())
        .args(["clone", "--without-large", "motor", "cy"])
        .output()
        .unwrap();
    let said = support::world::good(&["clone"], said);
    assert!(
        said.contains(
            "Only in the cloud: model.step and trace.bin, 18.9 MB. trunk get brings them."
        ),
        "{said}"
    );
    assert_eq!(world.service.requests("GET /box/"), 0);
    let cy = world.at(&world.folder.path().join("cy"));
    cy.ok(&["identity", "Cy", "cy@example.org"]);
    assert!(!cy.1.join("model.step").exists());
    let status = cy.json(&["status"]);
    assert_eq!(
        (&status["files"], &status["away"][0]),
        (
            &json!([]),
            &json!({ "path": "model.step", "size": model.len(), "wanted": false })
        )
    );
    assert_eq!(cy.git(&["status", "--porcelain"]), "");
    // Work on other files goes on, and nothing is lost by it.
    cy.save("README.md", "Amplifier 2\n", "Words");
    cy.ok(&["push"]);
    assert!(cy
        .git(&["ls-tree", "--name-only", "HEAD"])
        .contains("model.step"));
    assert_eq!(cy.ok(&["get", "model.step"]), "model.step, 9.4 MB\n");
    assert!(same(&cy, "model.step", &model) && !cy.1.join("trace.bin").exists());
    // The next version of a file that is here comes, and that of one in the cloud stays there.
    let other = [b"#0=FIRST;\n", &model[..]].concat();
    bo.ok(&["pull"]);
    bo.write("model.step", &other);
    bo.write("trace.bin", noise(12, 9 * MIB));
    bo.ok(&["commit", "-m", "Both changed"]);
    bo.ok(&["push"]);
    cy.ok(&["pull"]);
    assert!(same(&cy, "model.step", &other) && !cy.1.join("trace.bin").exists());
    // Leaving it in the cloud again.
    cy.write("model.step", &model);
    let said = cy.bad(&["offload", "model.step"], 4);
    assert!(
        said.contains("You changed model.step since the last revision"),
        "{said}"
    );
    cy.ok(&["restore", "--worktree", "--", "model.step"]);
    let said = cy.ok(&["offload", "model.step"]);
    assert!(said.contains("That frees 9.4 MB here."), "{said}");
    assert!(!cy.1.join("model.step").exists());
    assert!(cy
        .ok(&["status"])
        .contains("Only in the cloud: model.step and trace.bin"));
    assert!(cy
        .bad(&["offload", "README.md"], 1)
        .contains("README.md is not a large file"));
    // Git is quiet about such a file, and takes it out of the project like any other.
    cy.git(&["add", "-A"]);
    assert_eq!(cy.git(&["status", "--porcelain"]), "");
    cy.git(&["rm", "-q", "--cached", "model.step"]);
    assert_eq!(cy.git(&["status", "--porcelain"]), "D  model.step\n");
    assert!(cy.ok(&["status"]).contains("D  model.step\n"));
    cy.git(&["reset", "-q"]);
    assert!(cy
        .ok(&["status"])
        .contains("Only in the cloud: model.step and trace.bin"));
    assert_eq!(cy.git(&["status", "--porcelain"]), "");
    cy.ok(&["get"]);
    assert!(same(&cy, "model.step", &other) && same(&cy, "trace.bin", &noise(12, 9 * MIB)));
    assert_eq!(cy.ok(&["get"]), "Every large file is here already.\n");
}

#[test]
fn stock_git_beside_it_stays_calm() {
    let (world, ada, _, model) = shared(13, 9 * MIB);
    let ada = world.at(&ada);
    let other = [b"#0=FIRST;\n", &model[..]].concat();
    ada.write("model.step", &other);
    ada.write("README.md", "Amplifier 3\n");
    // Git does not see the change, and cannot take the contents.
    assert_eq!(ada.git(&["status", "--porcelain"]), " M README.md\n");
    ada.git(&["add", "-A"]);
    ada.git(&[
        "-c",
        "user.name=a",
        "-c",
        "user.email=a@b.c",
        "commit",
        "-qam",
        "With Git",
    ]);
    assert!(ada
        .git(&["cat-file", "-p", "HEAD:model.step"])
        .starts_with("version https://git-lfs"));
    assert!(
        ada.ok(&["status"]).contains(" M model.step\n"),
        "Trunk still knows of the change"
    );
    ada.ok(&["commit", "-m", "With Trunk"]);
    let count = ada.git(&["count-objects", "-v"]);
    let size = count
        .lines()
        .find_map(|line| line.strip_prefix("size: "))
        .unwrap()
        .parse::<u64>()
        .unwrap();
    assert!(size < 200, "{size} KB of objects");
    // Git does not put a new one into the history either, and a light design is none.
    ada.write("new.bin", noise(30, 9 * MIB));
    ada.write(
        "big.eapcb.json",
        format!("{{\"filler\":\"{}\"}}", "x".repeat(9 * MIB)),
    );
    ada.git(&["add", "new.bin", "big.eapcb.json"]);
    let commit = [
        "-c",
        "user.name=a",
        "-c",
        "user.email=a@b.c",
        "commit",
        "-qm",
        "With Git",
    ];
    let refused = support::git(&ada.1, &commit);
    let words = String::from_utf8(refused.stderr).unwrap();
    assert!(
        !refused.status.success() && words.contains("\n  new.bin\nSave them with trunk commit"),
        "{words}"
    );
    // What Git staged whole gets its card with the next revision.
    ada.ok(&["commit", "-m", "Staged with Git"]);
    assert!(ada
        .git(&["cat-file", "-p", "HEAD:new.bin"])
        .starts_with("version https://git-lfs"));
    assert!(!ada.ok(&["status"]).contains("new.bin"));
    ada.ok(&["undo"]);
    for name in ["new.bin", "big.eapcb.json"] {
        ada.ok(&["restore", "--staged", name]);
        fs::remove_file(ada.1.join(name)).unwrap();
    }
    // Git moves between branches, and the next command brings the files.
    ada.git(&["checkout", "-q", "HEAD~2"]);
    ada.git(&["checkout", "-qb", "older"]);
    ada.ok(&["status"]);
    assert!(same(&ada, "model.step", &model));
    ada.git(&["checkout", "-q", "main"]);
    assert!(!ada.ok(&["status"]).contains("model.step"));
    assert!(same(&ada, "model.step", &other));
    // A revision without the file, and back. The folder belongs to Git, which takes the file away and writes the card.
    let first = ada.git(&["rev-list", "--max-parents=0", "HEAD"]);
    ada.git(&["checkout", "-q", first.trim()]);
    assert!(!ada.1.join("model.step").exists());
    assert_eq!(ada.json(&["status"])["files"], json!([]));
    ada.git(&["checkout", "-q", "main"]);
    assert_eq!(ada.json(&["status"])["files"], json!([]));
    assert!(same(&ada, "model.step", &other));
    // An edit is not written over, and a file that somebody only takes out of the index stays in the folder.
    ada.write("model.step", &model);
    let refused = || {
        let out = support::git(&ada.1, &["checkout", "-q", first.trim()]);
        !out.status.success() && same(&ada, "model.step", &model)
    };
    assert!(refused());
    assert!(ada.ok(&["status"]).contains(" M model.step\n"));
    // Also after Git has made every entry of the index anew, and Trunk has marked them again.
    ada.git(&["read-tree", "HEAD"]);
    assert!(ada.ok(&["status"]).contains(" M model.step\n"));
    assert!(refused());
    ada.git(&["update-index", "--force-remove", "model.step"]);
    assert!(ada.ok(&["status"]).contains("?? model.step\n"));
    assert!(same(&ada, "model.step", &model));
}

#[test]
fn a_file_changes_its_form_when_it_crosses_the_threshold() {
    let (world, ada, bo, model) = shared(14, 9 * MIB);
    let (ada, bo) = (world.at(&ada), world.at(&bo));
    let kind = |copy: &Copy| {
        copy.git(&["cat-file", "-p", "HEAD:model.step"])
            .starts_with("version https://git-lfs")
    };
    for (size, large) in [
        (MIB, false),
        (8 * MIB - 1, false),
        (8 * MIB, true),
        (100, false),
        (9 * MIB, true),
    ] {
        ada.write("model.step", &model[..size]);
        assert!(ada.ok(&["status"]).contains(" M model.step\n"));
        ada.ok(&["commit", "-m", "Another size"]);
        assert_eq!(kind(&ada), large, "{size}");
        assert_eq!(ada.git(&["status", "--porcelain"]), "", "{size}");
        assert!(!ada.ok(&["status"]).contains("model.step"));
        ada.ok(&["push"]);
        bo.ok(&["pull"]);
        assert!(same(&bo, "model.step", &model[..size]), "{size}");
        assert_eq!(bo.git(&["status", "--porcelain"]), "", "{size}");
    }
    // A light design stays in Git although it is as large, because the website reads it.
    let design = format!(
        "{{\"format\":\"engacademi.design\",\"filler\":\"{}\"}}",
        "x".repeat(9 * MIB)
    );
    ada.write("board.eapcb.json", &design);
    ada.ok(&["commit", "-m", "Design"]);
    assert_eq!(
        ada.git(&["cat-file", "-s", "HEAD:board.eapcb.json"]).trim(),
        design.len().to_string()
    );
}

#[test]
fn a_folder_is_connected_without_losing_or_copying_its_files() {
    let (world, _, _, model) = shared(15, 9 * MIB);
    let folder = world.folder.path().join("mine");
    fs::create_dir(&folder).unwrap();
    let mine = world.at(&folder);
    mine.write("model.step", &model);
    let before = folder
        .join("model.step")
        .metadata()
        .unwrap()
        .modified()
        .unwrap();
    world.service.requests("");
    let said = mine.ok(&["link", "motor"]);
    assert!(!said.contains("Different here"), "{said}");
    assert_eq!(
        world.service.requests("large/"),
        0,
        "the file is here already"
    );
    assert_eq!(
        folder
            .join("model.step")
            .metadata()
            .unwrap()
            .modified()
            .unwrap(),
        before
    );
    assert!(
        !mine.ok(&["status"]).contains("model.step")
            && mine.git(&["status", "--porcelain"]).is_empty()
    );

    let folder = world.folder.path().join("other");
    fs::create_dir(&folder).unwrap();
    let other = world.at(&folder);
    let changed = [&model[1..], b"!"].concat();
    other.write("model.step", &changed);
    let said = other.ok(&["link", "motor"]);
    assert!(
        said.contains("Different here, so yours stayed: model.step."),
        "{said}"
    );
    assert!(same(&other, "model.step", &changed));
    other.ok(&["restore", "--worktree", "--", "model.step"]);
    assert!(same(&other, "model.step", &model));
}

#[test]
fn whatever_the_project_lost_is_sent_again() {
    let (world, ada, bo, model) = shared(16, 9 * MIB);
    let (ada, bo) = (world.at(&ada), world.at(&bo));
    let other = [b"#0=FIRST;\n", &model[..]].concat();
    // The next version builds on boxes that the bucket no longer has. Bo has no copy of them, only the file.
    bo.write("model.step", &other);
    bo.ok(&["commit", "-m", "Second"]);
    fs::remove_dir_all(world.service.store.path().join("boxes")).unwrap();
    world.service.state().large.files.clear();
    bo.ok(&["push"]);
    assert!(same(&world.clone("cy"), "model.step", &other));
    // The project forgot a file whose card is in a revision that it does not have yet.
    ada.ok(&["pull"]);
    ada.write("model.step", [&other[..], b"#1=END;\n"].concat());
    ada.ok(&["commit", "-m", "Third"]);
    world.service.fault(
        "trunk/push",
        Fault::Status(
            503,
            json!({ "detail": { "code": "paused", "message": "Later." } }),
            None,
        ),
    );
    ada.ok(&["push"]);
    // Contents that nobody has any more: the words name the file, and nothing moves.
    fs::remove_dir_all(world.service.store.path().join("boxes")).unwrap();
    world.service.state().large.files.clear();
    bo.git(&["fsck"]);
    let said = bo.bad(&["pull"], 1);
    assert!(
        said.contains("The project does not have the contents of model.step"),
        "{said}"
    );
    assert!(same(&bo, "model.step", &other) && bo.ok(&["status"]).contains("1 commit to pull"));
}

/// The database of the service came back from a backup: the project has the revision and not its large file.
#[test]
fn a_push_with_nothing_new_brings_back_what_the_project_lost() {
    let (world, ada, bo, model) = shared(45, 9 * MIB);
    let (ada, bo) = (world.at(&ada), world.at(&bo));
    let light = world.at(world.folder.path());
    light.ok(&["clone", "--without-large", "motor", "light"]);
    let light = world.at(&world.folder.path().join("light"));
    world.service.state().large.files.clear();
    fs::remove_dir_all(world.service.store.path().join("boxes")).unwrap();
    // Somebody without the file is not stopped by it, and cannot help.
    assert!(!light.ok(&["push"]).contains("again"));
    let said = bo.ok(&["push"]);
    assert!(
        said.contains("Sent model.step again. The project had lost it."),
        "{said}"
    );
    assert!(same(&world.clone("cy"), "model.step", &model));
    let said = ada.ok(&["push"]);
    assert!(
        said.contains("up to date") && !said.contains("again"),
        "{said}"
    );
}

#[test]
fn damage_is_found_and_never_reaches_the_folder() {
    let (world, ada, _, model) = shared(17, 9 * MIB);
    let ada = world.at(&ada);
    let folder = world.service.store.path().join("boxes");
    let largest = fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().path())
        .max_by_key(|p| p.metadata().unwrap().len())
        .unwrap();
    let good = fs::read(&largest).unwrap();
    let mut bad = good.clone();
    let middle = bad.len() / 2;
    bad[middle] ^= 1;
    fs::write(&largest, &bad).unwrap();
    let clone = |name: &str| {
        world
            .trunk(world.folder.path())
            .args(["clone", "motor", name])
            .output()
            .unwrap()
    };
    let out = clone("cy");
    let words = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(
        !out.status.success() && words.contains("A part of a large file is damaged"),
        "{words}"
    );
    assert!(!world.folder.path().join("cy").exists());
    // An encrypted box says that it is one.
    let mut encrypted = bad.clone();
    encrypted[9] = 1;
    fs::write(&largest, &encrypted).unwrap();
    let out = clone("cy");
    let words = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(words.contains("does not have the key"), "{words}");
    fs::write(&largest, &good).unwrap();
    assert!(clone("cy").status.success());
    assert!(same(
        &world.at(&world.folder.path().join("cy")),
        "model.step",
        &model
    ));
    // The bucket refuses a box that the disk of this computer damaged. The file is put into boxes once more.
    let other = noise(18, 9 * MIB);
    ada.write("model.step", &other);
    ada.ok(&["commit", "-m", "Second"]);
    for entry in fs::read_dir(ada.1.join(".git/trunk/large/new")).unwrap() {
        let path = entry.unwrap().path();
        let mut bytes = fs::read(&path).unwrap();
        bytes[100] ^= 1;
        fs::write(&path, &bytes).unwrap();
    }
    ada.ok(&["push"]);
    assert!(same(&world.clone("dee"), "model.step", &other));
}

#[test]
fn a_zip_has_the_files_and_not_their_cards() {
    let (world, ada, _, model) = shared(19, 9 * MIB);
    let ada = world.at(&ada);
    let trace = noise(20, 8 * MIB);
    ada.write("deep/er/größe 1.bin", &trace);
    ada.write("model.step", &model[..100]);
    ada.ok(&["commit", "-m", "Trace, and a small model"]);
    for (revision, step) in [("HEAD", &model[..100]), ("HEAD~1", &model[..])] {
        let zip = world.folder.path().join(format!("{}.zip", revision.len()));
        ada.ok(&["archive", revision, "--output", zip.to_str().unwrap()]);
        let check = "import sys, zipfile, hashlib\nz = zipfile.ZipFile(sys.argv[1])\nassert z.testzip() is None\nfor n in sorted(z.namelist()): print(n, len(z.read(n)), hashlib.sha256(z.read(n)).hexdigest())\nprint(z.comment.decode())";
        let out = support::isolated("python3")
            .args(["-c", check])
            .arg(&zip)
            .output()
            .unwrap();
        let listed = support::world::good(&["python3"], out);
        let line = |name: &str, bytes: &[u8]| {
            format!("{name} {} {}\n", bytes.len(), trunk_large::Id::of(bytes))
        };
        assert!(listed.contains(&line("model.step", step)), "{listed}");
        assert_eq!(
            listed.contains(&line("deep/er/größe 1.bin", &trace)),
            revision == "HEAD",
            "{listed}"
        );
        assert!(
            listed.contains("amp.cir ")
                && listed
                    .trim_end()
                    .ends_with(ada.git(&["rev-parse", revision]).trim())
        );
    }
}

#[test]
fn whole_files_of_the_past_leave_the_history_before_it_is_shared() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    // Stock Git saves what Trunk did not know yet: two versions of a large file, and one that Trunk may send as it is.
    let commit = |message: &str| {
        ada.git(&[
            "-c",
            "user.name=G",
            "-c",
            "user.email=g@b.c",
            "commit",
            "-qam",
            message,
        ])
    };
    let trace = noise(21, 101_000_000);
    ada.write("run/trace.bin", &trace[..9 * MIB]);
    ada.git(&["add", "."]);
    commit("Short trace");
    let said = ada.ok(&["push"]);
    assert!(said.contains("Pushed 1 commit"), "{said}");
    ada.write("run/trace.bin", &trace);
    ada.write("model.step", step(22, 9 * MIB));
    ada.git(&["add", "."]);
    commit("Long trace");
    ada.write("README.md", "Words\n");
    commit("Words");
    let said = ada.bad(&["push"], 1);
    assert!(
        said.contains("run/trace.bin (101.0 MB) was saved as a part of the history")
            && said.contains("trunk convert"),
        "{said}"
    );
    let said = ada.ok(&["convert"]);
    assert!(
        said.contains("Made 2 revisions anew, on main.")
            && said.contains("model.step and run/trace.bin"),
        "{said}"
    );
    assert!(ada
        .git(&["log", "--format=%an %s"])
        .starts_with("G Words\nG Long trace\nG Short trace\n"));
    assert_eq!(ada.git(&["status", "--porcelain"]), "");
    assert!(!ada.ok(&["status"]).contains("trace"));
    ada.ok(&["push"]);
    let bo = world.clone("bo");
    assert!(same(&bo, "run/trace.bin", &trace) && same(&bo, "model.step", &step(22, 9 * MIB)));
    assert!(ada
        .bad(&["convert"], 1)
        .contains("There is nothing to convert"));
}

/// A revision whose files the caller chooses, also ones that no tool would make. Returns its id.
#[cfg(unix)]
fn revision(copy: &Copy, entries: &[(&str, &str, &[u8])]) -> String {
    use std::io::Write;
    let mut folders: BTreeMap<Vec<u8>, Vec<(String, Vec<u8>)>> = BTreeMap::new();
    for (mode, id, path) in entries {
        let (folder, name) = match path.iter().rposition(|b| *b == b'/') {
            Some(at) => (&path[..at], &path[at + 1..]),
            None => (&[][..], *path),
        };
        assert!(!folder.contains(&b'/'), "one folder deep");
        let line = format!(
            "{mode} {} {id}",
            if *mode == "040000" { "tree" } else { "blob" }
        );
        folders
            .entry(folder.to_vec())
            .or_default()
            .push((line, name.to_vec()));
    }
    let make = |files: &[(String, Vec<u8>)]| {
        let mut child = support::isolated("git")
            .current_dir(&copy.1)
            .args(["mktree", "-z"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        for (line, name) in files {
            input
                .write_all(&[line.as_bytes(), b"\t", name, b"\0"].concat())
                .unwrap();
        }
        drop(input);
        let out = child.wait_with_output().unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let mut root = folders.remove(&b""[..]).unwrap_or_default();
    for (folder, files) in &folders {
        root.push((format!("040000 tree {}", make(files)), folder.clone()));
    }
    let tree = make(&root);
    let out = support::isolated("git")
        .current_dir(&copy.1)
        .args(["-c", "user.name=Eve", "-c", "user.email=eve@example.org"])
        .args(["commit-tree", &tree, "-p", "HEAD", "-m", "By hand"])
        .output()
        .unwrap();
    support::world::good(&["commit-tree"], out)
        .trim()
        .to_owned()
}

#[cfg(unix)]
#[test]
fn a_hostile_project_writes_nothing_outside_its_folder() {
    let (world, ada, _, _) = shared(28, 9 * MIB);
    let ada = world.at(&ada);
    let card = ada.git(&["rev-parse", "HEAD:model.step"]);
    let card = card.trim();
    let outside = world.folder.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("mine.txt"), "mine\n").unwrap();
    let link = |to: &str| {
        let place = world.folder.path().join("link");
        fs::write(&place, to).unwrap();
        let id = ada.git(&["hash-object", "-w", place.to_str().unwrap()]);
        id.trim().to_owned()
    };
    let (to_folder, to_file) = (
        link(outside.to_str().unwrap()),
        link(outside.join("mine.txt").to_str().unwrap()),
    );
    let untouched = || {
        let names: Vec<_> = fs::read_dir(&outside)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        names == ["mine.txt"] && fs::read(outside.join("mine.txt")).unwrap() == b"mine\n"
    };
    // The service refuses names that lead into the folder of Git. A client does not rely on that.
    let share = |entries: &[(&str, &str, &[u8])]| {
        let id = revision(&ada, entries);
        let mut child = support::isolated("git")
            .current_dir(&ada.1)
            .args(["pack-objects", "--revs", "--stdout", "-q"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let wanted = format!("{id}\n^{}\n", ada.git(&["rev-parse", "HEAD"]).trim());
        let mut input = child.stdin.take().unwrap();
        std::io::Write::write_all(&mut input, wanted.as_bytes()).unwrap();
        drop(input);
        let pack = child.wait_with_output().unwrap().stdout;
        ada.git(&["update-ref", "refs/heads/main", &id]);
        let mut state = world.service.state();
        state.packs.push(pack);
        state.refs.insert("refs/heads/main".into(), id);
        state.version += 1;
    };
    let clone = |name: &str| {
        world
            .trunk(world.folder.path())
            .args(["clone", "motor", name])
            .output()
            .unwrap()
    };
    // Two files with the same contents, of which one is copied, and a link where the copy is written first.
    share(&[
        ("100644", card, b"a.step"),
        ("100644", card, b"b.step"),
        ("120000", &to_file, b".a.step.trunk-part"),
        ("120000", &to_file, b".b.step.trunk-part"),
    ]);
    let out = clone("links");
    assert!(untouched(), "{}", String::from_utf8_lossy(&out.stderr));
    support::world::good(&["clone"], out);
    // Files of Git itself, by several names, and a folder that is a link at the same time.
    for (n, folder) in [".git", ".GIT", "git~1", ".g\u{200c}it"].iter().enumerate() {
        let path = format!("{folder}/hooks");
        share(&[("100755", card, path.as_bytes())]);
        let name = format!("git{n}");
        let out = clone(&name);
        assert!(!out.status.success(), "{folder}");
        assert!(!world.folder.path().join(&name).exists(), "{folder}");
    }
    share(&[
        ("120000", &to_folder, b"out"),
        ("100644", card, b"out/model.step"),
    ]);
    let out = clone("both");
    assert!(untouched(), "{}", String::from_utf8_lossy(&out.stderr));
    share(&[("100644", card, b".."), ("100644", card, b"a.step")]);
    clone("up");
    assert!(world.folder.path().is_dir() && untouched());
}

/// Windows cannot have every name, neither for a small file nor for a large one. The others are there, nothing is written under
/// another name, and whoever saves there keeps the files for everybody else.
#[cfg(unix)] // the first of the two computers has to be able to make them
#[test]
fn large_files_that_windows_cannot_have_stay_in_the_project() {
    let (world, ada, _, model) = shared(41, 9 * MIB);
    let ada = world.at(&ada);
    let odd = ["parts/aux.step", "a:b.step", "end./x.step"];
    let odd: Vec<_> = (50..)
        .zip(odd)
        .map(|(n, name)| (name, noise(n, 8 * MIB)))
        .collect();
    for (name, contents) in &odd {
        fs::create_dir_all(ada.1.join(name).parent().unwrap()).unwrap();
        ada.write(name, contents);
    }
    ada.ok(&["commit", "-m", "Names of Linux"]);
    ada.ok(&["push"]);
    let on_windows = |copy: &Copy, args: &[&str]| {
        let mut command = copy.0.trunk(&copy.1);
        let out = command.env("TRUNK_NAMES", "windows").args(args).output();
        let out = out.unwrap();
        let notes = String::from_utf8_lossy(&out.stderr).into_owned();
        (support::world::good(args, out), notes)
    };
    let (_, notes) = on_windows(&world.at(world.folder.path()), &["clone", "motor", "cy"]);
    assert!(notes.contains("not in this folder"), "{notes}");
    let cy = world.at(&world.folder.path().join("cy"));
    assert!(same(&cy, "model.step", &model));
    let here = || {
        let mut names: Vec<_> = fs::read_dir(&cy.1)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    };
    let small = [".git", "README.md", "amp.cir"];
    assert_eq!(here(), [&small[..], &["model.step"]].concat());
    on_windows(&cy, &["identity", "Cy", "cy@example.org"]);
    cy.write("notes.txt", "mine\n");
    on_windows(&cy, &["commit", "-m", "Notes"]);
    on_windows(&cy, &["push"]);
    let (status, _) = on_windows(&cy, &["status", "--json"]);
    let status: serde_json::Value = serde_json::from_str(&status).unwrap();
    assert_eq!(status["files"], json!([]));
    assert_eq!(here(), [&small[..], &["model.step", "notes.txt"]].concat());
    ada.ok(&["pull"]);
    assert!(odd
        .iter()
        .all(|(name, contents)| same(&ada, name, contents)));
}

/// A folder of the project may be a link to another disk. What is behind it is the person's own, and nothing of the cloud goes
/// there, neither when a large file comes nor when it goes.
#[cfg(unix)]
#[test]
fn a_large_file_never_goes_through_a_link_of_the_person() {
    let (world, ada, bo, model) = shared(42, 9 * MIB);
    let (ada, bo) = (world.at(&ada), world.at(&bo));
    let disk = world.folder.path().join("disk");
    fs::create_dir(&disk).unwrap();
    fs::write(disk.join("scan.step"), "mine\n").unwrap();
    std::os::unix::fs::symlink(&disk, bo.1.join("scans")).unwrap();
    fs::create_dir(ada.1.join("scans")).unwrap();
    let scan = noise(43, 8 * MIB);
    ada.write("scans/scan.step", &scan);
    ada.ok(&["commit", "-m", "Scan"]);
    ada.ok(&["push"]);
    let untouched = || {
        fs::read_dir(&disk).unwrap().count() == 1
            && fs::read(disk.join("scan.step")).unwrap() == b"mine\n"
            && bo.1.join("scans").symlink_metadata().unwrap().is_symlink()
    };
    let out = bo.run(&["pull"]);
    let words = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(!out.status.success() && words.contains("scans"), "{words}");
    assert!(untouched());
    // Out of the way, it comes. A link that takes its place later is no way out either.
    fs::rename(bo.1.join("scans"), bo.1.with_file_name("aside")).unwrap();
    bo.ok(&["pull"]);
    assert!(same(&bo, "scans/scan.step", &scan) && same(&bo, "model.step", &model));
    fs::remove_dir_all(bo.1.join("scans")).unwrap();
    std::os::unix::fs::symlink(&disk, bo.1.join("scans")).unwrap();
    for args in [
        &["offload", "scans/scan.step"][..],
        &["get", "scans/scan.step"],
        &["restore", "--worktree", "--", "scans/scan.step"],
        &["switch", "-c", "other", "HEAD~1"],
        &["undo"],
    ] {
        bo.run(args);
        assert!(untouched(), "{args:?}");
    }
}

#[cfg(target_os = "linux")]
#[test]
fn a_name_that_is_no_text_travels_too() {
    use std::os::unix::ffi::OsStrExt;
    let (world, ada, bo, _) = shared(29, 9 * MIB);
    let (ada, bo) = (world.at(&ada), world.at(&bo));
    let names: [&[u8]; 3] = [b"gr\xf6\xdfe 1.bin", b"two\nlines.bin", b"-rf \"x\".bin"];
    let path = |copy: &Copy, name: &[u8]| copy.1.join(std::ffi::OsStr::from_bytes(name));
    for (n, name) in names.iter().enumerate() {
        fs::write(path(&ada, name), noise(30 + n as u64, 8 * MIB)).unwrap();
    }
    ada.ok(&["commit", "-m", "Odd names"]);
    assert_eq!(ada.json(&["status"])["files"], json!([]));
    ada.ok(&["push"]);
    bo.ok(&["pull"]);
    for (n, name) in names.iter().enumerate() {
        assert!(fs::read(path(&bo, name)).unwrap() == noise(30 + n as u64, 8 * MIB));
    }
    fs::write(path(&bo, names[0]), noise(40, 8 * MIB)).unwrap();
    let status = bo.json(&["status"]);
    assert_eq!(status["files"].as_array().unwrap().len(), 1, "{status}");
    bo.ok(&["commit", "-m", "Another"]);
    assert_eq!(bo.git(&["status", "--porcelain"]), "");
}

#[test]
fn a_project_that_used_git_lfs_is_shared_with_all_its_versions() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    // What `git lfs track` and two commits leave behind, also of a file that Trunk would keep in Git.
    let versions = [step(31, 9 * MIB), noise(32, 200_000)];
    for (n, contents) in versions.iter().enumerate() {
        let id = trunk_large::Id::of(contents);
        let size = contents.len() as u64;
        let name = id.to_string();
        let folder = format!(".git/lfs/objects/{}/{}", &name[..2], &name[2..4]);
        ada.write(&format!("{folder}/{name}"), contents);
        ada.write("card", trunk_large::Card { id, size }.text());
        let blob = ada.git(&["hash-object", "-w", "card"]);
        fs::remove_file(ada.1.join("card")).unwrap();
        let entry = format!("100644,{},model.step", blob.trim());
        ada.git(&["update-index", "--add", "--cacheinfo", &entry]);
        ada.write("model.step", contents);
        let message = format!("Version {n}");
        let who = ["-c", "user.name=G", "-c", "user.email=g@b.c"];
        ada.git(&[&who[..], &["commit", "-qm", &message]].concat());
    }
    assert!(!ada.ok(&["status"]).contains("model.step"));
    ada.ok(&["push"]);
    let bo = world.clone("bo");
    assert!(same(&bo, "model.step", &versions[1]));
    bo.ok(&["restore", "--source", "HEAD~1", "--", "model.step"]);
    assert!(same(&bo, "model.step", &versions[0]));
}

/// Git LFS as a computer has it when it is set up for everybody: it makes the card of each file with a rule, and to get a
/// file back it asks a service that it cannot find.
#[test]
#[cfg(unix)]
fn rules_for_git_lfs_do_not_keep_anybody_from_a_project() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let home = tempfile::tempdir().unwrap();
    let clean = r#"sh -c 'cat > .git/part && id=$(sha256sum < .git/part | cut -c1-64) && size=$(($(wc -c < .git/part))) && printf \"version https://git-lfs.github.com/spec/v1\noid sha256:%s\nsize %s\n\" $id $size'"#;
    let smudge = r#"sh -c 'cat; [ \"$GIT_LFS_SKIP_SMUDGE\" = 1 ] || { echo missing protocol >&2; exit 1; }'"#;
    fs::write(
        home.path().join(".gitconfig"),
        format!(
            "[filter \"lfs\"]\n\tclean = \"{clean}\"\n\tsmudge = \"{smudge}\"\n\trequired = true\n"
        ),
    )
    .unwrap();
    let run = |cwd: &Path, args: &[&str]| {
        let out = world
            .trunk(cwd)
            .env("HOME", home.path())
            .args(args)
            .output();
        support::world::good(args, out.unwrap())
    };
    let scan = noise(61, 9 * MIB);
    ada.write(
        ".gitattributes",
        "*.e57 filter=lfs diff=lfs merge=lfs -text\n",
    );
    ada.write("scan.e57", &scan);
    ada.ok(&["commit", "-m", "A scan"]);
    ada.ok(&["push"]);
    run(world.folder.path(), &["clone", "motor", "bo"]);
    let bo = world.at(&world.folder.path().join("bo"));
    assert!(same(&bo, "scan.e57", &scan));
    let said = run(&bo.1, &["status"]);
    assert!(!said.contains("scan.e57"), "{said}");
}

#[test]
fn work_goes_on_without_contents_that_are_only_in_the_cloud() {
    let (world, ada, bo, model) = shared(41, 9 * MIB);
    let (ada, bo) = (world.at(&ada), world.at(&bo));
    let other = [b"#0=SIDE;\n", &model[..]].concat();
    ada.ok(&["branch", "side"]);
    ada.ok(&["switch", "side"]);
    ada.write("model.step", &other);
    ada.save("notes.csv", "1,side\n", "Aside");
    ada.ok(&["push"]);
    bo.ok(&["fetch"]);
    bo.ok(&["branch", "side", "trunk/side"]);
    let run = |args: &[&str]| {
        let out = world
            .trunk(&bo.1)
            .env("TRUNK_WAIT", "1")
            .args(args)
            .output();
        let out = out.unwrap();
        let words = [&out.stdout[..], &out.stderr].concat();
        (out.status.success(), String::from_utf8(words).unwrap())
    };
    let away = json!([{ "path": "model.step", "size": other.len(), "wanted": true }]);
    // Nobody has to wait for the network to move on, and the file is not taken for deleted.
    world.service.state().down = true;
    for args in [&["switch", "side"][..], &["merge", "side"]] {
        let (done, said) = run(args);
        assert!(
            done && said.contains("Only in the cloud: model.step, 9.4 MB."),
            "{args:?}: {said}"
        );
        assert!(!bo.1.join("model.step").exists());
        assert_eq!(bo.read("notes.csv"), "1,side\n");
        let status = bo.json(&["status"]);
        assert_eq!((&status["files"], &status["away"]), (&json!([]), &away));
        assert_eq!(bo.git(&["status", "--porcelain"]), "");
        let refused = run(&["export-file", "HEAD", "model.step", "--output", "x.step"]);
        assert!(!refused.0 && !bo.1.join("x.step").exists(), "{}", refused.1);
        // What is here comes back at once.
        assert!(run(&["switch", "main"]).0);
        assert!(args[0] == "merge" || same(&bo, "model.step", &model));
    }
    // A revision made in the meantime keeps the file, and the next command with a connection brings it.
    bo.save("README.md", "Amplifier 4\n", "Without the model");
    world.service.state().down = false;
    bo.ok(&["pull"]);
    assert!(same(&bo, "model.step", &other));
    bo.ok(&["push"]);
    assert!(same(&world.clone("cy"), "model.step", &other));
}

/// Commands that are stopped the hard way, each at another moment of the time that it takes.
struct Killer<'w> {
    world: &'w World,
    round: u32,
    stopped: u32,
    takes: BTreeMap<String, Duration>,
}

impl Killer<'_> {
    fn kill(&mut self, copy: &Copy, args: &[&str]) {
        self.round += 1;
        let takes = self.takes.get(args[0]).copied();
        let share = (f64::from(self.round) * 0.618).fract();
        let mut child = self
            .world
            .trunk(&copy.1)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(takes.unwrap_or(Duration::from_millis(100)).mul_f64(share));
        self.stopped += u32::from(child.try_wait().unwrap().is_none());
        child.kill().ok();
        child.wait().unwrap();
    }
    fn finish(&mut self, copy: &Copy, args: &[&str]) {
        let start = Instant::now();
        copy.ok(args);
        self.takes.insert(args[0].into(), start.elapsed());
    }
}

#[test]
fn every_step_can_be_killed_and_done_again() {
    let (world, ada, bo, mut model) = shared(23, 10 * MIB);
    let (ada, bo) = (world.at(&ada), world.at(&bo));
    let mut killer = Killer {
        world: &world,
        round: 0,
        stopped: 0,
        takes: BTreeMap::new(),
    };
    let rounds = 8;
    for round in 0..rounds {
        let at = round * MIB + 1000;
        model.splice(at..at, noise(100 + round as u64, 700_000));
        ada.write("model.step", &model);
        let message = format!("Round {round}");
        let commit = ["commit", "-m", &message];
        killer.kill(&ada, &commit);
        let saved = !ada.ok(&["status"]).contains("model.step");
        if !saved {
            killer.finish(&ada, &commit);
        }
        assert_eq!(
            ada.git(&["log", "-1", "--format=%s"]).trim(),
            message,
            "round {round}"
        );
        killer.kill(&ada, &["push"]);
        killer.finish(&ada, &["push"]);
        killer.kill(&bo, &["pull"]);
        bo.ok(&["status"]);
        killer.finish(&bo, &["pull"]);
        assert!(same(&bo, "model.step", &model), "round {round}");
        for copy in [&ada, &bo] {
            assert_eq!(copy.git(&["status", "--porcelain"]), "", "round {round}");
            assert!(
                !copy.ok(&["status"]).contains("model.step"),
                "round {round}"
            );
        }
    }
    assert!(
        killer.stopped > 8,
        "only {} commands were stopped in the middle",
        killer.stopped
    );
    for copy in [&ada, &bo] {
        copy.git(&["fsck", "--full", "--strict"]);
        let store = copy.1.join(".git/trunk/large");
        let left = fs::read_dir(&store).unwrap().map(|e| e.unwrap());
        assert!(!left
            .into_iter()
            .any(|e| e.file_name().to_string_lossy().starts_with("making-")));
        for folder in ["new", "parts"] {
            let left = fs::read_dir(store.join(folder)).map_or(0, Iterator::count);
            assert_eq!(left, 0, "{folder}");
        }
    }
    // Every version is whole in the project, also for somebody who comes now.
    let cy = world.clone("cy");
    assert!(same(&cy, "model.step", &model));
    let old = world.folder.path().join("old.step");
    let first = format!("HEAD~{rounds}");
    let export = ["export-file", &first, "model.step", "--output"];
    cy.ok(&[&export[..], &[old.to_str().unwrap()]].concat());
    assert!(fs::read(&old).unwrap() == step(23, 10 * MIB));
}

#[test]
fn a_switch_can_be_killed_at_any_moment() {
    let (world, ada, _, model) = shared(24, 9 * MIB);
    let ada = world.at(&ada);
    let other = [b"#0=FIRST;\n", &model[..]].concat();
    let (kept, gone, new) = (noise(25, 8 * MIB), noise(26, 9 * MIB), noise(27, 8 * MIB));
    ada.write("scans/kept.e57", &kept);
    ada.write("scans/gone.e57", &gone);
    ada.save("notes.csv", "1,main\n", "On main");
    ada.ok(&["branch", "other"]);
    ada.ok(&["switch", "other"]);
    ada.write("model.step", &other);
    ada.write("more/new.e57", &new);
    fs::remove_file(ada.1.join("scans/gone.e57")).unwrap();
    ada.save("notes.csv", "1,other\n", "On the other branch");
    ada.ok(&["switch", "main"]);
    ada.ok(&["switch", "other"]);
    // How long a switch changes files on this computer, to stop it at moments that are spread over all of that time.
    let note = ada.1.join(".git/trunk/update.json");
    let mut child = world
        .trunk(&ada.1)
        .args(["switch", "main"])
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    while !note.exists() && child.try_wait().unwrap().is_none() {
        std::hint::spin_loop();
    }
    let start = Instant::now();
    while note.exists() {
        std::hint::spin_loop();
    }
    let mut takes = start.elapsed();
    assert!(child.wait().unwrap().success());
    let mut half = 0;
    for round in 0..24 {
        let here = ada.git(&["branch", "--show-current"]);
        let target = if here.trim() == "main" {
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
        while !note.exists() && child.try_wait().unwrap().is_none() {
            std::hint::spin_loop();
        }
        std::thread::sleep(takes.mul_f64((f64::from(round) * 0.618).fract()));
        child.kill().unwrap();
        child.wait().unwrap();
        if note.exists() {
            half += 1;
        } else {
            takes = takes.mul_f64(0.8); // it was too late, and stopping it takes a moment as well
        }
        let status = ada.json(&["status"]);
        assert_eq!(
            (&status["files"], &status["away"]),
            (&json!([]), &json!(null)),
            "round {round}"
        );
        assert_eq!(ada.git(&["status", "--porcelain"]), "", "round {round}");
        let main = ada.git(&["branch", "--show-current"]).trim() == "main";
        assert!(
            same(&ada, "model.step", if main { &model } else { &other })
                && same(&ada, "scans/kept.e57", &kept)
                && ada.1.join("scans/gone.e57").exists() == main
                && ada.1.join("more").exists() != main,
            "round {round}, on main: {main}"
        );
        assert!(if main {
            same(&ada, "scans/gone.e57", &gone)
        } else {
            same(&ada, "more/new.e57", &new)
        });
    }
    assert!(half > 3, "only {half} of 24 rounds stopped in the middle");
}

/// Run a command to its end and tell the most memory it had, in MiB. Linux knows that while the command still runs.
fn memory_of(mut command: std::process::Command) -> u64 {
    let mut child = command.stdout(Stdio::null()).spawn().unwrap();
    let mut most = 0;
    loop {
        let status = fs::read_to_string(format!("/proc/{}/status", child.id())).unwrap_or_default();
        let line = status.lines().find_map(|line| line.strip_prefix("VmHWM:"));
        most = most.max(line.map_or(0, |line| {
            line.trim().trim_end_matches(" kB").parse().unwrap()
        }));
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success());
            return most / 1024;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Needs 6 GB of room and a few minutes: `cargo test --release --features development-api --test large -- --ignored`
#[test]
#[ignore]
fn five_gigabytes_need_little_memory() {
    use std::io::{Seek, SeekFrom, Write};
    let (world, ada) = World::new();
    let path = ada.join("scan.e57");
    let mut file = File::create(&path).unwrap();
    // A fifth has contents, the rest are zeros that take no room.
    for n in 0..250u64 {
        file.seek(SeekFrom::Start(n * 20_000_000)).unwrap();
        file.write_all(&noise(n, 4_000_000)).unwrap();
    }
    file.set_len(5_000_000_000).unwrap();
    drop(file);
    let run = |folder: &Path, args: &[&str]| {
        let mut command = world.trunk(folder);
        command.args(args);
        let memory = memory_of(command);
        println!("{args:?}: {memory} MiB");
        assert!(memory < 200, "{args:?} took {memory} MiB");
    };
    run(&ada, &["commit", "-m", "Scan"]);
    run(&ada, &["push"]);
    run(world.folder.path(), &["clone", "motor", "bo"]);
    let mut file = File::options().write(true).open(&path).unwrap();
    file.seek(SeekFrom::Start(2_500_000_100)).unwrap();
    file.write_all(b"another value").unwrap();
    drop(file);
    run(&ada, &["commit", "-m", "One value"]);
    run(&ada, &["push"]);
    run(&world.folder.path().join("bo"), &["pull"]);
    let sum = |path: &Path| {
        std::process::Command::new("sha256sum")
            .arg(path)
            .output()
            .unwrap()
            .stdout[..64]
            .to_vec()
    };
    assert_eq!(sum(&path), sum(&world.folder.path().join("bo/scan.e57")));
}

/// 16.8 GB in 2,000 files, of which half a gigabyte is not zeros.
#[test]
#[ignore]
fn two_thousand_large_files_travel_together() {
    let (world, ada) = World::new();
    let copy = world.at(&ada);
    for n in 0..2000u64 {
        let path = ada.join(format!("scans/{}/{n}.e57", n % 40));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, noise(n, 250_000)).unwrap();
        File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len(8_400_000)
            .unwrap();
    }
    let run = |folder: &Path, args: &[&str]| {
        let start = Instant::now();
        let mut command = world.trunk(folder);
        command.args(args);
        let memory = memory_of(command);
        println!(
            "{args:?}: {:.1} s, {memory} MiB, {} requests",
            start.elapsed().as_secs_f64(),
            world.service.requests("")
        );
        assert!(memory < 200, "{args:?} took {memory} MiB");
    };
    run(&ada, &["commit", "-m", "Scans"]);
    run(&ada, &["push"]);
    run(world.folder.path(), &["clone", "motor", "bo"]);
    copy.write("scans/7/7.e57", noise(9, 8_400_000));
    run(&ada, &["status"]);
    run(&ada, &["commit", "-m", "One of them"]);
    run(&ada, &["push"]);
    let bo = world.at(&world.folder.path().join("bo"));
    run(&bo.1, &["pull"]);
    run(&bo.1, &["status"]);
    for n in [0, 7, 1234, 1999] {
        let name = format!("scans/{}/{n}.e57", n % 40);
        assert!(
            fs::read(copy.1.join(&name)).unwrap() == fs::read(bo.1.join(&name)).unwrap(),
            "{name}"
        );
    }
}
