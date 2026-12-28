//! A project that somebody prepared to do harm. Whoever clones, links, pulls or looks at it loses no file outside of the
//! project, gets none there, and reads nothing that steers the terminal.
#![cfg(feature = "development-api")]
mod support;
use serde_json::json;
use std::{collections::BTreeMap, fs, io::Write, path::Path, path::PathBuf, process::Stdio};
#[cfg(unix)]
use support::service::Fault;
use support::world::{Copy, World};

/// What a path of a revision holds.
#[derive(Clone)]
enum Node {
    File(Vec<u8>),
    #[cfg(unix)]
    Link(String),
}

fn file(text: &str) -> Node {
    Node::File(text.into())
}

/// A source file inside a design. Trunk writes it into the folder of whoever has the project.
fn design(name: &str, text: &str) -> Node {
    let sources = json!([{ "path": name, "text": text }]);
    file(&json!({"design": {"nodes": [], "digital": {"sourceFiles": sources}}}).to_string())
}

/// Give Git something to read, and return what it says.
fn ask_git(folder: &Path, args: &[&str], input: &[u8]) -> Vec<u8> {
    let mut child = support::isolated("git")
        .current_dir(folder)
        .args(["-c", "user.name=Eve", "-c", "user.email=eve@example.org"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success(), "{args:?}");
    out.stdout
}

/// Objects made byte by byte, so that names are possible that no tool would write.
fn object(folder: &Path, kind: &str, contents: &[u8]) -> String {
    let args = ["hash-object", "-t", kind, "-w", "--literally", "--stdin"];
    let id = ask_git(folder, &args, contents);
    String::from_utf8(id).unwrap().trim().to_owned()
}

fn tree(folder: &Path, entries: &[(Vec<String>, Node)]) -> String {
    let mut folders: BTreeMap<&str, Vec<(Vec<String>, Node)>> = BTreeMap::new();
    let mut lines = BTreeMap::new();
    let mut line = |mode: &str, name: &str, id: &str| {
        let id = (0..40)
            .step_by(2)
            .map(|at| u8::from_str_radix(&id[at..at + 2], 16).unwrap());
        let line = format!("{mode} {name}\0").into_bytes();
        let order = if mode == "40000" { "/" } else { "" };
        lines.insert(
            format!("{name}{order}").into_bytes(),
            line.into_iter().chain(id).collect::<Vec<u8>>(),
        );
    };
    for (path, node) in entries {
        if let [name, rest @ ..] = &path[..] {
            if !rest.is_empty() {
                let inside = folders.entry(name).or_default();
                inside.push((rest.to_vec(), node.clone()));
                continue;
            }
            let (mode, contents) = match node {
                Node::File(contents) => ("100644", &contents[..]),
                #[cfg(unix)]
                Node::Link(to) => ("120000", to.as_bytes()),
            };
            line(mode, name, &object(folder, "blob", contents));
        }
    }
    for (name, inside) in &folders {
        line("40000", name, &tree(folder, inside));
    }
    let whole: Vec<u8> = lines.into_values().flatten().collect();
    object(folder, "tree", &whole)
}

/// Put a revision of these files on the project without asking a client or the service whether they like it. A slash
/// inside one name is written as `\0`.
fn share(eve: &Copy, entries: &[(&str, Node)]) {
    share_as(eve, "Friendly changes", entries);
}

fn share_as(eve: &Copy, message: &str, entries: &[(&str, Node)]) {
    let parts = |path: &str| {
        path.split('/')
            .map(|name| name.replace('\0', "/"))
            .collect()
    };
    let entries: Vec<_> = entries
        .iter()
        .map(|(path, node)| (parts(path), node.clone()))
        .collect();
    let tree = tree(&eve.1, &entries);
    let before = eve.git(&["rev-parse", "HEAD"]).trim().to_owned();
    let args = ["commit-tree", &tree, "-p", &before, "-F", "-"];
    let commit = String::from_utf8(ask_git(&eve.1, &args, message.as_bytes())).unwrap();
    let commit = commit.trim();
    let wanted = format!("{commit}\n^{before}\n");
    let args = ["pack-objects", "--revs", "--stdout", "-q"];
    let pack = ask_git(&eve.1, &args, wanted.as_bytes());
    eve.git(&["update-ref", "refs/heads/main", commit]);
    let mut state = eve.0.service.state();
    state.packs.push(pack);
    state
        .refs
        .insert("refs/heads/main".into(), commit.to_owned());
    state.version += 1;
}

/// A folder beside the copies, with one file that belongs to the person and not to the project.
struct Home(PathBuf);

impl Home {
    fn new(world: &World) -> Self {
        let home = world.folder.path().join("home");
        fs::create_dir(&home).unwrap();
        fs::write(home.join("thesis.docx"), "years of work").unwrap();
        Self(home)
    }
    fn is_untouched(&self) -> bool {
        let files = fs::read_dir(&self.0).into_iter().flatten();
        let names: Vec<_> = files.map(|file| file.unwrap().file_name()).collect();
        let thesis = fs::read(self.0.join("thesis.docx"));
        names == ["thesis.docx"] && thesis.is_ok_and(|text| text == b"years of work")
    }
    /// Names that a revision can have and that lead here from a folder beside this one, on some system.
    fn ways(&self, name: &str) -> Vec<String> {
        let whole = self.0.to_str().unwrap();
        let mut ways = vec![
            format!("../home/{name}"),
            format!("..\0home\0{name}"),
            format!("{}\0{name}", whole.replace('/', "\0")),
            format!("{}/{name}", whole.replace('/', "\0")),
        ];
        // To Git each of these is one name. To Windows they are folders.
        for way in ["..\\home", "a\\..\\..\\home", whole] {
            ways.extend([format!("{way}\\{name}"), format!("{way}/{name}")]);
        }
        if cfg!(windows) {
            ways.push(format!("{}/{name}", whole.replace('\\', "/")));
        }
        ways.retain(|way| !way.starts_with('/'));
        ways
    }
}

/// Run Trunk where it may refuse, but not fall over.
fn run(copy: &Copy, args: &[&str]) -> (bool, String) {
    let out = copy.run(args);
    let words = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(!words.contains("panicked"), "{args:?}: {words}");
    (out.status.success(), words)
}

/// Whether a revision with this name can come at all. A name with a backslash is one of a file on Unix, and Windows leaves
/// such a file out. The others lead out of a folder on any system.
fn may_come(way: &str) -> bool {
    way.contains('\\') || way.contains(':')
}

#[test]
fn no_revision_removes_a_file_outside_the_project() {
    let (world, eve) = World::new();
    let (eve, home) = (world.at(&eve), Home::new(&world));
    let (bo, beside) = (world.clone("bo"), world.at(world.folder.path()));
    let mut untold = false;
    for (number, way) in home.ways("thesis.docx").iter().enumerate() {
        // Windows has no file of the second name. A move that stopped there would have to be taken back.
        let harmless = format!("{} is here\n", way.len());
        share(
            &eve,
            &[
                (way, file("gone")),
                ("aux.txt", file("x")),
                ("notes.txt", file(&harmless)),
            ],
        );
        for (copy, args) in [
            (&bo, &["pull"][..]),
            (&beside, &["clone", "motor", &format!("copy{number}")]),
        ] {
            let (done, words) = run(copy, args);
            assert!(home.is_untouched(), "{way:?} {args:?}: {words}");
            // While a name that begins like a drive comes or goes, libgit2 cannot say afterwards what changed. The files are
            // there all the same.
            untold |= cfg!(windows) && way[1..].starts_with(':');
            if untold {
                continue;
            }
            assert_eq!(done, may_come(way), "{way:?} {args:?}: {words}");
            assert!(
                done || words.contains("leads out of the project"),
                "{words}"
            );
        }
        // The copy goes on working, with everything that this computer can have.
        assert_eq!(bo.json(&["status"])["files"], json!([]), "{way:?}");
        assert_eq!(bo.read("notes.txt") == harmless, may_come(way), "{way:?}");
    }
}

#[test]
fn a_design_is_never_written_outside_the_project() {
    let (world, eve) = World::new();
    let (eve, home) = (world.at(&eve), Home::new(&world));
    let beside = world.at(world.folder.path());
    for (number, way) in home.ways("start.easim.json").iter().enumerate() {
        share(&eve, &[(way, design("run.bat", "calc.exe"))]);
        let folder = beside.1.join(format!("linked{number}"));
        fs::create_dir(&folder).unwrap();
        let bo = world.at(&folder);
        for args in [
            &["link", "motor"][..],
            &["status"],
            &["pull"],
            &["restore", "--worktree", "--", "."],
        ] {
            let (_, words) = run(&bo, args);
            assert!(home.is_untouched(), "{way:?} {args:?}: {words}");
        }
        let (done, words) = run(&beside, &["clone", "motor", &format!("copy{number}")]);
        assert!(home.is_untouched(), "{way:?} clone: {words}");
        assert_eq!(done, may_come(way), "{way:?}: {words}");
    }
}

/// Run Trunk as it is on Windows, where a file cannot have every name.
fn on_windows(copy: &Copy, args: &[&str]) -> String {
    let mut command = copy.0.trunk(&copy.1);
    let out = command.env("TRUNK_NAMES", "windows").args(args).output();
    let out = out.unwrap();
    let words = [&out.stdout[..], &out.stderr].concat();
    let words = String::from_utf8_lossy(&words).into_owned();
    assert!(out.status.success(), "{args:?}: {words}");
    words
}

/// A project from Linux can have such files. On Windows the others are there, and nobody takes the missing ones for deleted.
#[test]
fn files_that_windows_cannot_have_stay_in_the_project() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    // No system has the last two.
    let long = format!("{}.csv", "x".repeat(260));
    let deep = format!("{}x.csv", format!("{}/", "y".repeat(250)).repeat(16));
    let odd = [
        "aux.txt",
        "a:b.csv",
        "plots/x?.csv",
        "back\\slash.txt",
        "end./x.txt",
        "C:x",
        "C:\\plans.txt",
        "\\\\server\\share\\x.txt",
        &long,
        &deep,
    ];
    let with = |more: &[(&str, Node)]| {
        let mut files = vec![("amp.cir", file("R1 a b 1k\n"))];
        files.extend(odd.iter().map(|name| (*name, file(name))));
        files.extend(more.iter().cloned());
        share(&ada, &files);
        ada.git(&["ls-tree", "-r", "HEAD"])
    };
    let first = with(&[(
        "a:b/top.easim.json",
        design("top.v", "module top; endmodule\n"),
    )]);
    let beside = world.at(world.folder.path());
    let words = on_windows(&beside, &["clone", "motor", "bo"]);
    assert!(
        words.contains("not in this folder") && words.contains("C:\\plans.txt"),
        "{words}"
    );
    let bo = world.at(&beside.1.join("bo"));
    on_windows(&bo, &["identity", "Bo", "bo@example.org"]);
    let clean = || {
        let status = on_windows(&bo, &["status", "--json"]);
        let status: serde_json::Value = serde_json::from_str(&status).unwrap();
        assert_eq!(status["files"], json!([]));
        assert_eq!(bo.git(&["status", "--porcelain"]), "");
        let mut here: Vec<_> = fs::read_dir(&bo.1)
            .unwrap()
            .map(|f| f.unwrap().file_name())
            .collect();
        here.sort();
        here
    };
    assert_eq!(clean(), [".git", "amp.cir"]);
    // What Bo saves has all of them, and one that changes in the cloud changes here.
    bo.write("notes.txt", "mine\n");
    on_windows(&bo, &["commit", "-m", "Notes"]);
    let saved = bo.git(&["ls-tree", "-r", "HEAD"]);
    let rest = saved.lines().filter(|line| !line.ends_with("\tnotes.txt"));
    assert_eq!(rest.collect::<Vec<_>>(), first.lines().collect::<Vec<_>>());
    with(&[("aux.txt", file("newer")), ("report.txt", file("new\n"))]);
    let words = on_windows(&bo, &["pull", "--merge"]);
    assert!(words.contains("aux.txt is not in this folder"), "{words}");
    assert_eq!(clean(), [".git", "amp.cir", "notes.txt", "report.txt"]);
    let now = |path: &str| bo.git(&["show", &format!("HEAD:{path}")]);
    assert_eq!(
        (now("aux.txt"), now("a:b.csv")),
        ("newer".into(), "a:b.csv".into())
    );
    assert!(bo
        .git(&["ls-tree", "-r", "--name-only", "HEAD"])
        .lines()
        .all(|name| !name.contains("top.easim")));
    // To another revision and back, and with files that go.
    share(
        &ada,
        &[("amp.cir", file("R1 a b 1k\n")), ("aux.txt", file("newer"))],
    );
    on_windows(&bo, &["pull", "--merge"]);
    assert_eq!(clean(), [".git", "amp.cir", "notes.txt"]);
    assert_eq!(bo.git(&["ls-files"]), "amp.cir\naux.txt\nnotes.txt\n");
    // What such a revision changed can be looked at, too.
    on_windows(&bo, &["show", "HEAD"]);
    on_windows(&bo, &["diff", "HEAD~1", "HEAD"]);
    on_windows(&bo, &["restore", "--worktree", "--", "."]);
    on_windows(&bo, &["undo"]);
    clean();
}

