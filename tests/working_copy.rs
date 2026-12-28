//! What happens around the ordinary: hooks, filter programs, a computer without Git, files in the way, and a
//! command that is killed half way.
#![cfg(unix)]
mod support;
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::{Duration, UNIX_EPOCH},
};

struct Project(tempfile::TempDir);

impl Project {
    fn new() -> Self {
        let project = Self(tempfile::tempdir().unwrap());
        project.ok(&["init"]);
        project.ok(&["identity", "Ada", "ada@example.org"]);
        project
    }
    fn root(&self) -> &Path {
        self.0.path()
    }
    fn write(&self, name: &str, data: impl AsRef<[u8]>) {
        fs::create_dir_all(self.root().join(name).parent().unwrap()).unwrap();
        fs::write(self.root().join(name), data).unwrap();
    }
    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.root().join(name)).unwrap_or_else(|e| e.to_string())
    }
    fn script(&self, name: &str, lines: &str) -> PathBuf {
        let path = self.root().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("#!/bin/sh\n{lines}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    }
    fn run(&self, args: &[&str]) -> Output {
        support::offline()
            .current_dir(self.root())
            .args(args)
            .output()
            .unwrap()
    }
    /// The same computer without Git: nothing is on PATH.
    fn alone(&self, args: &[&str]) -> Output {
        support::offline()
            .env("PATH", "/nonexistent")
            .current_dir(self.root())
            .args(args)
            .output()
            .unwrap()
    }
    fn ok(&self, args: &[&str]) -> String {
        good(args, self.run(args))
    }
    fn ok_alone(&self, args: &[&str]) -> String {
        good(args, self.alone(args))
    }
    fn git(&self, args: &[&str]) -> String {
        good(args, support::git(self.root(), args))
    }
    fn head(&self) -> String {
        self.git(&["rev-parse", "HEAD"])
    }
}

fn good(args: &[&str], out: Output) -> String {
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}
fn bad(out: Output, code: i32) -> String {
    let words = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(code), "{words}");
    words
}

#[test]
fn hooks_and_signing_go_to_the_installed_git() {
    let p = Project::new();
    p.write("a.cir", "R1\n");
    p.script(
        ".git/hooks/pre-commit",
        "echo 'run the checks first' >&2; exit 1",
    );
    assert!(bad(p.run(&["commit", "-m", "one"]), 1).contains("run the checks first"));
    assert!(
        !support::git(p.root(), &["rev-parse", "-q", "--verify", "HEAD"])
            .status
            .success()
    );
    let words = bad(p.alone(&["commit", "-m", "one"]), 1);
    assert!(
        words.contains("hook needs Git") && words.contains("git-scm.com"),
        "{words}"
    );
    p.script(".git/hooks/pre-commit", "exit 0");
    p.script(".git/hooks/commit-msg", "echo 'Checked-by: hook' >> \"$1\"");
    p.ok(&["commit", "-m", "one"]);
    assert!(p
        .git(&["log", "-1", "--format=%B"])
        .contains("Checked-by: hook"));
    fs::remove_dir_all(p.root().join(".git/hooks")).unwrap();
    let signer = p.script("signer", "exit 3");
    p.git(&["config", "gpg.program", signer.to_str().unwrap()]);
    p.git(&["config", "commit.gpgSign", "true"]);
    let before = p.head();
    bad(p.run(&["commit", "-m", "unsigned"]), 1);
    assert_eq!(p.head(), before, "no unsigned revision was made");
}

#[test]
fn filter_programs_make_the_stored_form() {
    let p = Project::new();
    p.git(&["config", "filter.upper.clean", "tr a-z A-Z"]);
    p.git(&["config", "filter.upper.smudge", "tr A-Z a-z"]);
    p.git(&["config", "filter.upper.required", "true"]); // as Git LFS has it: without its program there is no answer
    p.write(".gitattributes", "*.net filter=upper\n");
    p.write("board.net", "vcc gnd\n");
    p.ok(&["commit", "-m", "filtered"]);
    assert_eq!(p.git(&["show", "HEAD:board.net"]), "VCC GND\n");
    assert_eq!(p.ok(&["status"]).trim(), "On main");
    // The bytes on disk differ from the stored ones, and that is not an edit.
    p.write("board.net", "vcc gnd\n");
    assert_eq!(p.ok(&["status"]).trim(), "On main");
    p.ok(&["branch", "other"]);
    p.write("board.net", "vcc vee\n");
    p.ok(&["commit", "-m", "changed"]);
    p.ok(&["switch", "other"]);
    assert_eq!(p.read("board.net"), "vcc gnd\n");
    p.ok(&["merge", "main"]);
    assert_eq!(p.read("board.net"), "vcc vee\n");
    p.write("board.net", "scrap\n");
    p.ok(&["restore", "--worktree", "--", "board.net"]);
    assert_eq!(p.read("board.net"), "vcc vee\n");
}

