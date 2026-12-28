//! Sharing between copies, when everything works and when it does not.
#![cfg(feature = "development-api")]
mod support;
use serde_json::json;
use std::{fs, process::Stdio, time::Duration};
use support::{
    service::Fault,
    world::{good, Copy, World},
};

#[test]
fn two_copies_share_through_one_request_each() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let bo = world.clone("bo");
    assert_eq!(bo.read("amp.cir"), ada.read("amp.cir"));
    bo.save(
        "amp.cir",
        "R1 in out 2k\nR2 out 0 1k\nC1 out 0 1u\nV1 in 0 1\n.end\n",
        "Double R1",
    );
    assert!(bo
        .ok(&["status"])
        .contains("1 commit to push, checked just now"));
    world.service.requests("");
    assert!(bo.ok(&["push"]).contains("Pushed 1 commit to main."));
    assert_eq!(world.service.requests(""), 1, "a push is one request");
    assert!(bo.ok(&["status"]).contains("Up to date with the project"));
    assert_eq!(bo.ok(&["fetch"]), "Nothing new on the project.\n");
    assert!(
        world.service.state().packs.last().unwrap().len() < 600,
        "only the change travels"
    );

    assert_eq!(ada.ok(&["fetch"]), "main: 1 commit to pull\n");
    assert!(ada.ok(&["status"]).contains("1 commit to pull"));
    world.service.requests("");
    let said = ada.ok(&["pull"]);
    assert_eq!(world.service.requests(""), 1, "a pull is one request");
    assert!(
        said.contains("Pulled 1 commit into main.")
            && said.contains("bo: Double R1")
            && said.contains("M  amp.cir"),
        "{said}"
    );
    assert!(ada.read("amp.cir").contains("2k"));
    // A push without anything to send only looks, and says when there is something to bring.
    world.service.requests("");
    assert_eq!(ada.ok(&["push"]), "main is up to date on the project.\n");
    assert_eq!(
        (
            world.service.requests("trunk/sync"),
            world.service.requests("trunk/push")
        ),
        (1, 0)
    );
    bo.save("README.md", "Newer\n", "Words");
    bo.ok(&["push"]);
    assert_eq!(
        ada.ok(&["push"]),
        "The project has everything on your main, and 1 commit more. Run trunk pull.\n"
    );
    ada.ok(&["pull"]);
    let status = ada.json(&["status"]);
    assert_eq!(
        (
            &status["sync"]["push"],
            &status["sync"]["pull"],
            &status["sync"]["shared"]
        ),
        (&json!(0), &json!(0), &json!(true))
    );
    ada.git(&["fsck", "--full", "--strict"]);
}

#[test]
fn a_lost_answer_does_not_push_twice() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    ada.save("amp.cir", "R1 in out 3k\n", "Triple");
    world.service.requests("");
    world.service.fault("trunk/push", Fault::LoseAnswer);
    let out = ada.run(&["push"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stderr).contains("Trying again in"));
    assert_eq!(world.service.requests("trunk/push"), 2);
    let (version, packs) = {
        let state = world.service.state();
        (state.version, state.packs.len())
    };
    assert_eq!((version, packs), (2, 2));
    assert_eq!(ada.ok(&["fetch"]), "Nothing new on the project.\n");
    assert_eq!(
        world.service.requests("cursor=2"),
        1,
        "the cursor moved with the push whose answer was lost"
    );
}

#[test]
fn two_people_push_at_once_and_both_changes_survive() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let bo = world.clone("bo");
    ada.save(
        "amp.cir",
        "R1 in out 5k\nR2 out 0 1k\nC1 out 0 1u\nV1 in 0 1\n.end\n",
        "Ada's R1",
    );
    bo.save(
        "amp.cir",
        "R1 in out 1k\nR2 out 0 1k\nC1 out 0 1u\nV1 in 0 9\n.end\n",
        "Bo's source",
    );
    let both: Vec<_> = [&ada, &bo]
        .map(|c| {
            world
                .trunk(&c.1)
                .arg("push")
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap()
        })
        .into_iter()
        .map(|c| c.wait_with_output().unwrap())
        .collect();
    let codes: Vec<_> = both.iter().map(|o| o.status.code().unwrap()).collect();
    assert!(codes == [0, 4] || codes == [4, 0], "{codes:?}");
    let late = if codes[0] == 4 {
        (&ada, &both[0])
    } else {
        (&bo, &both[1])
    };
    assert!(String::from_utf8_lossy(&late.1.stderr)
        .contains("Someone pushed to main before you. Run trunk pull, then trunk push."));
    let late = late.0;
    let words = late.bad(&["pull"], 4);
    assert!(
        words.contains("1 commit here, 1 commit there")
            && words.contains(
                "amp.cir changed on both sides, in different places, so trunk pull --merge"
            ),
        "{words}"
    );
    assert!(late
        .ok(&["pull", "--merge"])
        .contains("Combined your revisions with 1 commit"));
    assert!(late.read("amp.cir").contains("5k") && late.read("amp.cir").contains("V1 in 0 9"));
    late.ok(&["push"]);
    let early = if codes[0] == 0 { &ada } else { &bo };
    early.ok(&["pull"]);
    assert_eq!(early.read("amp.cir"), late.read("amp.cir"));
}

