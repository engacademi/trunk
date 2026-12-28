//! Everything here runs without an account and without a network.
mod support;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Output,
    sync::atomic::{AtomicU32, Ordering},
};

static SEQUENCE: AtomicU32 = AtomicU32::new(0);

#[test]
fn first_merge_preserves_ignored_measurement_in_an_unborn_checkout() {
    let source = Project::initialized();
    source.write("measurement.raw", b"remote");
    ok(&source.0, &["commit", "-m", "shared result"]);
    let target = Project::initialized();
    assert!(support::isolated("git")
        .current_dir(&target.0)
        .args(["fetch", "--no-tags"])
        .arg(&source.0)
        .arg("refs/heads/main:refs/remotes/trunk/main")
        .status()
        .unwrap()
        .success());
    target.write(".git/info/exclude", b"measurement.raw\n");
    target.write("measurement.raw", b"local");
    assert!(!invoke(&target.0, &["merge", "refs/remotes/trunk/main"])
        .status
        .success());
    assert_eq!(
        fs::read(target.0.join("measurement.raw")).unwrap(),
        b"local"
    );
}

struct Project(PathBuf);

impl Project {
    fn directory() -> Self {
        let dir = std::env::temp_dir().join(format!(
            "trunk test {} {}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    fn initialized() -> Self {
        let project = Self::directory();
        ok(&project.0, &["init"]);
        ok(
            &project.0,
            &["identity", "engacademi", "admin@engacademi.org"],
        );
        project
    }

    fn write(&self, name: &str, data: &[u8]) {
        fs::write(self.0.join(name), data).unwrap();
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        // Git's files are read-only, which Windows can look past when it deletes them, and Wine cannot.
        if let Err(e) = fs::remove_dir_all(&self.0) {
            if !cfg!(windows) {
                panic!("{e}");
            }
        }
    }
}

fn invoke(dir: &Path, args: &[&str]) -> Output {
    support::offline()
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .unwrap()
}

fn ok(dir: &Path, args: &[&str]) -> String {
    let output = invoke(dir, args);
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn fails(dir: &Path, args: &[&str]) -> String {
    let output = invoke(dir, args);
    assert!(!output.status.success(), "{args:?} unexpectedly succeeded");
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn history_shelves_restore_and_exports_exact_revisions() {
    let project = Project::initialized();
    let root = &project.0;
    project.write("model.txt", b"baseline\n");
    ok(root, &["commit", "-m", "Baseline"]);
    ok(root, &["tag", "-a", "v1", "-m", "Qualified"]);
    ok(root, &["branch", "model-change"]);
    ok(root, &["branch", "-m", "model-change", "variant"]);
    ok(root, &["switch", "variant"]);
    project.write("model.txt", b"updated\n");
    project.write("run data.trunk-test", &[0, 17, 255]);
    ok(root, &["stash", "push", "-m", "Working result"]);
    assert_eq!(fs::read(root.join("model.txt")).unwrap(), b"baseline\n");
    assert!(!root.join("run data.trunk-test").exists());
    assert!(ok(root, &["stash", "list"]).contains("Working result"));
    ok(root, &["stash", "pop"]);
    assert_eq!(
        fs::read(root.join("run data.trunk-test")).unwrap(),
        [0, 17, 255]
    );
    ok(root, &["commit", "-m", "Revised model"]);
    assert!(ok(root, &["show", "HEAD"]).contains("Revised model"));
    ok(root, &["restore", "--source", "v1", "--", "model.txt"]);
    assert_eq!(fs::read(root.join("model.txt")).unwrap(), b"baseline\n");
    ok(root, &["restore", "--worktree", "--", "model.txt"]);
    assert_eq!(fs::read(root.join("model.txt")).unwrap(), b"updated\n");
    ok(root, &["switch", "main"]);
    fails(root, &["branch", "-d", "variant"]);
    ok(root, &["archive", "v1", "--output", "release.zip"]);
    let zip = fs::read(root.join("release.zip")).unwrap();
    assert!(zip.starts_with(b"PK") && zip.windows(9).any(|p| p == b"model.txt"));
    fails(root, &["archive", "variant", "--output", "release.zip"]);
    assert_eq!(fs::read(root.join("release.zip")).unwrap(), zip);
    assert!(ok(root, &["reflog"]).contains("Baseline"));
    assert!(ok(root, &["fsck"]).contains("verified") || ok(root, &["fsck"]).contains("dangling"));
}

#[test]
fn partial_commit_keeps_other_changes_and_handles_an_unborn_index() {
    let project = Project::initialized();
    let root = &project.0;
    project.write("circuit.cir", b"R1 in out 1000\n");
    project.write("run.csv", b"time,v\n0,5\n");
    ok(root, &["add", "--", "circuit.cir", "run.csv"]);
    ok(root, &["restore", "--staged", "--", "run.csv"]);
    assert!(root.join("run.csv").is_file());
    let staged = ok(root, &["diff", "--staged"]);
    assert!(staged.contains("circuit.cir") && !staged.contains("run.csv"));
    ok(root, &["commit", "--staged", "-m", "Record the input only"]);
    let list = support::isolated("git")
        .args(["ls-tree", "--name-only", "HEAD"])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(list.status.success());
    assert_eq!(String::from_utf8_lossy(&list.stdout).trim(), "circuit.cir");
    project.write("circuit.cir", b"R1 in out 2000\n");
    assert!(ok(root, &["diff"]).contains("+R1 in out 2000"));
    assert!(ok(root, &["diff", "--staged"]).is_empty());
    assert!(
        !invoke(root, &["commit", "--staged", "-m", "No staged files"])
            .status
            .success()
    );
    assert!(ok(root, &["status"]).contains("run.csv"));
}

#[test]
fn reference_and_file_changes_preserve_binary_results() {
    let p = Project::initialized();
    let root = &p.0;
    p.write("board.kicad_pcb", b"(kicad_pcb)\n");
    p.write("stress.bin", &[0, 255, 1, 2]);
    ok(root, &["commit", "-m", "Baseline"]);
    ok(root, &["branch", "load-case/hot"]);
    ok(root, &["switch", "load-case/hot"]);
    p.write("stress.bin", &[0, 127, 2, 3]);
    p.write("load.toml", b"kN = 10\n");
    // Both branches are at the same revision, so the edits come along.
    ok(root, &["switch", "main"]);
    ok(root, &["switch", "load-case/hot"]);
    ok(root, &["commit", "-m", "Hot load"]);
    p.write("load.toml", b"kN = 11\n");
    assert!(fails(root, &["switch", "main"]).contains("local changes"));
    p.write("load.toml", b"kN = 10\n");
    let diff = ok(root, &["compare", "main", "load-case/hot"]);
    assert!(diff.contains("A\tload.toml"));
    assert!(diff.contains("M\tstress.bin"));
    assert!(diff.contains("-\t-\tstress.bin"));
    ok(root, &["switch", "main"]);
    assert_eq!(fs::read(root.join("stress.bin")).unwrap(), [0, 255, 1, 2]);
    ok(root, &["merge", "load-case/hot"]);
    assert_eq!(fs::read(root.join("stress.bin")).unwrap(), [0, 127, 2, 3]);
    assert!(ok(root, &["log"]).contains("Hot load"));
    assert_eq!(
        ok(root, &["compare", "HEAD", "main"]).trim(),
        "No changed files."
    );
}

#[test]
fn same_file_conflict_can_be_aborted_then_resolved_on_a_new_attempt() {
    let p = Project::initialized();
    let root = &p.0;
    p.write("design.cir", b"R1 in out 1k\n");
    p.write("fan.cir", b"M1 in out 12\n");
    ok(root, &["commit", "-m", "R1 baseline"]);
    ok(root, &["branch", "thermal"]);
    p.write("design.cir", b"R1 in out 2k\n");
    p.write("fan.cir", b"M1 in out 24\n");
    ok(root, &["commit", "-m", "Main resistor"]);
    ok(root, &["switch", "thermal"]);
    p.write("design.cir", b"R1 in out 3k\n");
    fs::remove_file(root.join("fan.cir")).unwrap();
    ok(root, &["commit", "-m", "Thermal resistor"]);
    ok(root, &["switch", "main"]);
    assert!(fails(root, &["merge", "thermal"]).contains("merge --abort"));
    assert!(fails(root, &["commit", "-m", "Premature"]).contains("Finish the merge first"));
    ok(root, &["merge", "--abort"]);
    assert_eq!(ok(root, &["status"]).trim(), "On main");
    assert_eq!(
        fs::read_to_string(root.join("design.cir")).unwrap().trim(),
        "R1 in out 2k"
    );
    fails(root, &["merge", "thermal"]);
    fails(root, &["merge", "--continue"]);
    p.write("design.cir", b"R1 in out 2500\n");
    fails(root, &["resolve", "--", "."]);
    fails(root, &["resolve", "--", "../design.cir"]);
    ok(root, &["resolve", "--", "design.cir", "fan.cir"]);
    ok(root, &["merge", "--continue"]);
    assert!(ok(root, &["status"]).lines().count() == 1);
    let parents = support::isolated("git")
        .current_dir(root)
        .args(["show", "-s", "--format=%P"])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&parents.stdout)
            .split_whitespace()
            .count(),
        2
    );
}

#[test]
fn local_scope_and_dirty_edits_are_preserved() {
    let p = Project::directory();
    let root = &p.0;
    let git = support::isolated("git")
        .current_dir(root)
        .args(["init", "--initial-branch=main"])
        .output()
        .unwrap();
    assert!(git.status.success());
    p.write("secret.txt", b"unrelated project");
    fails(root, &["commit", "-m", "Should fail"]);
    fails(root, &["init"]);
    let nested = root.join("nested project");
    fs::create_dir(&nested).unwrap();
    fails(&nested, &["init"]);
    assert!(!nested.join(".git").exists());
    let status = support::isolated("git")
        .current_dir(root)
        .args(["status", "--porcelain"])
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&status.stdout).contains("?? secret.txt"));
}