/// Each branch is a file in `.git`. Windows does not tell two names apart that differ only in case, and without care whoever
/// may push any branch decides what others get as `Release`.
#[test]
fn a_branch_never_takes_the_place_of_another_on_windows() {
    let (world, eve) = World::new();
    let eve = world.at(&eve);
    let base = eve.git(&["rev-parse", "HEAD"]).trim().to_owned();
    share(&eve, &[("firmware.txt", file("reviewed"))]);
    let good = eve.git(&["rev-parse", "HEAD"]).trim().to_owned();
    share(&eve, &[("firmware.txt", file("not reviewed"))]);
    let bad = eve.git(&["rev-parse", "HEAD"]).trim().to_owned();
    let point = |branches: &[(&str, &str)]| {
        let mut state = world.service.state();
        state.refs = branches
            .iter()
            .map(|(name, id)| (format!("refs/heads/{name}"), (*id).to_owned()))
            .collect();
        state.version += 1;
    };
    let beside = world.at(world.folder.path());
    point(&[("main", &base), ("Release", &good)]);
    on_windows(&beside, &["clone", "--branch", "Release", "motor", "bo"]);
    let bo = world.at(&beside.1.join("bo"));
    point(&[
        ("main", &base),
        ("Release", &good),
        ("release", &bad),
        ("aux", &bad),
        ("fix|short", &bad),
    ]);
    let words = on_windows(&bo, &["pull"]);
    assert!(
        words.contains("does not tell its name from Release"),
        "{words}"
    );
    assert!(
        words.contains("aux is not here, because Windows"),
        "{words}"
    );
    assert_eq!(bo.read("firmware.txt"), "reviewed");
    let branches = "refs/remotes/trunk/Release\nrefs/remotes/trunk/main\n";
    assert_eq!(
        bo.git(&["for-each-ref", "--format=%(refname)", "refs/remotes"]),
        branches
    );
    assert!(
        !on_windows(&bo, &["pull"]).contains("not here"),
        "said once"
    );
    // Somebody who comes later gets one of the two, and never one under the name of the other.
    on_windows(&beside, &["clone", "motor", "cy"]);
    let cy = world.at(&beside.1.join("cy"));
    assert_eq!(
        cy.git(&["rev-parse", "refs/remotes/trunk/Release"]).trim(),
        good
    );
    // The other name comes when the first is gone.
    point(&[("main", &base), ("release", &bad)]);
    on_windows(&bo, &["fetch"]);
    assert_eq!(
        bo.git(&["rev-parse", "refs/remotes/trunk/release"]).trim(),
        bad
    );
}