#[test]
fn a_file_saved_twice_within_a_second_is_seen_by_filter_programs() {
    let p = Project::new();
    p.git(&["config", "filter.upper.clean", "tr a-z A-Z"]);
    p.git(&["config", "core.trustctime", "false"]); // a test cannot choose that time
    p.write(".gitattributes", "*.net filter=upper\n");
    for (nanos, words) in [(100, "vcc gnd\n"), (900, "vcc vee\n")] {
        p.write("board.net", words);
        fs::File::open(p.root().join("board.net"))
            .unwrap()
            .set_modified(UNIX_EPOCH + Duration::new(1_700_000_000, nanos))
            .unwrap();
        assert!(p.ok(&["status"]).contains("board.net"), "{words}");
        p.ok(&["commit", "-m", "saved"]);
        assert_eq!(p.git(&["show", "HEAD:board.net"]), words.to_uppercase());
    }
}

#[test]
fn a_name_that_git_cannot_keep_is_refused_at_once() {
    let p = Project::new();
    for (name, email) in [
        ("Ada <x>", "ada@example.org"),
        ("Ada\nLovelace", "ada@example.org"),
        ("Ada", "<ada@example.org>"),
    ] {
        let words = bad(p.run(&["identity", name, email]), 2);
        assert!(words.contains("cannot have < or >"), "{words}");
    }
    // The name from before still counts, and names in every script do.
    p.write("a.txt", "1\n");
    p.ok(&["commit", "-m", "one"]);
    p.ok(&["identity", "أدا लवलेस 🎓", "ada@example.org"]);
    p.write("a.txt", "2\n");
    p.ok(&["commit", "-m", "two"]);
    assert_eq!(p.git(&["log", "-1", "--format=%an"]).trim(), "أدا लवलेस 🎓");
}

