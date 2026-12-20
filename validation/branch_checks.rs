use super::*;
use std::collections::BTreeSet;
use std::process::Command;
use std::time::Instant;

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "NUL" } else { "/dev/null" },
        )
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}

fn ancestors(map: &Map, id: &str) -> BTreeSet<String> {
    let mut todo = vec![id.to_owned()];
    let mut seen = BTreeSet::new();
    while let Some(next) = todo.pop() {
        if seen.insert(next.clone()) {
            let node = map
                .nodes
                .iter()
                .find(|n| n.id == next)
                .expect("All edges must resolve");
            todo.extend(node.parents.iter().cloned());
        }
    }
    seen
}

#[test]
fn real_refs_forks_merges_aliases_and_independent_roots() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    git(root, &["init", "--initial-branch=main", "--template="]);
    for (key, value) in [
        ("user.name", "engacademi"),
        ("user.email", "admin@engacademi.org"),
        ("credential.username", "engacademi"),
        ("commit.gpgsign", "false"),
    ] {
        git(root, &["config", "--local", key, value]);
    }
    for var in ["GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"] {
        assert!(git(root, &["var", var]).starts_with("engacademi <admin@engacademi.org> "));
    }
    let tree = git(root, &["write-tree"]);
    let mark = |message: &str, parents: &[&str]| {
        let mut args = vec!["commit-tree", &tree, "-m", message];
        for parent in parents {
            args.extend(["-p", *parent]);
        }
        git(root, &args)
    };
    let start = mark("initial", &[]);
    let left = mark("baseline", &[&start]);
    let step = mark("intermediate", &[&start]);
    let right = mark("variant", &[&step]);
    let merged = mark("combined", &[&left, &right]);
    let orphan = mark("independent", &[]);
    let heads = [
        ("refs/heads/main", &left),
        ("refs/heads/large-bore", &right),
        ("refs/heads/review/merged", &merged),
        ("refs/remotes/trunk/large-bore", &right),
        (
            "refs/heads/design/family-with-an-unusually-long-branch-name",
            &orphan,
        ),
    ];
    for (name, id) in heads {
        git(root, &["update-ref", name, id]);
    }
    let mut times = Vec::new();
    for scope in ["as-created", "advanced-main"] {
        if scope == "advanced-main" {
            let tip = mark("new brief", &[&left]);
            git(root, &["update-ref", "refs/heads/main", &tip]);
        }
        let refs = super::super::preview::branches(root).unwrap();
        let head_ids: HashSet<_> = refs.iter().map(|r| r.id.as_str()).collect();
        let mut trials = Vec::new();
        for _ in 0..3 {
            let t = Instant::now();
            let names = super::super::preview::branches(root).unwrap();
            let baseline = t.elapsed().as_micros();
            let t = Instant::now();
            let map = local(root, &names).unwrap();
            trials.push((baseline, t.elapsed().as_micros()));
            assert_eq!(names.len(), heads.len());
            assert_eq!(
                map.map
                    .nodes
                    .iter()
                    .filter(|n| n.id.starts_with("ref:"))
                    .count(),
                names.len()
            );
        }
        times.push(trials);
        let view = local(root, &refs).unwrap();
        assert!(!view.limited);
        assert_eq!(
            view.map
                .nodes
                .iter()
                .filter(|n| n.id.starts_with("ref:"))
                .count(),
            heads.len()
        );
        assert_eq!(view.map.nodes.iter().filter(|n| n.current).count(), 1);
        for branch in &refs {
            let ancestry = ancestors(&view.map, &ref_id(&branch.name));
            for other in &refs {
                let divergent = git(
                    root,
                    &[
                        "rev-list",
                        "--count",
                        &format!("{}..{}", branch.id, other.id),
                    ],
                );
                // Shared aliases connect via their commit rather than pointing at one another.
                let candidate = if refs.iter().filter(|r| r.id == other.id).count() > 1 {
                    commit_id(&other.id)
                } else {
                    ref_id(&other.name)
                };
                assert_eq!(
                    ancestry.contains(&candidate),
                    divergent == "0",
                    "{scope} {} from {}",
                    branch.name,
                    other.name
                );
            }
        }
        assert_eq!(head_ids.len(), 4);
        assert!(view.map.nodes.iter().any(|n| n.parents.len() == 2));
        assert!(!view.map.nodes.iter().any(|n| n.id == commit_id(&step)));
    }
    eprintln!("Ref listing and additional on-demand map in microseconds, (list, map) by fixture: {times:?}.");
}

#[test]
fn ancestry_boundary_keeps_old_refs_and_empty_repo_has_no_nodes() {
    assert!(build_local(&[], "").map.nodes.is_empty());
    let id = |i| format!("{i:040x}");
    let lines = (1..=COMMITS + 2)
        .rev()
        .map(|i| format!("{} {}", id(i), id(i - 1)))
        .collect::<Vec<_>>()
        .join("\n");
    let refs = vec![
        Branch {
            name: "main".into(),
            id: id(COMMITS + 2),
            current: true,
            remote: false,
        },
        Branch {
            name: "old".into(),
            id: id(1),
            current: false,
            remote: false,
        },
    ];
    let result = build_local(&refs, &lines);
    assert!(result.limited);
    assert_eq!(result.initial_selection(None), Some(ref_id("main")));
    assert!(result.map.nodes.iter().any(|n| n.id == ref_id("old")));
    assert!(!ancestors(&result.map, &ref_id("main")).contains(&ref_id("old")));
}
