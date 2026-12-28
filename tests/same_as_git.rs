//! Trunk must leave the same trees, the same status and the same files as stock Git.
//!
//! Each case drives both through one random sequence of edits on two copies of a project and compares them after
//! every step. A failure prints its seed. TRUNK_CASES=500 runs more sequences than the default.
#![cfg(unix)]
mod support;
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    fs,
    os::unix::{ffi::OsStrExt, fs::PermissionsExt},
    path::{Path, PathBuf},
    process::Output,
    time::{Duration, SystemTime},
};

struct Random(u64);
impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n
    }
    fn pick<'a, T: ?Sized>(&mut self, from: &[&'a T]) -> &'a T {
        from[self.below(from.len())]
    }
}

const NAMES: &[&[u8]] = &[
    b"a.txt",
    b"b.csv",
    b"flange v2.step",
    b"model [v1].raw",
    b"star*.cir",
    b"-dash.txt",
    b"#hash.txt",
    b"!bang.txt",
    b"quote\"d.txt",
    b"tab\there.txt",
    b"back\\slash.txt",
    b"trailing space ",
    b"gr\xc3\xb6\xc3\x9fe.txt",
    b"gro\xcc\x88\xc3\x9fe.txt",
    b"caf\xe9.txt",
    "\u{56de}\u{8def}.cir".as_bytes(),
    b"results/sweep.raw",
    b"results/plot.txt",
    b"deep/er/still/x.csv",
    b"deep/er/y.txt",
    b"deep.txt",
    b"Part.step",
    b"part.step",
    b"sub/a.txt",
    b"sub",
    b"image.bin",
    b"run.id",
];
const RULES: &[&str] = &[
    "*.txt text\n",
    "* text=auto\n",
    "*.csv text eol=crlf\n",
    "* text=auto eol=lf\n*.cir eol=crlf\n",
    "*.raw binary\n*.txt -text\n",
    "*.id ident\n",
    "results/* -text\n*.txt text=auto eol=crlf\n",
    "*.txt crlf=input\n*.csv -crlf\n",
];
const IGNORED: &[&str] = &[
    "*.raw\n",
    "results/\n",
    "deep/*\n!deep/er\n",
    "/sub\n",
    "*.log\n#hash.txt\n\\#hash.txt\n",
    "part.step\n!Part.step\n",
    "**/still\n",
    "*.txt\n!a.txt\n",
];

fn name(bytes: &[u8]) -> PathBuf {
    PathBuf::from(OsStr::from_bytes(bytes))
}

fn content(r: &mut Random) -> Vec<u8> {
    let lines = r.below(30);
    let mut out = Vec::new();
    match r.below(9) {
        0 => {}
        1 => (0..r.below(4000)).for_each(|_| out.push(r.next() as u8)),
        kind => {
            for _ in 0..lines {
                out.extend(format!("{},{}", r.below(40), r.below(5)).bytes());
                out.extend_from_slice(match kind {
                    2 | 3 => b"\r\n",
                    4 if r.below(2) == 0 => b"\r\n",
                    _ => b"\n",
                });
            }
            if r.below(5) == 0 {
                out.extend_from_slice(b"no newline at the end");
            }
        }
    }
    out
}

struct Pair {
    home: tempfile::TempDir,
    log: Vec<String>,
}

impl Pair {
    fn new() -> Self {
        let pair = Self {
            home: tempfile::tempdir().unwrap(),
            log: Vec::new(),
        };
        for side in ["git", "trunk"] {
            fs::create_dir(pair.dir(side)).unwrap();
        }
        // The same start: what `trunk init` sets up, made by stock Git on its side.
        pair.git("git", &["init", "-q", "--initial-branch=main"]);
        pair.git("git", &["config", "core.autocrlf", "false"]);
        assert!(pair.trunk(&["init"]).status.success());
        for side in ["git", "trunk"] {
            for (key, value) in [
                ("user.name", "Ada"),
                ("user.email", "ada@example.org"),
                ("merge.directoryRenames", "false"),
            ] {
                pair.git(side, &["config", key, value]);
            }
        }
        pair
    }
    fn dir(&self, side: &str) -> PathBuf {
        self.home.path().join(side)
    }
    fn git(&self, side: &str, args: &[&str]) -> Output {
        support::git(&self.dir(side), args)
    }
    fn trunk<S: AsRef<OsStr>>(&self, args: &[S]) -> Output {
        support::offline()
            .current_dir(self.dir("trunk"))
            .args(args)
            .output()
            .unwrap()
    }
    fn both(&self, change: impl Fn(&Path)) {
        change(&self.dir("git"));
        change(&self.dir("trunk"));
    }
    fn must(&self, out: Output) -> Vec<u8> {
        assert!(
            out.status.success(),
            "{:#?}\n{}",
            self.log,
            String::from_utf8_lossy(&out.stderr)
        );
        out.stdout
    }