#[test]
fn everything_common_works_without_git() {
    let folder = tempfile::tempdir().unwrap();
    let p = Project(folder);
    p.ok_alone(&["init"]);
    let words = bad(
        {
            p.write("model.txt", "one\ntwo\nthree\nfour\nfive\n");
            p.alone(&["commit", "-m", "x"])
        },
        1,
    );
    assert!(words.contains("trunk identity"), "{words}");
    p.ok_alone(&["identity", "Ada", "ada@example.org"]);
    p.write("part.stl", [0u8, 159, 146, 150]);
    p.ok_alone(&["commit", "-m", "baseline"]);
    p.ok_alone(&["branch", "alt"]);
    p.ok_alone(&["switch", "alt"]);
    p.write("model.txt", "ONE\ntwo\nthree\nfour\nfive\n");
    p.ok_alone(&["add", "--", "model.txt"]);
    p.ok_alone(&["commit", "--staged", "-m", "first line"]);
    p.ok_alone(&["switch", "main"]);
    p.write("model.txt", "one\ntwo\nthree\nfour\nFIVE\n");
    p.ok_alone(&["commit", "-m", "last line"]);
    p.ok_alone(&["merge", "alt"]);
    assert_eq!(p.read("model.txt"), "ONE\ntwo\nthree\nfour\nFIVE\n");
    assert_eq!(
        p.git(&["log", "-1", "--format=%s|%P"])
            .split_whitespace()
            .count(),
        5,
        "`Merge alt into main|`, and two parents"
    );
    p.ok_alone(&["switch", "alt"]);
    p.write("model.txt", "Uno\ntwo\nthree\nfour\nfive\n");
    p.ok_alone(&["commit", "-m", "spanish"]);
    p.ok_alone(&["switch", "main"]);
    p.write("model.txt", "Eins\ntwo\nthree\nfour\nFIVE\n");
    p.ok_alone(&["commit", "-m", "german"]);
    let words = bad(p.alone(&["merge", "alt"]), 4);
    assert!(
        words.contains("model.txt") && words.contains("trunk resolve") && words.contains("--abort"),
        "{words}"
    );
    assert!(p.ok_alone(&["status"]).contains("UU model.txt"));
    assert!(bad(p.alone(&["resolve", "--", "model.txt"]), 4).contains("<<<<<<<"));
    p.ok_alone(&["merge", "--abort"]);
    assert_eq!(p.read("model.txt"), "Eins\ntwo\nthree\nfour\nFIVE\n");
    assert_eq!(p.git(&["status", "--porcelain"]), "");
    bad(p.alone(&["merge", "alt"]), 4);
    p.write("model.txt", "One\ntwo\nthree\nfour\nFIVE\n");
    p.ok_alone(&["resolve", "--", "model.txt"]);
    p.ok_alone(&["merge", "--continue"]);
    assert_eq!(
        p.git(&["log", "-1", "--format=%s"]),
        "Merge alt into main\n"
    );
    assert_eq!(p.git(&["status", "--porcelain"]), "");
    for args in [
        &["tag", "-a", "v1", "-m", "Qualified"][..],
        &["log"],
        &["show", "HEAD"],
        &["compare", "alt", "main"],
        &["tag"],
        &["reflog"],
        &["diff"],
        &["branch", "-d", "alt"],
    ] {
        p.ok_alone(args);
    }
    p.write("model.txt", "scrap\n");
    p.ok_alone(&["restore", "--source", "v1", "--", "model.txt"]);
    assert_eq!(p.git(&["status", "--porcelain"]), "");
    p.git(&["fsck", "--full", "--strict"]);
    p.write("model.txt", "later\n");
    let words = bad(p.alone(&["stash", "push", "-m", "later"]), 1);
    assert!(words.contains("Shelving changes needs Git"), "{words}");
}

#[test]
fn a_file_in_the_way_is_named_and_kept() {
    let p = Project::new();
    p.write("a.txt", "a\n");
    p.ok(&["commit", "-m", "base"]);
    p.ok(&["branch", "results"]);
    p.ok(&["switch", "results"]);
    p.write("sweep.raw", "simulated\n");
    p.ok(&["commit", "-m", "with results"]);
    p.ok(&["switch", "main"]);
    p.write(".git/info/exclude", "*.raw\n");
    p.write("sweep.raw", "measured\n");
    let words = bad(p.run(&["switch", "results"]), 4);
    assert!(words.contains("sweep.raw would be overwritten"), "{words}");
    assert_eq!(
        (p.read("sweep.raw"), p.git(&["branch", "--show-current"])),
        ("measured\n".into(), "main\n".into())
    );
    assert!(!p.root().join(".git/trunk/update.json").exists());
}