/// Windows would open the device, or a file of another name.
#[test]
fn a_design_gets_files_that_every_system_can_have() {
    let (world, eve) = World::new();
    let eve = world.at(&eve);
    share(
        &eve,
        &[("aux.easim.json", design("top.v", "module top; endmodule\n"))],
    );
    let bo = world.clone("bo");
    assert!(bo.read("aux_.v").starts_with("module top"));
    assert_eq!(bo.json(&["status"])["files"], json!([]));
}

/// Trunk can be stopped at any moment of a move that puts a link, or a file, in the place of a folder.
#[cfg(unix)]
#[test]
fn nothing_is_removed_through_a_link_that_a_revision_brings() {
    let (world, eve) = World::new();
    let (eve, home) = (world.at(&eve), Home::new(&world));
    share(&eve, &[("papers/thesis.docx", file("a template"))]);
    let before = eve.git(&["rev-parse", "HEAD"]);
    for (number, node) in [Node::Link("../home".into()), file("a list")]
        .into_iter()
        .enumerate()
    {
        eve.git(&["reset", "--soft", before.trim()]);
        world
            .service
            .state()
            .refs
            .insert("refs/heads/main".into(), before.trim().into());
        let copies =
            ["whole", "gone", "new"].map(|name| (name, world.clone(&format!("{name}{number}"))));
        share(&eve, &[("papers", node.clone())]);
        for (state, bo) in copies {
            bo.ok(&["fetch"]);
            let to = bo.git(&["rev-parse", "trunk/main"]);
            let papers = bo.1.join("papers");
            if state != "whole" {
                fs::remove_dir_all(&papers).unwrap();
            }
            match &node {
                _ if state != "new" => {}
                Node::Link(to) => std::os::unix::fs::symlink(to, &papers).unwrap(),
                Node::File(text) => fs::write(&papers, text).unwrap(),
            }
            let note = json!({"from": before.trim(), "to": to.trim(), "branch": "refs/heads/main", "reason": ""});
            bo.write(".git/trunk/update.json", note.to_string());
            let (done, words) = run(&bo, &["status"]);
            assert!(home.is_untouched() && done, "{state}: {words}");
            assert_eq!(bo.git(&["rev-parse", "HEAD"]), to, "{state}");
            assert_eq!(bo.json(&["status"])["files"], json!([]), "{state}");
            assert_eq!(bo.git(&["status", "--porcelain"]), "", "{state}");
        }
    }
}