    /// Every file with its kind, executable bit and bytes.
    fn files(&self, side: &str) -> BTreeMap<PathBuf, (char, Vec<u8>)> {
        fn walk(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, (char, Vec<u8>)>) {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                let meta = path.symlink_metadata().unwrap();
                let short = path.strip_prefix(root).unwrap().to_owned();
                if short == Path::new(".git") {
                    continue;
                }
                if meta.is_symlink() {
                    out.insert(
                        short,
                        (
                            'l',
                            fs::read_link(&path)
                                .unwrap()
                                .as_os_str()
                                .as_bytes()
                                .to_vec(),
                        ),
                    );
                } else if meta.is_dir() {
                    out.insert(short, ('d', Vec::new()));
                    walk(root, &path, out);
                } else {
                    let kind = if meta.permissions().mode() & 0o111 != 0 {
                        'x'
                    } else {
                        'f'
                    };
                    out.insert(short, (kind, fs::read(&path).unwrap()));
                }
            }
        }
        let mut out = BTreeMap::new();
        walk(&self.dir(side), &self.dir(side), &mut out);
        out
    }

    fn compare(&self) {
        let context = || format!("{:#?}", self.log);
        let (git, trunk) = (self.files("git"), self.files("trunk"));
        let differ: Vec<_> = git
            .keys()
            .chain(trunk.keys())
            .filter(|name| git.get(*name) != trunk.get(*name))
            .collect();
        assert!(
            differ.is_empty(),
            "{:?} differ, {:?} and {:?}, after {}",
            differ,
            git.get(differ[0]),
            trunk.get(differ[0]),
            context()
        );
        // Git trusts a file whose time and size it knows, and under changed rules that answer can be out of date. With
        // other times than before, every file is read. They lie in the past, because Git reads a file again that is
        // as new as its index, and that would depend on how fast this computer is.
        let steps = Duration::from_secs(self.log.len() as u64);
        let time = SystemTime::now() - Duration::from_secs(86_400) + steps;
        for (side, files) in [("git", &git), ("trunk", &trunk)] {
            for (name, _) in files
                .iter()
                .filter(|(_, (kind, _))| matches!(kind, 'f' | 'x'))
            {
                fs::File::open(self.dir(side).join(name))
                    .unwrap()
                    .set_modified(time)
                    .unwrap();
            }
        }
        for (what, args) in [
            ("trees differ", &["ls-tree", "-r", "-z", "HEAD"][..]),
            ("the index differs", &["ls-files", "-s", "-z"]),
            (
                "Git's status differs",
                &["status", "--porcelain=v1", "-z", "--no-renames"],
            ),
        ] {
            let [git, trunk] = ["git", "trunk"].map(|side| lossy(&self.git(side, args).stdout));
            let only = |a: &str, b: &str| {
                a.lines()
                    .filter(|l| !b.lines().any(|m| m == *l))
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                (only(&git, &trunk), only(&trunk, &git)),
                (vec![], vec![]),
                "{what} after {}",
                context()
            );
        }
        let said: serde_json::Value =
            serde_json::from_slice(&self.must(self.trunk(&["status", "--json"]))).unwrap();
        let mut said: Vec<String> = said["files"]
            .as_array()
            .unwrap()
            .iter()
            .map(entry)
            .collect();
        let out = self.must(self.git("trunk", &["status", "--porcelain=v1", "-z"]));
        let mut fields = out.split(|&b| b == 0).filter(|f| !f.is_empty());
        let mut expected = Vec::new();
        while let Some(field) = fields.next() {
            let old = matches!(field[0], b'R')
                .then(|| lossy(fields.next().unwrap()))
                .unwrap_or_default();
            expected.push(format!("{} {old}", lossy(field)));
        }
        // The one difference: Trunk also lists a new folder that took a tracked file's place. The next commit records
        // it, yet Git mentions it only with --untracked-files=all.
        said.retain(|line| {
            let taken = line.strip_prefix("?? ").and_then(|l| l.strip_suffix("/ "));
            expected.contains(line)
                || taken.is_none_or(|name| {
                    !expected.iter().any(|e| {
                        e[1..].starts_with(&format!("D {name} "))
                            || e.starts_with(&format!("D  {name} "))
                    })
                })
        });
        said.sort();
        expected.sort();
        assert_eq!(
            said,
            expected,
            "Trunk's status differs from Git's after {}",
            context()
        );
    }
}