#[test]
fn a_change_of_case_and_accented_names_are_renames() {
    let p = Project::new();
    p.write("Größe Halter.step", "ISO-10303-21;\n".repeat(40));
    p.write("Part.step", "ISO-10303-21; part\n".repeat(40));
    p.ok(&["commit", "-m", "base"]);
    p.ok(&["branch", "before"]);
    fs::rename(p.root().join("Part.step"), p.root().join("part.step")).unwrap();
    fs::rename(
        p.root().join("Größe Halter.step"),
        p.root().join("Größe.step"),
    )
    .unwrap();
    p.ok(&["commit", "-m", "renamed"]);
    let seen: serde_json::Value =
        serde_json::from_str(&p.ok(&["compare", "before", "main", "--json"])).unwrap();
    let names: Vec<_> = seen["files"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| {
            (
                f["status"].as_str().unwrap(),
                f["old_path"].as_str().unwrap(),
                f["path"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        names,
        [
            ("R", "Größe Halter.step", "Größe.step"),
            ("R", "Part.step", "part.step")
        ]
    );
    p.ok(&["switch", "before"]);
    assert!(p.root().join("Part.step").exists() && !p.root().join("part.step").exists());
}

#[test]
fn an_edit_made_after_an_interruption_stays_and_the_move_does_not_go_on_over_it() {
    let p = Project::new();
    p.write("a.txt", "old a\r\n");
    p.write("b.txt", "old b\n");
    p.write("gone.txt", "leaves\n");
    p.ok(&["commit", "-m", "old"]);
    let old = p.head();
    p.ok(&["branch", "new"]);
    p.ok(&["switch", "new"]);
    p.write("a.txt", "new a\r\n");
    p.write("b.txt", "new b\n");
    p.write("c.txt", "new c\n");
    p.write("d.txt", "new d\n");
    fs::remove_file(p.root().join("gone.txt")).unwrap();
    p.ok(&["commit", "-m", "new"]);
    let new = p.head();
    let files = |p: &Project| ["a.txt", "b.txt", "c.txt", "d.txt", "gone.txt"].map(|f| p.read(f));
    let missing = p.read("gone.txt");
    let note = |there: &[&str]| {
        let there: Vec<&[u8]> = there.iter().map(|name| name.as_bytes()).collect();
        serde_json::json!({"from": old.trim(), "to": new.trim(), "branch": "refs/heads/new", "reason": "", "there": there})
    };

    // Everything had arrived, and only the note was still there. The edit is one of the new version.
    p.write(".git/trunk/update.json", note(&[]).to_string());
    p.write("b.txt", "my own b\n");
    assert_eq!(p.git(&["status", "--porcelain"]), " M b.txt\n");
    assert_eq!(p.ok(&["status"]).lines().count(), 2);
    let wanted = ["new a\r\n", "my own b\n", "new c\n", "new d\n", &missing];
    assert_eq!(files(&p), wanted);
    assert_eq!(p.git(&["branch", "--show-current"]), "new\n");

    // Trunk was stopped after it wrote part of a.txt and all of c.txt, and then somebody edited b.txt. That edit does not
    // know the new version, so the folder goes back to the one it was made in. d.txt was there before the move.
    p.ok(&["restore", "--worktree", "--", "b.txt"]);
    p.ok(&["switch", "main"]);
    p.write(".git/trunk/update.json", note(&["d.txt"]).to_string());
    p.write("a.txt", "new");
    p.write("b.txt", "my own b\n");
    p.write("c.txt", "new c\n");
    p.write("d.txt", "new d\n");
    p.ok(&["status"]);
    let wanted = ["old a\r\n", "my own b\n", &missing, "new d\n", "leaves\n"];
    assert_eq!(files(&p), wanted);
    assert_eq!(p.git(&["status", "--porcelain"]), " M b.txt\n?? d.txt\n");
    assert_eq!(p.git(&["branch", "--show-current"]), "main\n");
    assert!(!p.root().join(".git/trunk/update.json").exists());
}

#[test]
fn a_switch_can_be_killed_at_any_moment() {
    let p = Project::new();
    for n in 0..400 {
        p.write(
            &format!("folder {}/file {n}.csv", n % 20),
            format!("{n},main\n").repeat(300),
        );
    }
    p.ok(&["commit", "-m", "main"]);
    p.ok(&["branch", "other"]);
    p.ok(&["switch", "other"]);
    for n in 0..400 {
        p.write(
            &format!("folder {}/file {}.csv", n % 20, n + 100),
            format!("{n},other\n").repeat(300),
        );
    }
    p.ok(&["commit", "-m", "other"]);
    let mut interrupted = 0;
    for round in 0..40u64 {
        let here = p.git(&["branch", "--show-current"]);
        let target = if here.trim() == "main" {
            "other"
        } else {
            "main"
        };
        let mut child: std::process::Child = Command::new(env!("CARGO_BIN_EXE_trunk"))
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap())
            .env("HOME", p.root())
            .current_dir(p.root())
            .args(["switch", target])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        // From the moment it starts to change files, a little later in each round.
        let note = p.root().join(".git/trunk/update.json");
        while !note.exists() && child.try_wait().unwrap().is_none() {
            std::hint::spin_loop();
        }
        std::thread::sleep(Duration::from_micros(250 * round));
        child.kill().unwrap();
        child.wait().unwrap();
        interrupted += u32::from(note.exists());
        assert_eq!(p.ok(&["status"]).lines().count(), 1, "round {round}");
        assert_eq!(p.git(&["status", "--porcelain"]), "", "round {round}");
    }
    assert!(
        interrupted > 3,
        "only {interrupted} of 40 rounds stopped in the middle"
    );
}

#[test]
fn a_lock_that_a_stopped_command_left_is_cleared_and_a_running_one_is_respected() {
    let p = Project::new();
    p.write("a.txt", "a\n");
    p.write(".git/index.lock", "");
    let out = p.run(&["commit", "-m", "While Git works"]);
    assert_eq!(
        out.status.code(),
        Some(5),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(p.root().join(".git/index.lock").exists());
    // This is what a Trunk that was stopped looks like.
    p.write(".git/trunk-operation.lock", "in use");
    p.write(".git/refs/heads/main.lock", "");
    p.ok(&["commit", "-m", "After it was stopped"]);
    p.git(&["fsck", "--full", "--strict"]);
}

#[test]
fn a_name_with_a_backslash_comes_and_goes_with_its_branch() {
    let p = Project::new();
    p.write("a.txt", "a\n");
    p.ok(&["commit", "-m", "main"]);
    p.ok(&["branch", "odd"]);
    p.ok(&["switch", "odd"]);
    p.write("load\\case.txt", "1\n");
    p.write(".gitattributes", "*.csv -text\n");
    p.ok(&["commit", "-m", "odd"]);
    p.ok(&["switch", "main"]);
    assert_eq!(
        (
            p.root().join("load\\case.txt").exists(),
            p.git(&["status", "--porcelain"]).as_str()
        ),
        (false, "")
    );
    p.ok(&["switch", "odd"]);
    assert_eq!(
        (
            p.read("load\\case.txt").as_str(),
            p.git(&["status", "--porcelain"]).as_str()
        ),
        ("1\n", "")
    );
}

#[test]
fn what_other_programs_leave_is_not_offered() {
    let p = Project::new();
    let theirs = [
        "~filter.kicad_pro.lck",
        "filter.kicad_prl",
        "power/fp-info-cache",
        "filter-backups/filter-2026-12-28_100623.zip",
        "~$Report.docx",
        "power/.~lock.table.ods#",
        "#auto_saved_files#",
        "Thumbs.db",
    ];
    let own = [
        "filter.kicad_sch",
        "my-backups/first try.zip",
        "my-backups/board.kicad_pcb",
        "lock.txt",
    ];
    let offered = |p: &Project| -> Vec<String> {
        let status: serde_json::Value = serde_json::from_str(&p.ok(&["status", "--json"])).unwrap();
        let mut names: Vec<_> = status["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["path"].as_str().unwrap().to_owned())
            .collect();
        names.sort();
        names
    };
    let sorted = |names: &[&str]| {
        let mut names: Vec<_> = names.iter().map(|n| (*n).to_owned()).collect();
        names.sort();
        names
    };
    for name in theirs.iter().chain(&own) {
        p.write(name, name);
    }
    // A new folder is one line.
    let lines = ["filter.kicad_sch", "my-backups/", "lock.txt"];
    assert_eq!(offered(&p), sorted(&lines));
    // Stock Git sees it the same way.
    let git = p.git(&["status", "--porcelain", "-uall"]);
    assert_eq!(git.lines().count(), own.len(), "{git}");

    // A project that an older Trunk made, with lines of its owner.
    p.write(".git/info/exclude", "*.raw\n");
    p.write("sweep.raw", "1");
    assert_eq!(offered(&p), sorted(&lines));
    let written = p.read(".git/info/exclude");
    assert!(
        written.starts_with("*.raw\n") && written.contains("~*.lck\n"),
        "{written}"
    );
    offered(&p);
    assert_eq!(p.read(".git/info/exclude"), written, "once is enough");

    // The whole folder is what is offered.
    p.ok(&["add", "."]);
    let staged = p.git(&["diff", "--cached", "--name-only"]);
    assert_eq!(staged.lines().count(), own.len(), "{staged}");

    // Whoever names one means it, and then it is a file like all others.
    p.ok(&["add", "filter.kicad_prl"]);
    p.ok(&["commit", "-m", "everything"]);
    let kept = p.git(&["ls-files"]);
    assert!(
        kept.contains("filter.kicad_prl") && !kept.contains("lck"),
        "{kept}"
    );
    p.write("filter.kicad_prl", "changed");
    assert_eq!(offered(&p), sorted(&["filter.kicad_prl"]));
}