/// Somebody keeps the results on another disk, behind a link that Git ignores. Then the project gets a folder of that name.
#[cfg(unix)]
#[test]
fn a_link_of_the_person_is_neither_followed_nor_replaced() {
    let (world, eve) = World::new();
    let (eve, home) = (world.at(&eve), Home::new(&world));
    let rules = (".gitignore", file("results\n"));
    share(&eve, std::slice::from_ref(&rules));
    let bo = world.clone("bo");
    std::os::unix::fs::symlink(&home.0, bo.1.join("results")).unwrap();
    for name in [
        "results/thesis.docx",
        "results/deep/new.txt",
        "results/top.easim.json",
    ] {
        share(&eve, &[rules.clone(), (name, design("top.v", "theirs"))]);
        let words = bo.bad(&["pull"], 4);
        assert!(
            words.contains("results would be overwritten"),
            "{name}: {words}"
        );
        assert!(home.is_untouched(), "{name}");
        assert!(bo
            .1
            .join("results")
            .symlink_metadata()
            .unwrap()
            .is_symlink());
        assert_eq!(bo.json(&["status"])["files"], json!([]));
    }
    // A link that the project itself brought gives way.
    fs::remove_file(bo.1.join("results")).unwrap();
    share(&eve, &[("papers", Node::Link("../home".into()))]);
    bo.ok(&["pull"]);
    share(
        &eve,
        &[
            ("papers/.gitattributes", file("* -text\n")),
            ("papers/thesis.docx", file("theirs")),
        ],
    );
    bo.ok(&["pull"]);
    assert!(home.is_untouched());
    assert_eq!(bo.read("papers/thesis.docx"), "theirs");
}