/// One file of `trunk status --json` in the words of `git status --porcelain`.
fn entry(file: &serde_json::Value) -> String {
    let letter = |value: &serde_json::Value| match value.as_str() {
        None => ' ',
        Some("type_changed") => 'T',
        Some("untracked") => '?',
        Some(word) => word.chars().next().unwrap().to_ascii_uppercase(),
    };
    let code = match file["conflict"].as_str() {
        Some("both_modified") => "UU".into(),
        Some("both_added") => "AA".into(),
        Some("both_deleted") => "DD".into(),
        Some("deleted_here") => "DU".into(),
        Some("deleted_there") => "UD".into(),
        Some("added_here") => "AU".into(),
        Some("added_there") => "UA".into(),
        _ if file["unstaged"] == "untracked" => "??".into(),
        _ => format!("{}{}", letter(&file["staged"]), letter(&file["unstaged"])),
    };
    format!(
        "{code} {} {}",
        file["path"].as_str().unwrap(),
        file["old_path"].as_str().unwrap_or_default()
    )
}

fn lossy(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).replace('\0', "\n")
}

fn write(root: &Path, path: &Path, data: &[u8]) {
    let full = root.join(path);
    // A file in the way of a folder, or a folder in the way of a file, gives way: that is one of the cases.
    for above in path
        .ancestors()
        .skip(1)
        .filter(|p| !p.as_os_str().is_empty())
    {
        if root
            .join(above)
            .symlink_metadata()
            .is_ok_and(|m| !m.is_dir())
        {
            fs::remove_file(root.join(above)).unwrap();
        }
    }
    clear(&full);
    fs::create_dir_all(full.parent().unwrap()).unwrap();
    fs::write(full, data).unwrap();
}

fn clear(full: &Path) {
    match full.symlink_metadata() {
        Ok(m) if m.is_dir() => fs::remove_dir_all(full).unwrap(),
        Ok(_) => fs::remove_file(full).unwrap(),
        Err(_) => {}
    }
}

fn edit(pair: &mut Pair, r: &mut Random) {
    let path = name(r.pick(NAMES));
    // Rules that disappear are a case of their own below: what stock Git does then depends on the order of the files.
    let movable = |path: &Path, kind: char| kind != 'd' && path != Path::new(".gitattributes");
    let present: Vec<PathBuf> = pair
        .files("git")
        .into_iter()
        .filter(|(path, (kind, _))| movable(path, *kind))
        .map(|(p, _)| p)
        .collect();
    let existing = (!present.is_empty()).then(|| present[r.below(present.len())].clone());
    match (r.below(14), existing) {
        (0, Some(old)) => {
            pair.log.push(format!("delete {old:?}"));
            pair.both(|root| clear(&root.join(&old)));
        }
        (1, Some(old)) if old != path && !path.starts_with(&old) && !old.starts_with(&path) => {
            pair.log.push(format!("rename {old:?} to {path:?}"));
            pair.both(|root| {
                let data = root.join(&old).symlink_metadata().unwrap();
                if !data.is_symlink() {
                    let bytes = fs::read(root.join(&old)).unwrap();
                    fs::remove_file(root.join(&old)).unwrap();
                    write(root, &path, &bytes);
                }
            });
        }
        (2, Some(old)) => {
            pair.log
                .push(format!("toggle the executable bit of {old:?}"));
            pair.both(|root| {
                let full = root.join(&old);
                if !full.symlink_metadata().unwrap().is_symlink() {
                    let mode = full.metadata().unwrap().permissions().mode();
                    fs::set_permissions(&full, fs::Permissions::from_mode(mode ^ 0o111)).unwrap();
                }
            });
        }
        (3, Some(old)) => {
            let more = content(r);
            pair.log
                .push(format!("append {} bytes to {old:?}", more.len()));
            pair.both(|root| {
                let full = root.join(&old);
                if !full.symlink_metadata().unwrap().is_symlink() {
                    let data = [fs::read(&full).unwrap(), more.clone()].concat();
                    fs::write(&full, data).unwrap();
                }
            });
        }
        (4, _) => {
            let target = name(r.pick(NAMES));
            pair.log.push(format!("link {path:?} to {target:?}"));
            pair.both(|root| {
                write(root, &path, b"");
                clear(&root.join(&path));
                std::os::unix::fs::symlink(&target, root.join(&path)).unwrap();
            });
        }
        (5, _) => {
            let rules = r.pick(RULES);
            pair.log.push(format!("attributes {rules:?}"));
            pair.both(|root| write(root, Path::new(".gitattributes"), rules.as_bytes()));
        }
        (6, _) => {
            let rules = r.pick(IGNORED);
            pair.log.push(format!("ignore {rules:?}"));
            pair.both(|root| write(root, Path::new(".gitignore"), rules.as_bytes()));
        }
        (7, _) => {
            pair.log.push("empty folder".into());
            pair.both(|root| {
                clear(&root.join("empty"));
                fs::create_dir_all(root.join("empty/inside")).unwrap();
            });
        }
        _ => {
            let mut data = content(r);
            if r.below(12) == 0 {
                data.extend_from_slice(b"$Id: old $\n"); // one at most: in a file with more, libgit2 sees only the first
            }
            pair.log.push(format!(
                "write {path:?} {:?}",
                String::from_utf8_lossy(&data[..data.len().min(60)])
            ));
            pair.both(|root| write(root, &path, &data));
        }
    }
}