#[test]
fn explicit_simulator_gets_literal_arguments_and_failures_are_reported() {
    let p = Project::initialized();
    let literal = "phase A & B; (gain=5) $value";
    ok(
        &p.0,
        &[
            "run",
            "--",
            "git",
            "config",
            "--file",
            "wave result.ini",
            "plot.title",
            literal,
        ],
    );
    assert!(fs::read_to_string(p.0.join("wave result.ini"))
        .unwrap()
        .contains(literal));
    assert!(ok(&p.0, &["status"]).contains("wave result.ini"));
    fails(&p.0, &["run", "--", "git", "unknown-simulation-command"]);
    fails(&p.0, &["run", "--", "missing-trunk-simulator-command"]);
}

#[test]
fn reviewed_merge_requires_both_current_ids_and_preserves_line_endings() {
    let p = Project::initialized();
    let root = &p.0;
    let original = b"time,result\r\n0,120\n";
    let changed = b"time,result\n0,220\r\n";
    p.write("sweep.csv", original);
    ok(root, &["commit", "-m", "Baseline"]);
    let head = || {
        let out = support::isolated("git")
            .current_dir(root)
            .args(["rev-parse", "HEAD"])
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let baseline = head();
    ok(root, &["branch", "alternative"]);
    ok(root, &["switch", "alternative"]);
    p.write("sweep.csv", changed);
    ok(root, &["commit", "-m", "Alternative"]);
    let alternative = head();
    ok(root, &["switch", "main"]);
    assert_eq!(fs::read(root.join("sweep.csv")).unwrap(), original);
    for (target, source) in [(&alternative, &alternative), (&baseline, &baseline)] {
        assert!(fails(
            root,
            &["merge", "--reviewed", "main", target, "alternative", source]
        )
        .contains("compare again"));
        assert_eq!(head(), baseline);
    }
    ok(
        root,
        &[
            "merge",
            "--reviewed",
            "main",
            &baseline,
            "alternative",
            &alternative,
        ],
    );
    assert_eq!(head(), alternative);
    assert_eq!(fs::read(root.join("sweep.csv")).unwrap(), changed);
}

#[test]
fn concurrent_trunk_writes_fail_cleanly_and_can_be_retried() {
    let p = Project::initialized();
    p.write("source.sv", b"module top; endmodule\n");
    let lock = fs::File::options()
        .write(true)
        .read(true)
        .open(p.0.join(".git/trunk-operation.lock"))
        .unwrap();
    lock.try_lock().unwrap();
    let busy = invoke(&p.0, &["commit", "-m", "Busy"]);
    assert_eq!(busy.status.code(), Some(5));
    assert!(String::from_utf8_lossy(&busy.stderr).contains("Try again when it finishes"));
    assert!(ok(&p.0, &["status"]).contains("source.sv"));
    drop(lock);
    ok(&p.0, &["commit", "-m", "Saved"]);
}

#[test]
fn solver_does_not_inherit_the_website_bearer_token() {
    let p = Project::initialized();
    #[cfg(windows)]
    let probe = ["cmd.exe", "/d", "/c", "if defined TRUNK_TOKEN exit /b 25"];
    #[cfg(not(windows))]
    let probe = ["sh", "-c", "test -z \"${TRUNK_TOKEN+x}\""];
    let output = support::cli()
        .arg("-C")
        .arg(&p.0)
        .args(["run", "--"])
        .args(probe)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn remote_only_source_can_be_reviewed_merged_and_checked_out() {
    let p = Project::initialized();
    let root = &p.0;
    p.write("plate.geo", b"width=40;\n");
    ok(root, &["commit", "-m", "Baseline"]);
    let git = |args: &[&str]| {
        let out = support::isolated("git")
            .current_dir(root)
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let baseline = git(&["rev-parse", "main"]);
    ok(root, &["branch", "seed"]);
    ok(root, &["switch", "seed"]);
    p.write("plate.geo", b"width=44;\n");
    ok(root, &["commit", "-m", "Wider plate"]);
    let candidate = git(&["rev-parse", "HEAD"]);
    let remote = "refs/remotes/trunk/team/wider-plate";
    git(&["update-ref", remote, &candidate]);
    ok(root, &["switch", "main"]);
    git(&["branch", "-D", "seed"]);
    assert!(!ok(root, &["branch"]).contains("wider-plate"));
    assert!(ok(root, &["compare", "main", remote]).contains("plate.geo"));
    ok(root, &["branch", "team/wider-plate", remote]);
    ok(root, &["switch", "team/wider-plate"]);
    assert_eq!(git(&["rev-parse", "HEAD"]), candidate);
    ok(root, &["switch", "main"]);
    fails(
        root,
        &["merge", "--reviewed", "main", &baseline, remote, &baseline],
    );
    ok(
        root,
        &["merge", "--reviewed", "main", &baseline, remote, &candidate],
    );
    assert_eq!(fs::read(root.join("plate.geo")).unwrap(), b"width=44;\n");
}
#[test]
fn terminal_checkout_and_revision_diff_aliases_match() {
    let p = Project::initialized();
    p.write("rotor.step", b"baseline");
    ok(&p.0, &["commit", "-m", "baseline"]);
    ok(&p.0, &["branch", "alternative"]);
    ok(&p.0, &["checkout", "alternative"]);
    p.write("rotor.step", b"alternative");
    ok(&p.0, &["commit", "-m", "alternative"]);
    assert_eq!(
        ok(&p.0, &["compare", "main", "alternative"]),
        ok(&p.0, &["diff", "main", "alternative"])
    );
    assert!(ok(&p.0, &["diff", "main", "alternative"]).contains("rotor.step"));
}

#[test]
fn export_preserves_binary_and_native_file_bytes_from_either_revision() {
    let source = Project::initialized();
    let temporary = tempfile::tempdir().unwrap();
    let dest = temporary.path().join("result.bin");
    fs::create_dir(source.0.join("data")).unwrap();
    let path = "data/model [v1].raw";
    let before = vec![0xA5; 8 * 1024 * 1024 + 11];
    source.write(path, &before);
    ok(&source.0, &["commit", "-m", "Binary baseline"]);
    let after = b"\0revision\xff\n\0";
    source.write(path, after);
    ok(&source.0, &["commit", "-m", "Binary variation"]);
    ok(
        &source.0,
        &[
            "export-file",
            "HEAD~1",
            path,
            "--output",
            dest.to_str().unwrap(),
        ],
    );
    assert_eq!(fs::read(&dest).unwrap(), before);
    assert!(!invoke(
        &source.0,
        &[
            "export-file",
            "HEAD",
            path,
            "--output",
            dest.to_str().unwrap()
        ]
    )
    .status
    .success());
    assert_eq!(fs::read(&dest).unwrap(), before);
    let second = temporary.path().join("restored.raw");
    ok(
        &source.0,
        &[
            "export-file",
            "HEAD",
            path,
            "--output",
            second.to_str().unwrap(),
        ],
    );
    assert_eq!(fs::read(&second).unwrap(), after);
    let missing = temporary.path().join("missing");
    assert!(!invoke(
        &source.0,
        &[
            "export-file",
            "HEAD",
            "data/absent.step",
            "--output",
            missing.to_str().unwrap()
        ]
    )
    .status
    .success());
    assert!(!missing.exists());
}