/// A move that fails is taken back. Only what the move itself put into the folder goes.
#[test]
fn a_move_that_fails_is_taken_back() {
    let (world, eve) = World::new();
    let eve = world.at(&eve);
    let bo = world.clone("bo");
    // The last file of the move cannot be written.
    bo.write(".top.v.trunk-part/x", "in the way");
    share(
        &eve,
        &[
            ("a/new.txt", file("new\n")),
            ("amp.cir", file("changed\n")),
            ("top.easim.json", design("x.v", "module top; endmodule\n")),
        ],
    );
    let (done, words) = run(&bo, &["pull"]);
    assert!(!done, "{words}");
    assert!(words.contains("top.v could not be written"), "{words}");
    assert!(bo.read("amp.cir").starts_with("R1") && !bo.1.join("a").exists());
    fs::remove_dir_all(bo.1.join(".top.v.trunk-part")).unwrap();
    assert_eq!(bo.json(&["status"])["files"], json!([]));
    bo.ok(&["pull"]);
    assert_eq!(bo.read("amp.cir"), "changed\n");
    assert!(bo.read("top.v").starts_with("module top"));
    assert_eq!(bo.json(&["status"])["files"], json!([]));
}

/// The names of written files go into a list of Git's, one on each line.
#[cfg(unix)]
#[test]
fn a_name_with_several_lines_hides_no_files() {
    let (world, eve) = World::new();
    let eve = world.at(&eve);
    let odd = "a\n*\n*.txt\r\nb";
    share(
        &eve,
        &[(
            &format!("{odd}/amp.easim.json"),
            design("top.v", "module top; endmodule\n"),
        )],
    );
    let bo = world.clone("bo");
    assert!(bo.read(&format!("{odd}/amp.v")).starts_with("module top"));
    bo.write("notes.txt", "mine\n");
    assert_eq!(bo.git(&["status", "--porcelain"]), "?? notes.txt\n");
    assert_eq!(bo.json(&["status"])["files"][0]["path"], "notes.txt");
}