fn commit(pair: &mut Pair) {
    pair.log.push("commit".into());
    pair.must(pair.git("git", &["add", "--all", "--", "."]));
    let git = pair.git("git", &["commit", "-q", "-m", "a revision"]);
    let trunk = pair.trunk(&["commit", "-m", "a revision"]);
    assert_eq!(
        git.status.success(),
        trunk.status.success(),
        "{:#?}\n{}\n{}",
        pair.log,
        lossy(&git.stderr),
        lossy(&trunk.stderr)
    );
}

fn sequence(seed: u64) {
    let mut r = Random(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut pair = Pair::new();
    pair.log.push(format!("seed {seed}"));
    let mut branches = vec!["main".to_owned()];
    for _ in 0..r.below(5) + 1 {
        edit(&mut pair, &mut r);
    }
    commit(&mut pair);
    pair.compare();
    for step in 0..28 {
        match r.below(12) {
            0..=5 => {
                edit(&mut pair, &mut r);
            }
            6 | 7 => commit(&mut pair),
            8 => {
                let chosen = name(r.pick(NAMES));
                pair.log.push(format!("add {chosen:?}"));
                let args = [OsString::from("add"), "--".into(), chosen.clone().into()];
                let git = support::isolated("git")
                    .current_dir(pair.dir("git"))
                    .arg("--literal-pathspecs")
                    .args(&args)
                    .output()
                    .unwrap();
                let trunk = pair.trunk(&args);
                // Git also accepts a missing path that some ignore rule or link explains. What it stages must match.
                if git.status.success() {
                    assert!(
                        trunk.status.success(),
                        "{:#?}\n{}",
                        pair.log,
                        lossy(&trunk.stderr)
                    );
                }
            }
            9 => {
                let chosen = name(r.pick(NAMES));
                pair.log.push(format!("unstage {chosen:?}"));
                let git = support::isolated("git")
                    .current_dir(pair.dir("git"))
                    .args(["--literal-pathspecs", "reset", "-q", "--"])
                    .arg(&chosen)
                    .output()
                    .unwrap();
                let trunk = pair.trunk(&[
                    OsString::from("restore"),
                    "--staged".into(),
                    "--".into(),
                    chosen.into(),
                ]);
                if git.status.success() && !trunk.status.success() {
                    assert!(
                        lossy(&trunk.stderr).contains("no file called"),
                        "{:#?}\n{}",
                        pair.log,
                        lossy(&trunk.stderr)
                    );
                }
            }
            10 => {
                commit(&mut pair);
                if pair
                    .git("git", &["rev-parse", "-q", "--verify", "HEAD"])
                    .status
                    .success()
                {
                    let new = format!("b{step}");
                    pair.log.push(format!("branch {new}"));
                    pair.must(pair.git("git", &["switch", "-q", "-c", &new]));
                    pair.must(pair.trunk(&["branch", &new]));
                    pair.must(pair.trunk(&["switch", &new]));
                    branches.push(new);
                }
            }
            _ => {
                commit(&mut pair);
                let other = branches[r.below(branches.len())].clone();
                let merge = r.below(2) == 0;
                pair.log.push(format!(
                    "{} {other}",
                    if merge { "merge" } else { "switch to" }
                ));
                if !merge {
                    let git = pair.git(
                        "git",
                        &[
                            "switch",
                            "-q",
                            "--no-overwrite-ignore",
                            "--no-guess",
                            "--",
                            &other,
                        ],
                    );
                    let trunk = pair.trunk(&["switch", &other]);
                    assert_eq!(
                        git.status.success(),
                        trunk.status.success(),
                        "{:#?}\n{}\n{}",
                        pair.log,
                        lossy(&git.stderr),
                        lossy(&trunk.stderr)
                    );
                } else {
                    let git = pair.git(
                        "git",
                        &[
                            "merge",
                            "-q",
                            "--no-edit",
                            "--no-overwrite-ignore",
                            "--",
                            &other,
                        ],
                    );
                    let trunk = pair.trunk(&["merge", &other]);
                    assert_eq!(
                        git.status.success(),
                        trunk.status.success(),
                        "{:#?}\n{}\n{}",
                        pair.log,
                        lossy(&git.stderr),
                        lossy(&trunk.stderr)
                    );
                    if pair.dir("git").join(".git/MERGE_HEAD").exists() {
                        let files = |side| {
                            lossy(
                                &pair
                                    .git(side, &["diff", "--name-only", "--diff-filter=U", "-z"])
                                    .stdout,
                            )
                        };
                        assert_eq!(files("git"), files("trunk"), "{:#?}", pair.log);
                        pair.log.push("abort the merge".into());
                        if !pair.git("git", &["merge", "--abort"]).status.success() {
                            break; // new rules made an old file look edited, and then Git gives up
                        }
                        pair.must(pair.trunk(&["merge", "--abort"]));
                    }
                }
            }
        }
        pair.compare();
    }
}

#[test]
fn random_work_ends_the_same() {
    let cases = std::env::var("TRUNK_CASES")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(16);
    let first = std::env::var("TRUNK_SEED")
        .ok()
        .and_then(|n| n.parse().ok())
        .unwrap_or(1);
    for seed in first..first + cases {
        sequence(seed);
    }
}

#[test]
fn files_are_stored_by_the_rules_of_the_revision_they_are_in() {
    let pair = Pair::new();
    let blob = |name: &str| pair.must(pair.git("trunk", &["show", &format!("HEAD:{name}")]));
    pair.both(|root| {
        write(root, Path::new(".gitattributes"), b"*.csv text\n");
        write(root, Path::new("a.csv"), b"1\r\n");
    });
    pair.must(pair.trunk(&["commit", "-m", "with rules"]));
    assert_eq!(blob("a.csv"), b"1\n");
    pair.both(|root| {
        clear(&root.join(".gitattributes"));
        write(root, Path::new("a.csv"), b"2\r\n");
        write(root, Path::new("b.csv"), b"3\r\n");
    });
    pair.must(pair.trunk(&["commit", "-m", "without rules"]));
    assert_eq!(
        (blob("a.csv"), blob("b.csv")),
        (b"2\r\n".to_vec(), b"3\r\n".to_vec())
    );
    assert_eq!(
        lossy(&pair.must(pair.git("trunk", &["status", "--porcelain"]))),
        ""
    );
}

#[test]
fn new_rules_apply_to_a_file_that_was_saved_again() {
    let pair = Pair::new();
    let two_days_ago = SystemTime::now() - Duration::from_secs(172_800);
    let saved_again = |days: u64| {
        fs::File::open(pair.dir("trunk").join("a.txt"))
            .unwrap()
            .set_modified(two_days_ago + Duration::from_secs(days * 86_400))
            .unwrap();
    };
    pair.both(|root| {
        write(root, Path::new(".gitattributes"), b"* text=auto eol=lf\n");
        write(root, Path::new("a.txt"), b"1\r\n");
    });
    pair.must(pair.trunk(&["commit", "-m", "Linux line endings"]));
    saved_again(0);
    pair.must(pair.trunk(&["status"]));
    pair.both(|root| write(root, Path::new(".gitattributes"), b"*.csv text\n"));
    saved_again(1);
    let said = lossy(&pair.must(pair.trunk(&["status"])));
    assert!(said.contains(" M a.txt"), "{said}");
    pair.must(pair.trunk(&["commit", "-m", "as they are"]));
    assert_eq!(
        pair.must(pair.git("trunk", &["show", "HEAD:a.txt"])),
        b"1\r\n"
    );
}