#[test]
fn a_real_conflict_names_the_file_and_the_next_command() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let bo = world.clone("bo");
    ada.save("amp.cir", "R1 in out 5k\n", "Ada");
    ada.ok(&["push"]);
    bo.save("amp.cir", "R1 in out 7k\n", "Bo");
    let words = bo.bad(&["pull"], 4);
    assert!(
        words.contains(
            "Run trunk pull --merge: it combines everything else and asks you about that."
        ),
        "{words}"
    );
    let words = bo.bad(&["pull", "--merge"], 4);
    assert!(
        words.contains("amp.cir") && words.contains("trunk resolve -- FILE"),
        "{words}"
    );
    bo.write("amp.cir", "R1 in out 6k\n");
    bo.ok(&["resolve", "--", "amp.cir"]);
    bo.ok(&["merge", "--continue"]);
    bo.ok(&["push"]);
    ada.ok(&["pull"]);
    assert_eq!(ada.read("amp.cir"), "R1 in out 6k\n");
}

#[test]
fn edits_that_are_not_committed_survive_a_pull() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let bo = world.clone("bo");
    bo.save("README.md", "Better words\n", "Words");
    bo.ok(&["push"]);
    ada.write("amp.cir", "my unfinished edit\n");
    ada.ok(&["pull"]);
    assert_eq!(
        (ada.read("amp.cir"), ada.read("README.md")),
        ("my unfinished edit\n".into(), "Better words\n".into())
    );
    bo.save("amp.cir", "R1 in out 9k\n", "Nine");
    bo.ok(&["push"]);
    let words = ada.bad(&["pull"], 4);
    assert!(
        words.contains("You changed amp.cir and have not committed it"),
        "{words}"
    );
    assert_eq!(ada.read("amp.cir"), "my unfinished edit\n");
}

#[test]
fn branches_tags_force_and_delete() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let bo = world.clone("bo");
    ada.ok(&["branch", "filter"]);
    ada.ok(&["switch", "filter"]);
    ada.save("filter.cir", "L1\n", "Filter");
    ada.ok(&["push", "filter"]);
    ada.ok(&["tag", "-a", "v1", "-m", "Qualified"]);
    assert!(ada.ok(&["push", "--tags"]).contains("Pushed v1."));
    assert_eq!(
        ada.ok(&["push", "--tags"]),
        "Every tag is on the project already.\n"
    );
    let said = bo.ok(&["fetch"]);
    assert!(
        said.contains("filter: new branch on the project") && said.contains("v1: new tag"),
        "{said}"
    );
    bo.ok(&["branch", "filter", "trunk/filter"]);
    assert_eq!(bo.git(&["cat-file", "-t", "v1"]), "tag\n");

    // Rewriting needs --force, and even that only replaces what this copy has seen.
    ada.git(&["commit", "-q", "--amend", "-m", "Filter, rewritten"]);
    ada.ok(&["push", "--force"]);
    assert!(bo
        .ok(&["fetch"])
        .contains("filter: replaced on the project, with 1 commit you do not have"));
    bo.ok(&["switch", "filter"]);
    bo.save("filter.cir", "L2\n", "Bo's filter");
    let words = bo.bad(&["pull"], 4);
    assert!(words.contains("2 commits here, 1 commit there"), "{words}");
    ada.save("filter.cir", "L3\n", "Third");
    ada.ok(&["push"]);
    let words = bo.bad(&["push", "--force"], 4);
    assert!(
        words.contains("moved on the project since you last looked"),
        "{words}"
    );

    // A deleted branch goes from the project and from everyone's view of it, never from their own branches. The new
    // branch needs the name of the old one as a folder.
    ada.ok(&["switch", "main"]);
    assert!(ada
        .ok(&["push", "--delete", "filter"])
        .contains("Deleted filter on the project. Your own branch stays."));
    ada.ok(&["branch", "-m", "filter", "filter-old"]);
    ada.ok(&["branch", "filter/low"]);
    ada.ok(&["push", "filter/low"]);
    let said = bo.ok(&["fetch"]);
    assert!(
        said.contains("filter: deleted on the project. Your own branch stays.")
            && said.contains("filter/low: new branch"),
        "{said}"
    );
    assert!(bo.ok(&["branch"]).contains("* filter\n"));
    assert!(bo
        .bad(&["push", "--delete", "filter"], 1)
        .contains("no branch called filter"));
}