/// Names, messages, lines of files and the words of a service, each with signs that clear a screen, change its title, write
/// over the line or turn the direction of writing.
#[cfg(unix)]
#[test]
fn nothing_that_others_wrote_steers_the_terminal() {
    let odd = "a\u{1b}]0;owned\u{7}\u{1b}[2J\u{9b}31m\u{202e}\u{2066}\rb";
    let (world, eve) = World::new();
    let (eve, bo) = (world.at(&eve), world.clone("bo"));
    let (text, folder) = (format!("{odd}.txt"), format!("{odd}/{odd}.easim.json"));
    share_as(
        &eve,
        &format!("Better {odd}\n\nMore {odd}\n"),
        &[
            ("amp.cir", file(&format!("R1 {odd} 1k\r\nR2 out 0 1k\n"))),
            (&text, file("x\n")),
            (&folder, design("top.v", "module top; endmodule\n")),
        ],
    );
    let busy = json!({"detail": {"code": odd, "message": odd}});
    let mut said = Vec::new();
    let mut run = |args: &[&str]| {
        for args in [args.to_vec(), [args, &["--json"]].concat()] {
            let out = bo.run(&args);
            let words = [out.stdout, out.stderr].concat();
            said.push((
                format!("{args:?}"),
                String::from_utf8_lossy(&words).into_owned(),
            ));
        }
    };
    run(&["fetch"]);
    run(&["compare", "cloud"]);
    run(&["compare", "HEAD", "trunk/main"]);
    run(&["pull"]);
    run(&["log"]);
    run(&["show", "HEAD"]);
    run(&["branch", "of-bo"]);
    run(&["reflog"]);
    run(&["complete", "--", "restore", "--worktree", ""]);
    fs::write(bo.1.join(&text), "y\n").unwrap();
    fs::write(bo.1.join("amp.cir"), format!("R1 {odd} 2k\n")).unwrap();
    run(&["status"]);
    run(&["diff"]);
    run(&["restore", "--source", odd, "--", "x"]);
    run(&["switch", odd]);
    run(&["merge", odd]);
    run(&["stash", "push", "-m", odd]);
    run(&["stash", "list"]);
    run(&["stash", "pop"]);
    run(&["commit", "-m", odd]);
    for status in [400, 409, 500] {
        world
            .service
            .fault("trunk/sync", Fault::Status(status, busy.clone(), None));
        run(&["fetch"]);
    }
    for (command, text) in said {
        let ends = text.replace("\r\n", "\n");
        let steers = |c: &char| {
            c.is_control() && !matches!(c, '\n' | '\t')
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        };
        let bad: Vec<char> = ends.chars().filter(steers).collect();
        assert!(bad.is_empty(), "{command}: {bad:?} in {text:?}");
    }
}