#[test]
fn a_busy_service_is_waited_for_and_an_absent_one_is_named() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    ada.save("amp.cir", "R1\n", "One");
    let busy = |code: &str| json!({ "detail": { "code": code, "message": "Trunk is very busy. Your client will try again." } });
    world
        .service
        .fault("trunk/push", Fault::Status(503, busy("busy"), Some(1)));
    world
        .service
        .fault("trunk/push", Fault::Status(502, json!("bad gateway"), None));
    world.service.fault("trunk/push", Fault::Hang);
    world
        .service
        .fault("trunk/push", Fault::Status(429, busy("rate_limited"), None));
    world.service.requests("");
    let out = ada.run(&["push"]);
    let words = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{words}");
    assert_eq!(world.service.requests("trunk/push"), 5);
    assert!(
        words.contains("very busy")
            && words.contains("not available right now")
            && words.contains("cannot be reached"),
        "{words}"
    );
    // A pause that is longer than anybody waits is not waited for.
    world.service.fault(
        "trunk/sync",
        Fault::Status(
            503,
            json!({ "detail": { "code": "paused", "message": "Trunk is not enabled." } }),
            Some(300),
        ),
    );
    assert!(ada.bad(&["fetch"], 5).contains("Trunk is not enabled."));
    let absent = world
        .trunk(&ada.1)
        .env("TRUNK_API_URL", "http://127.0.0.1:9")
        .env("TRUNK_WAIT", "0")
        .args(["project", "list"])
        .output()
        .unwrap();
    assert_eq!(absent.status.code(), Some(5));
    assert!(String::from_utf8_lossy(&absent.stderr)
        .contains("Eng Academi cannot be reached. Check your connection."));
}

#[test]
fn damaged_or_refused_answers_change_nothing() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let bo = world.clone("bo");
    ada.save("amp.cir", "R1\n", "One");
    ada.ok(&["push"]);
    let before = (
        bo.git(&["for-each-ref"]),
        bo.read("amp.cir"),
        bo.read(".git/trunk/sync.json"),
    );
    world.service.state().damage = true;
    assert!(bo.bad(&["pull"], 1).contains("arrived damaged"));
    world.service.state().damage = false;
    world.service.state().not_found = true;
    let words = bo.bad(&["pull"], 1);
    assert!(
        words.contains(
            "your account cannot see it any more. Your copy on this computer is untouched."
        ),
        "{words}"
    );
    assert_eq!(
        (
            bo.git(&["for-each-ref"]),
            bo.read("amp.cir"),
            bo.read(".git/trunk/sync.json")
        ),
        before
    );
    bo.save("amp.cir", "still mine\n", "Local work goes on");
    world.service.state().not_found = false;
    assert!(bo.bad(&["pull"], 4).contains("both moved on"));
}

#[test]
fn large_parts_arrive_through_links_that_break_and_end() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    world.service.state().inline = 0;
    let noise = |seed: u64| -> Vec<u8> {
        let mut x = seed;
        (0..700_000)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x as u8
            })
            .collect()
    };
    for n in 1..5u64 {
        ada.write(&format!("results/{n}.raw"), noise(n));
        ada.ok(&["commit", "-m", "Results"]);
        ada.ok(&["push"]);
    }
    world.service.requests("");
    world
        .service
        .fault("trunk/packs/3", Fault::CutPack(300_000));
    world
        .service
        .fault("signed/2", Fault::Status(403, json!("expired"), None));
    let bo = world.clone("bo");
    assert_eq!(fs::read(bo.1.join("results/4.raw")).unwrap(), noise(4));
    let log = world.service.state().log.clone();
    assert_eq!(
        log.iter().filter(|l| l.contains("trunk/sync")).count(),
        2,
        "new links after one had ended: {log:?}"
    );
    assert_eq!(bo.git(&["status", "--porcelain"]), "");
    bo.git(&["fsck", "--full", "--strict"]);
    assert!(!bo.1.join(".git/trunk/incoming").exists());
}

#[test]
fn what_git_cleaned_up_is_brought_again() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    ada.ok(&["branch", "idea"]);
    ada.ok(&["switch", "idea"]);
    ada.save("idea.cir", &"X1 a b c model\n".repeat(200), "Idea");
    ada.ok(&["push"]);
    let bo = world.clone("bo");
    ada.ok(&["push", "--delete", "idea"]);
    bo.ok(&["fetch"]);
    bo.git(&["reflog", "expire", "--expire=now", "--all"]);
    bo.git(&["gc", "-q", "--prune=now"]);
    ada.save("idea.cir", &"X1 a b c model\n".repeat(201), "Idea again");
    ada.ok(&["push"]);
    assert!(bo.ok(&["fetch"]).contains("idea: new branch"));
    bo.ok(&["branch", "idea", "trunk/idea"]);
    bo.ok(&["switch", "idea"]);
    assert_eq!(bo.read("idea.cir").lines().count(), 201);
    bo.git(&["fsck", "--full", "--strict"]);
    // The other way round: this copy believes the project has something that it lost.
    world.service.git(&["gc", "-q", "--prune=now"]);
    bo.save("idea.cir", "short\n", "Shorter");
    bo.ok(&["push"]);
}

#[test]
fn two_hundred_branches() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let main = ada.git(&["rev-parse", "main"]);
    for n in 0..200 {
        world
            .service
            .state()
            .refs
            .insert(format!("refs/heads/case/{n}"), main.trim().into());
    }
    world.service.state().version += 1;
    assert_eq!(ada.ok(&["fetch"]).lines().count(), 200);
    let bo = world.clone("bo");
    assert_eq!(
        bo.git(&["for-each-ref", "refs/remotes/trunk"])
            .lines()
            .count(),
        201
    );
    assert_eq!(bo.ok(&["branch"]), "* main\n");
}

#[test]
fn a_killed_clone_leaves_nothing_in_the_way() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    world.service.state().inline = 0;
    for n in 0..300 {
        ada.write(&format!("part {n}.csv"), format!("{n},1\n").repeat(400));
    }
    ada.ok(&["commit", "-m", "Many files"]);
    ada.ok(&["push"]);
    for round in 0..25u64 {
        let mut child = world
            .trunk(world.folder.path())
            .args(["clone", "motor", "copy"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(round * 4));
        child.kill().unwrap();
        let finished = child.wait().unwrap().success();
        let copy = world.folder.path().join("copy");
        assert_eq!(
            copy.exists(),
            finished || copy.join("README.md").exists(),
            "round {round}"
        );
        if copy.exists() {
            fs::remove_dir_all(copy).unwrap();
        }
    }
    let copy = world.clone("copy");
    assert_eq!(copy.git(&["status", "--porcelain"]), "");
    copy.git(&["fsck", "--full", "--strict"]);
    let hidden: Vec<_> = fs::read_dir(world.folder.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .filter(|n| n.to_string_lossy().starts_with('.'))
        .collect();
    assert!(hidden.is_empty(), "{hidden:?}");
}

#[test]
fn a_clone_can_start_on_another_branch_and_refuses_an_existing_folder() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    ada.ok(&["branch", "hot"]);
    ada.ok(&["push", "hot"]);
    let clone = |args: &[&str]| {
        world
            .trunk(world.folder.path())
            .arg("clone")
            .args(args)
            .output()
            .unwrap()
    };
    good(&["clone"], clone(&["--branch", "hot", "motor", "hot copy"]));
    assert_eq!(
        world
            .at(&world.folder.path().join("hot copy"))
            .git(&["branch", "--show-current"]),
        "hot\n"
    );
    let refused = clone(&["--branch", "cold", "motor", "other"]);
    assert!(String::from_utf8_lossy(&refused.stderr)
        .contains("no branch called cold. It has hot and main."));
    assert!(
        !world.folder.path().join("other").exists()
            && !world.folder.path().join(".trunk-clone-other").exists()
    );
    assert!(
        String::from_utf8_lossy(&clone(&["motor", "hot copy"]).stderr).contains("already exists")
    );
}

#[test]
fn compare_shows_this_computer_next_to_the_cloud() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let bo = world.clone("bo");
    bo.write("notes.txt", "from Bo\n");
    bo.save("amp.cir", "R1 in out 2k\n", "Bo's amplifier");
    bo.ok(&["push"]);
    ada.write("probe.cir", "V2\n");
    ada.save("amp.cir", "R1 in out 4k\n", "Ada's amplifier");
    ada.write("amp.cir", "R1 in out 4k7\n");
    ada.write("new.csv", "1,2\n");
    fs::remove_file(ada.1.join("README.md")).unwrap();

    let said = ada.ok(&["compare"]);
    for words in [
        "main here and in the cloud, checked just now",
        "You would push 1 commit\n",
        "Ada, just now: Ada's amplifier",
        "You would pull 1 commit\n",
        "bo, just now: Bo's amplifier",
        "Changed here\n  README.md  (deleted here, not committed)\n  new.csv  (new, not committed)\n  probe.cir  (new)\n",
        "Changed in the cloud\n  notes.txt  (new, bo in the cloud just now)\n",
        "Changed on both sides\n  amp.cir  (changed, not committed, bo in the cloud just now)\n",
        "trunk commit -m TEXT saves your changes, then trunk sync shares them.",
    ] {
        assert!(said.contains(words), "missing {words:?} in\n{said}");
    }

    let facts = ada.json(&["compare"]);
    assert_eq!(
        (
            &facts["push"],
            &facts["pull"],
            &facts["branch"],
            &facts["cloud_branch"]
        ),
        (&json!(1), &json!(1), &json!("main"), &json!("main"))
    );
    let file = |name: &str| {
        facts["files"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["path"] == name)
            .unwrap()
            .clone()
    };
    let amp = file("amp.cir");
    let blob = |copy: &Copy, name: &str| copy.git(&["hash-object", name]).trim().to_owned();
    assert_eq!(amp["working"]["oid"], blob(&ada, "amp.cir"));
    assert_eq!(
        amp["committed"]["oid"],
        ada.git(&["rev-parse", "HEAD:amp.cir"]).trim()
    );
    assert_eq!(amp["cloud"]["oid"], blob(&bo, "amp.cir"));
    assert_eq!(
        (&amp["changed"], &amp["cloud_subject"]),
        (&json!("both"), &json!("Bo's amplifier"))
    );
    let gone = file("README.md");
    assert!(
        gone["working"].is_null() && gone["committed"].is_object() && gone["cloud"].is_object()
    );

    let diff = ada.ok(&["compare", "cloud", "amp.cir"]);
    assert!(
        diff.contains("-R1 in out 2k")
            && diff.contains("+R1 in out 4k7")
            && !diff.contains("new.csv"),
        "{diff}"
    );
    assert!(ada.ok(&["diff", "cloud"]).contains("+1,2"));

    // Out of reach or signed out, the last look still answers and says so.
    world.service.fault("trunk/sync", Fault::Hang);
    assert!(ada
        .ok(&["compare"])
        .contains("You are offline, so this is the last known state of the cloud."));
    let out = world
        .trunk(&ada.1)
        .env_remove("TRUNK_TOKEN")
        .env("TRUNK_CREDENTIAL_FILE", "/nonexistent")
        .arg("compare")
        .output()
        .unwrap();
    assert!(good(&["compare"], out).contains("Sign in with trunk auth login to look again."));
}

#[test]
fn a_new_branch_is_compared_with_the_main_one() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    ada.ok(&["branch", "hot"]);
    ada.ok(&["switch", "hot"]);
    assert!(ada.ok(&["compare"]).contains("hot is not in the cloud yet. Compared with main there, checked just now\nThe same on both sides."));
    ada.save("hot.cir", "T=85\n", "Hot");
    let said = ada.ok(&["compare"]);
    assert!(
        said.contains("You would push 1 commit")
            && said.contains("hot.cir  (new)")
            && said.contains("trunk push shares your revisions."),
        "{said}"
    );
    ada.ok(&["push"]);
    assert!(ada
        .ok(&["compare"])
        .contains("hot here and in the cloud, checked just now\nThe same on both sides."));
}

/// Files that Git keeps itself, together more than fits one request, and nothing that compression could shrink.
fn save_many(copy: &Copy, contents: &[u8]) {
    for (n, part) in contents.chunks(7 * 1024 * 1024).enumerate() {
        copy.write(&format!("results/sweep {n}.raw"), part);
    }
    copy.ok(&["commit", "-m", "Large sweeps"]);
}

fn large(seed: u64) -> Vec<u8> {
    let mut state = seed | 1;
    let next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state.to_le_bytes()
    };
    std::iter::repeat_with(next)
        .take(27 * 1024 * 1024 / 8)
        .flatten()
        .collect()
}

#[test]
fn a_large_push_goes_on_where_it_stopped() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let results = large(7);
    save_many(&ada, &results);
    world.service.requests("");
    // One part is refused by the storage service, one connection breaks, and then Trunk itself is killed.
    world
        .service
        .fault("PUT /signed-part/0/2", Fault::Status(403, json!({}), None));
    world.service.fault("/parts/3", Fault::Hang);
    world.service.fault(
        "POST /community/projects/motor/trunk/push",
        Fault::Status(503, json!({}), Some(30)),
    );
    let mut child = world
        .trunk(&ada.1)
        .args(["push"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    for _ in 0..300 {
        if world.service.state().faults.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    child.kill().unwrap();
    child.wait().unwrap();
    assert_eq!(world.service.state().uploads.len(), 1);
    assert_eq!(world.service.state().uploads[0].parts.len(), 6);
    world.service.state().uploads[0].parts.remove(&5);
    world.service.requests("");
    assert!(ada.ok(&["push"]).contains("Pushed 1 commit to main."));
    let sent = std::mem::take(&mut world.service.state().log);
    assert_eq!(
        sent.iter().filter(|line| line.starts_with("PUT")).count(),
        1,
        "{sent:?}"
    );
    assert_eq!(
        world.service.state().uploads.len(),
        1,
        "the same files are the same upload"
    );
    assert!(!ada.1.join(".git/trunk/outgoing.pack").exists());
    let bo = world.clone("bo");
    let arrived = |n| fs::read(bo.1.join(format!("results/sweep {n}.raw"))).unwrap();
    assert!((0..4).flat_map(arrived).collect::<Vec<u8>>() == results);
}

#[test]
fn a_large_push_that_came_too_late_is_cancelled() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let bo = world.clone("bo");
    ada.save("README.md", "Ada was faster\n", "Words");
    save_many(&bo, &large(9));
    ada.ok(&["push"]);
    assert!(bo
        .bad(&["push"], 4)
        .contains("Someone pushed to main before you. Run trunk pull, then trunk push."));
    assert!(
        world.service.state().uploads[0].cancelled
            && !bo.1.join(".git/trunk/outgoing.pack").exists()
    );
    bo.ok(&["pull", "--merge"]);
    // The answer gets lost, so the same push comes twice and counts once.
    world.service.fault(
        "POST /community/projects/motor/trunk/push",
        Fault::LoseAnswer,
    );
    bo.ok(&["push"]);
    assert_eq!(world.service.state().packs.len(), 3);
    ada.ok(&["pull"]);
    assert_eq!(
        ada.git(&["rev-parse", "HEAD"]),
        bo.git(&["rev-parse", "HEAD"])
    );
}

/// A folder that somebody worked in before there was a project.
fn older<'w>(world: &'w World, name: &str) -> Copy<'w> {
    let folder = world.folder.path().join(name);
    std::fs::create_dir(&folder).unwrap();
    let copy = world.at(&folder);
    copy.write("board/driver.kicad_pcb", "(kicad_pcb)\n");
    copy
}

/// What Trunk 0.5 leaves in a folder: the project's address and the revisions. It never noted a push, so what the copy knows of
/// the project's branch is from the last pull, or nothing at all.
fn as_trunk_0_5_leaves_it(copy: &Copy, last_pull: Option<&str>) {
    std::fs::remove_dir_all(copy.1.join(".git/trunk")).unwrap();
    let branch = "refs/remotes/trunk/main";
    match last_pull {
        Some(id) => copy.git(&["update-ref", branch, id]),
        None => copy.git(&["update-ref", "-d", branch]),
    };
}

#[test]
fn a_folder_of_an_older_trunk_pushes_at_once() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let first = ada.git(&["rev-parse", "HEAD"]);
    ada.save("amp.cir", "R1 in out 2k\n", "Second");
    ada.ok(&["push"]);
    world.service.state().inline = 0; // whatever has to come is a request of its own
    for (n, last_pull) in [None, Some(first.trim())].into_iter().enumerate() {
        as_trunk_0_5_leaves_it(&ada, last_pull);
        ada.save("amp.cir", &format!("R1 in out 3{n}k\n"), "Next");
        world.service.requests("");
        let said = ada.ok(&["push"]);
        assert!(said.starts_with("Pushed 1 commit to main"), "{said}");
        let (all, pushes) = {
            let state = world.service.state();
            let pushes = state.log.iter().filter(|line| line.contains("push"));
            (state.log.len(), pushes.count())
        };
        // One look that brings nothing, because everything is here, and one push.
        assert_eq!((all, pushes), (2, 1));
    }
    // Somebody else was there in the meantime. Only a pull helps then.
    let bo = world.clone("bo");
    bo.save("notes.txt", "Too loud\n", "Notes");
    bo.ok(&["push"]);
    as_trunk_0_5_leaves_it(&ada, None);
    ada.save("amp.cir", "R1 in out 4k\n", "Mine");
    let words = ada.bad(&["push"], 4);
    assert!(
        words.contains("Someone pushed to main before you. Run trunk pull, then trunk push."),
        "{words}"
    );
    ada.ok(&["pull", "--merge"]);
    ada.ok(&["push"]);
}

#[test]
fn a_push_goes_on_when_the_branch_moved_with_revisions_from_here() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let state = ada.1.join(".git/trunk/sync.json");
    let known = std::fs::read(&state).unwrap();
    let there = ada.git(&["rev-parse", "refs/remotes/trunk/main"]);
    ada.save("amp.cir", "R1 in out 2k\n", "Pushed with an older Trunk");
    ada.ok(&["push"]);
    std::fs::write(&state, known).unwrap();
    ada.git(&["update-ref", "refs/remotes/trunk/main", there.trim()]);
    ada.save("amp.cir", "R1 in out 3k\n", "Next");
    let said = ada.ok(&["push"]);
    assert!(said.starts_with("Pushed 1 commit to main"), "{said}");
    let now = world.service.git(&["log", "--format=%s", "main"]);
    assert_eq!(now, "Next\nPushed with an older Trunk\nBaseline\n");
}

#[test]
fn an_archived_project_that_nobody_used_with_trunk_says_so() {
    let (world, _) = World::new();
    {
        let mut state = world.service.state();
        state.refs.clear();
        state.archived = true;
    }
    let archived = "This project is archived. Its designs come into Trunk when it is restored.";
    let whole = world.at(world.folder.path());
    let said = whole.ok(&["clone", "motor", "bo"]);
    assert_eq!(said, format!("Copied motor to bo. {archived}\n"));
    assert_eq!(whole.json(&["clone", "motor", "cy"])["archived"], true);
    let bo = world.at(&world.folder.path().join("bo"));
    assert!(bo.bad(&["pull"], 1).contains(archived));
    let lo = older(&world, "lo");
    assert!(lo
        .ok(&["link", "motor"])
        .starts_with(&format!("Connected to motor.\n{archived}\n")));
}

#[test]
fn a_folder_joins_a_project_without_files() {
    let (world, _) = World::new();
    world.service.state().refs.clear();
    let lo = older(&world, "lo");
    let said = lo.ok(&["link", "motor"]);
    assert_eq!(said, "Connected to motor.\nIt has no files yet.\nYour own files are not in the project yet. trunk commit -m TEXT saves them, then trunk push shares them.\n");
    lo.ok(&["identity", "Lo", "lo@example.org"]);
    lo.ok(&["commit", "-m", "Driver board"]);
    assert!(lo
        .ok(&["push"])
        .starts_with("Pushed 1 commit to main, a new branch on the project.\n"));
}

#[test]
fn a_folder_joins_a_project_that_has_files() {
    let (world, path) = World::new();
    let ada = world.at(&path);
    let lo = older(&world, "lo");
    let said = lo.ok(&["link", "motor"]);
    assert!(
        said.starts_with("Connected to motor.\nPulled 1 commit into main.\n"),
        "{said}"
    );
    assert!(
        said.contains("Your own files are not in the project yet."),
        "{said}"
    );
    // The project's files came, and what was here stayed.
    assert!(lo.read("amp.cir").contains("R1 in out 1k"));
    assert_eq!(lo.read("board/driver.kicad_pcb"), "(kicad_pcb)\n");
    lo.ok(&["identity", "Lo", "lo@example.org"]);
    lo.ok(&["commit", "-m", "Driver board"]);
    assert!(lo.ok(&["push"]).starts_with("Pushed 1 commit to main.\n"));
    ada.ok(&["pull"]);
    assert_eq!(ada.read("board/driver.kicad_pcb"), "(kicad_pcb)\n");

    // Files that are in both. The same one counts as the project's, a different one stays and shows as changed.
    let mo = older(&world, "mo");
    mo.write("README.md", "Mine\n");
    mo.write("notes.txt", "New\n");
    let said = mo.ok(&["link", "motor"]);
    assert!(
        said.contains("\nDifferent here, so yours stayed: README.md."),
        "{said}"
    );
    assert!(mo.read("amp.cir").contains("R1 in out 1k"));
    assert_eq!(
        mo.git(&["status", "--porcelain"]),
        " M README.md\n?? notes.txt\n"
    );
    mo.ok(&["identity", "Mo", "mo@example.org"]);
    mo.ok(&["commit", "-m", "Mine"]);
    mo.ok(&["push"]);
    ada.ok(&["pull"]);
    assert_eq!(
        (ada.read("README.md"), ada.read("notes.txt")),
        ("Mine\n".into(), "New\n".into())
    );
}

#[test]
fn a_folder_with_a_history_of_its_own_joins_a_project_that_has_one() {
    let (world, path) = World::new();
    let ada = world.at(&path);
    let lo = older(&world, "lo");
    lo.ok(&["init"]);
    lo.ok(&["identity", "Lo", "lo@example.org"]);
    lo.ok(&["commit", "-m", "Driver board"]);
    lo.ok(&["link", "motor"]);
    let said = lo.ok(&["compare"]);
    assert!(
        said.contains("board/driver.kicad_pcb  (new)")
            && said.contains("amp.cir  (new, Ada in the cloud"),
        "{said}"
    );
    let refused = lo.bad(&["push"], 4);
    assert!(refused.contains("Run trunk pull"), "{refused}");
    let refused = lo.bad(&["pull"], 4);
    assert!(
        refused.contains("No file was changed on both sides, so trunk pull --merge combines them."),
        "{refused}"
    );
    lo.ok(&["sync", "--merge"]);
    ada.ok(&["pull"]);
    assert_eq!(ada.read("board/driver.kicad_pcb"), "(kicad_pcb)\n");
    assert!(lo.read("amp.cir").contains("R1 in out 1k"));
    assert_eq!(
        lo.git(&["rev-parse", "HEAD"]),
        ada.git(&["rev-parse", "HEAD"])
    );

    // Where both have a file of the same name, a person decides.
    let mo = older(&world, "mo");
    mo.write("README.md", "Theirs\n");
    mo.ok(&["init"]);
    mo.ok(&["identity", "Mo", "mo@example.org"]);
    mo.ok(&["commit", "-m", "My own start"]);
    mo.ok(&["link", "motor"]);
    let refused = mo.bad(&["pull", "--merge"], 4);
    assert!(refused.contains("README.md"), "{refused}");
    mo.ok(&["resolve", "README.md", "--mine"]);
    mo.ok(&["merge", "--continue"]);
    assert_eq!(mo.read("README.md"), "Theirs\n");
    mo.ok(&["push"]);
    // Two branches of one copy that have nothing in common are not combined by accident.
    mo.git(&["checkout", "-q", "--orphan", "other"]);
    mo.git(&["commit", "-qm", "Elsewhere"]);
    assert!(mo
        .bad(&["merge", "main"], 1)
        .contains("no revision in common"));
}

#[test]
fn a_wrong_name_or_a_whole_home_makes_no_project() {
    let (world, _) = World::new();
    let lo = older(&world, "lo");
    world.service.state().not_found = true;
    lo.bad(&["link", "moter"], 1);
    assert!(!lo.1.join(".git").exists());
    world.service.state().not_found = false;
    let home = world
        .trunk(&lo.1)
        .env("HOME", &lo.1)
        .env("USERPROFILE", &lo.1)
        .args(["link", "motor"])
        .output()
        .unwrap();
    assert_eq!(home.status.code(), Some(2));
    assert!(String::from_utf8(home.stderr)
        .unwrap()
        .contains("Make a folder for it"));
    assert!(!lo.1.join(".git").exists());
}
