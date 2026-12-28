//! The command line itself: help, typing errors, completions, a terminal's colour and width, and the commands that
//! lead to the website.
#![cfg(all(unix, feature = "development-api"))]
mod support;
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    path::Path,
    process::Stdio,
};
use support::world::{good, World};

const BOARD: &str = include_str!("../crates/files/tests/fixtures/rlc.kicad_pcb");

fn trunk(cwd: &Path, args: &[&str]) -> (i32, String, String) {
    let out = support::offline()
        .current_dir(cwd)
        .args(args)
        .output()
        .unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap();
    (
        out.status.code().unwrap(),
        text(out.stdout),
        text(out.stderr),
    )
}

#[test]
fn every_command_explains_itself_with_an_example() {
    let nowhere = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| trunk(nowhere.path(), args);
    let (code, overview, _) = run(&["help"]);
    assert_eq!((code, &overview), (0, &run(&[]).1));
    let commands: Vec<&str> = overview
        .lines()
        .filter(|line| line.starts_with("  ") && !line.starts_with("   "))
        .map(|line| line.split_whitespace().next().unwrap())
        .collect();
    assert!(commands.len() > 40 && commands.contains(&"revert"));
    for command in commands {
        let (code, about, _) = run(&["help", command]);
        assert_eq!((code, &about), (0, &run(&[command, "--help"]).1));
        assert!(
            about.contains(&format!("\nExample\n  trunk {command}")),
            "{about}"
        );
        // What the help names is there: a wrong use of it is answered with its usage or its own words.
        let (_, _, said) = run(&[command, "--no-such-option"]);
        assert!(
            !said.contains("is not a Trunk command"),
            "{command}: {said}"
        );
    }
    for (typed, meant) in [("comit", "commit"), ("psuh", "push"), ("stauts", "status")] {
        let (code, _, said) = run(&[typed]);
        assert_eq!(
            (code, said),
            (
                2,
                format!("trunk: {typed} is not a Trunk command. Did you mean trunk {meant}?\n")
            )
        );
    }
    assert!(run(&["frobnicate"]).2.contains("Run trunk help"));
}

#[test]
fn every_command_in_the_documents_exists() {
    let nowhere = tempfile::tempdir().unwrap();
    let mut seen = 0;
    for document in [
        include_str!("../design/USER_FLOWS.md"),
        include_str!("../REMOTE.md"),
    ] {
        let spans = document.split('`').skip(1).step_by(2);
        let named = spans.filter_map(|span| span.strip_prefix("trunk "));
        for command in named.filter_map(|rest| rest.split_whitespace().next()) {
            if command.starts_with("--") || command == "COMMAND" {
                continue;
            }
            let (code, _, said) = trunk(nowhere.path(), &["help", command]);
            assert!(code == 0 || command == "help", "{command}: {said}");
            seen += 1;
        }
    }
    assert!(seen > 80, "{seen}");
}

#[test]
fn a_mistyped_branch_is_recognized() {
    let (world, path) = World::new();
    let ada = world.at(&path);
    ada.ok(&["branch", "wide-bore"]);
    assert!(ada
        .bad(&["switch", "wide-boer"], 1)
        .contains("Did you mean wide-bore?"));
    // It would otherwise become a new branch on the project.
    assert!(ada
        .bad(&["push", "wide-boer"], 1)
        .contains("Did you mean wide-bore?"));
}

#[test]
fn shells_complete_commands_branches_and_files() {
    let (world, path) = World::new();
    let ada = world.at(&path);
    ada.ok(&["branch", "wide-bore"]);
    ada.write("Boards/amp one.txt", "new\n");
    ada.write("amp.cir", "changed\n");
    let words = |typed: &[&str]| {
        let found = ada.ok(&[&["complete", "--"], typed].concat());
        found.lines().map(str::to_owned).collect::<Vec<_>>()
    };
    assert_eq!(words(&["re"]), ["reflog", "resolve", "restore", "revert"]);
    assert_eq!(words(&["switch", ""]), ["main", "wide-bore"]);
    assert_eq!(words(&["merge", "tr"]), ["trunk/main"]);
    assert_eq!(
        words(&["add", ""]),
        ["--plain", "Boards/amp one.txt", "amp.cir"]
    );
    assert_eq!(words(&["formats", "set", "circuit", "k"]), ["kicad_sch"]);
    assert_eq!(words(&["push", "--"]), ["--delete", "--force", "--tags"]);
    assert_eq!(words(&["run", "--", "ng"]), [""; 0]);
    let below = world.at(&path.join("Boards"));
    assert_eq!(below.ok(&["complete", "--", "add", "a"]), "amp one.txt\n");

    // The script for bash, as bash runs it.
    let script = r#"source <(trunk completions bash)
        COMP_WORDS=(trunk add B) COMP_CWORD=2; _trunk; printf '%s\n' "${COMPREPLY[@]}"
        COMP_WORDS=(trunk swi) COMP_CWORD=1; _trunk; printf '%s\n' "${COMPREPLY[@]}""#;
    let folder = Path::new(env!("CARGO_BIN_EXE_trunk"))
        .parent()
        .unwrap()
        .display();
    let path = format!("{folder}:{}", std::env::var("PATH").unwrap());
    let out = support::isolated("bash")
        .env("PATH", path)
        .current_dir(&ada.1)
        .args(["-c", script])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "Boards/amp\\ one.txt\nswitch\n"
    );
    for shell in ["zsh", "fish", "powershell"] {
        assert!(ada.ok(&["completions", shell]).contains("trunk complete"));
    }
    ada.bad(&["completions", "tcsh"], 2);
}

/// Run it as somebody at a terminal does, `width` columns wide. util-linux makes the terminal, and without that program
/// there is no answer.
fn at_a_terminal(
    cwd: &Path,
    width: usize,
    args: &str,
    variables: &[(&str, &str)],
) -> Option<String> {
    let line = format!(
        "stty rows 40 cols {width}; '{}' {args}",
        env!("CARGO_BIN_EXE_trunk")
    );
    let out = support::offline_as("script")
        .args(["-qec", &line, "/dev/null"])
        .env("TERM", "xterm")
        .env_remove("CI")
        .envs(variables.iter().copied())
        .current_dir(cwd)
        .stdin(Stdio::null())
        .output()
        .ok()?;
    Some(String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n"))
}

#[test]
fn colour_and_width_are_for_terminals_only() {
    let (world, path) = World::new();
    let ada = world.at(&path);
    let long = "Simulations/Rectifiers-and-filters/version-three-with-a-long-name/rectifier.txt";
    ada.write(long, "new\n");
    ada.ok(&["add", long]);
    let plain = ada.ok(&["status"]);
    assert!(plain.contains(&format!("A  {long}\n")) && !plain.contains('\x1b'));
    let Some(seen) = at_a_terminal(&path, 60, "status", &[]) else {
        return;
    };
    let line = seen
        .lines()
        .find(|line| line.contains("rectifier.txt"))
        .unwrap();
    assert!(
        line.starts_with("\x1b[32mA\x1b[0m  Simulations/") && line.contains('…'),
        "{seen:?}"
    );
    let seen = at_a_terminal(&path, 60, "status", &[("NO_COLOR", "1")]).unwrap();
    assert!(!seen.contains('\x1b'), "{seen:?}");
    assert!(
        seen.lines().all(|line| line.chars().count() <= 60),
        "{seen}"
    );
    let help = at_a_terminal(&path, 70, "help", &[("NO_COLOR", "1")]).unwrap();
    assert!(
        help.lines()
            .filter(|l| l.starts_with("  "))
            .all(|l| l.chars().count() <= 70),
        "{help}"
    );
}

#[test]
fn a_push_under_a_new_name_makes_a_branch_on_the_project() {
    let (world, path) = World::new();
    let ada = world.at(&path);
    ada.write("rlc.eapcb.json", json!({"format": "engacademi.pcb.project.v1", "design": {"title": "RLC"}, "document": {"format": "engacademi.kicad.document.v1",
        "board": BOARD, "project": "{\"net_settings\":{}}", "rules": null, "bindings": {}, "components": [], "circuitHash": null}}).to_string());
    ada.write("sweep.csv", "1,2\n");
    ada.ok(&["commit", "-m", "Drop test"]);
    ada.write("README.md", "Not committed\n");
    let said = ada.ok(&["push", "drop-test"]);
    let lines: Vec<&str> = said.lines().collect();
    assert_eq!(
        lines[0],
        "Pushed 1 commit to drop-test, a new branch on the project."
    );
    assert!(
        lines[1].starts_with("  rlc.kicad_pcb, sweep.csv, ") && lines[1].ends_with("B"),
        "{said}"
    );
    assert_eq!(
        lines[2],
        "README.md is not committed, so it was not sent. trunk commit -m TEXT saves it."
    );
    assert!(lines[3].starts_with("http"), "{said}");
    let id = ada.git(&["rev-parse", "HEAD"]).trim().to_owned();
    assert_eq!(world.service.state().refs["refs/heads/drop-test"], id);
    assert_ne!(world.service.state().refs["refs/heads/main"], id);
    assert_eq!(ada.git(&["branch", "--show-current"]), "main\n");

    // Nothing to send, and the reason why somebody may be waiting for a file.
    let said = ada.ok(&["push", "drop-test"]);
    assert_eq!(
        said.lines().next(),
        Some("drop-test is up to date on the project.")
    );
    assert!(
        said.contains("\nREADME.md is not committed, so it was not sent."),
        "{said}"
    );
    ada.ok(&["restore", "--worktree", "--", "README.md"]);
    let said = ada.ok(&["push", "drop-test"]);
    assert!(
        said.starts_with("drop-test is up to date on the project.\n")
            && !said.contains("not committed"),
        "{said}"
    );
    let said = ada.ok(&["push", "again"]);
    assert!(
        said.starts_with(
            "again is a new branch on the project. Its revisions were there already.\n"
        ),
        "{said}"
    );
    // It goes on from there as any branch does, and does not go back.
    ada.save("sweep.csv", "1,3\n", "Second drop");
    let sent = ada.json(&["push", "drop-test"]);
    assert_eq!(
        (&sent["commits"], &sent["created"], &sent["names"]),
        (&json!(1), &json!([]), &json!(["sweep.csv"]))
    );
    let bo = world.clone("bo");
    bo.save("other.txt", "x\n", "Something else");
    let refused = bo.bad(&["push", "drop-test"], 4);
    assert!(
        refused.contains("drop-test on the project has revisions that you do not have here."),
        "{refused}"
    );
}

#[test]
fn a_project_and_its_files_open_on_the_website() {
    let (world, path) = World::new();
    let ada = world.at(&path);
    ada.write("Boards/rlc é.eapcb.json", json!({"format": "engacademi.pcb.project.v1", "design": {"title": "RLC"}, "document": {"format": "engacademi.kicad.document.v1",
        "board": BOARD, "project": "{\"net_settings\":{}}", "rules": null, "bindings": {}, "components": [], "circuitHash": null}}).to_string());
    ada.ok(&["commit", "-m", "Board"]);
    let base = "https://www.engacademi.org/community/projects/motor/workspace/version-control?view=files&ref=main";
    let page = |args: &[&str]| ada.json(args)["url"].as_str().unwrap().to_owned();
    assert_eq!(page(&["open"]), base);
    assert!(ada
        .bad(&["open", "Boards/rlc é.kicad_pcb"], 1)
        .contains("is not on the project"));
    ada.ok(&["push"]);
    assert_eq!(
        page(&["open", "Boards/rlc é.kicad_pcb"]),
        format!("{base}&path=Boards%2Frlc+%C3%A9.eapcb.json")
    );
    assert_eq!(page(&["open", "Boards"]), format!("{base}&path=Boards%2F"));
    // A branch that only this copy has is not on the website yet.
    ada.ok(&["branch", "idea"]);
    ada.ok(&["switch", "idea"]);
    assert_eq!(page(&["open"]), base);
}

/// The website's file about the newest release. Returns its address, and what it was asked.
fn announce(answer: &'static str) -> (String, std::thread::JoinHandle<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!(
        "http://{}/trunk/latest.json",
        listener.local_addr().unwrap()
    );
    let asked = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = vec![0; 4096];
        let length = stream.read(&mut request).unwrap();
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
            answer.len()
        )
        .unwrap();
        String::from_utf8_lossy(&request[..length]).into_owned()
    });
    (address, asked)
}

#[test]
fn a_newer_version_is_announced_without_saying_who_asks() {
    let home = tempfile::tempdir().unwrap();
    let check = |address: &str, json: bool| {
        let mut command = support::isolated(env!("CARGO_BIN_EXE_trunk"));
        command
            .env("HOME", home.path())
            .env("TRUNK_LATEST_URL", address)
            .env("TRUNK_TOKEN", "secret");
        command
            .args(["update", "--check"])
            .args(json.then_some("--json"))
            .current_dir(home.path());
        good(&["update"], command.output().unwrap())
    };
    let (address, asked) = announce(
        r#"{"version": "99.1.0", "date": "2027-02-01", "notes": "https://www.engacademi.org/trunk/99", "windows": {}}"#,
    );
    let said = check(&address, false);
    assert!(
        said.starts_with("Trunk 99.1.0 of 2027-02-01 is out, and you have "),
        "{said}"
    );
    assert!(said.contains("Get it from https://www.engacademi.org/trunk\nWhat is new: https://www.engacademi.org/trunk/99\n"), "{said}");
    let asked = asked.join().unwrap().to_lowercase();
    assert!(
        asked.contains("user-agent: trunk\r\n")
            && !asked.contains("secret")
            && !asked.contains("linux"),
        "{asked}"
    );
    let (address, _asked) = announce(concat!(
        r#"{"version": ""#,
        env!("CARGO_PKG_VERSION"),
        r#""}"#
    ));
    let same: Value = serde_json::from_str(&check(&address, true)).unwrap();
    assert_eq!(
        (&same["newer"], &same["installed"]),
        (&json!(false), &json!(env!("CARGO_PKG_VERSION")))
    );
}

#[test]
fn a_person_at_a_terminal_hears_of_it_once_a_day() {
    let (world, path) = World::new();
    let cache = tempfile::tempdir().unwrap();
    let (address, asked) = announce(r#"{"version": "99.1.0"}"#);
    let variables = [
        ("TRUNK_TOKEN", support::TOKEN),
        ("TRUNK_API_URL", &world.service.address),
        ("TRUNK_LATEST_URL", &address),
        ("XDG_CACHE_HOME", cache.path().to_str().unwrap()),
        ("NO_PROXY", "127.0.0.1"),
    ];
    let mut script = world.trunk(&path);
    script.envs(variables).arg("fetch");
    assert_eq!(
        good(&["fetch"], script.output().unwrap()).lines().count(),
        1
    );
    assert!(!asked.is_finished(), "a script does not ask");
    let Some(first) = at_a_terminal(&path, 100, "fetch", &variables) else {
        return;
    };
    let news = "Trunk 99.1.0 is out, and you have ";
    assert!(
        first.contains(news) && first.contains("trunk update --check says more."),
        "{first}"
    );
    assert!(!at_a_terminal(&path, 100, "fetch", &variables)
        .unwrap()
        .contains(news));
}

#[test]
fn scripts_get_facts_and_not_sentences() {
    let (world, path) = World::new();
    let ada = world.at(&path);
    let id = ada.git(&["rev-parse", "HEAD"]).trim().to_owned();
    assert_eq!(ada.json(&["branch", "idea"])["branch"], "idea");
    assert_eq!(ada.json(&["switch", "idea"])["commit"], id);
    ada.write("README.md", "aside\n");
    ada.ok(&["stash", "push", "-m", "aside"]);
    assert_eq!(
        ada.json(&["stash", "list"])["shelved"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(ada.json(&["reflog"])["moves"][0]["commit"], id);
    let saved = ada.json(&["export-file", "HEAD", "README.md", "--output", "old.md"]);
    assert!(fs::read_to_string(saved["path"].as_str().unwrap())
        .unwrap()
        .contains("Amplifier"));
}

#[test]
fn whoever_is_signed_in_is_the_author_until_git_knows_better() {
    let folder = tempfile::tempdir().unwrap();
    let run = |token: Option<&str>, args: &[&str]| {
        let mut command = support::isolated(env!("CARGO_BIN_EXE_trunk"));
        command
            .env("HOME", folder.path())
            .env("TRUNK_API_URL", "http://127.0.0.1:9");
        if let Some(token) = token {
            command.env("TRUNK_TOKEN", token);
        }
        command
            .current_dir(folder.path())
            .args(args)
            .output()
            .unwrap()
    };
    // {"sub": "ari"}, as the website signs it. The name is read here, and only the website trusts it.
    let ari = "e30.eyJzdWIiOiJhcmkifQ.x";
    good(&["init"], run(None, &["init"]));
    std::fs::write(folder.path().join("amp.cir"), "R1 in out 1k\n").unwrap();
    let nobody = run(None, &["commit", "-m", "First"]);
    assert!(!nobody.status.success());
    let said = String::from_utf8_lossy(&nobody.stderr).into_owned();
    assert!(
        said.contains("trunk auth login") && said.contains("trunk identity"),
        "{said}"
    );
    good(&["commit"], run(Some(ari), &["commit", "-m", "First"]));
    let author = || {
        let shown = support::git(
            folder.path(),
            &["log", "-1", "--format=%an <%ae>, %cn <%ce>"],
        );
        String::from_utf8(shown.stdout).unwrap().trim().to_owned()
    };
    let known = "ari <ari@users.engacademi.org>";
    assert_eq!(author(), format!("{known}, {known}"));
    // The installed Git never heard of ari. It is told, for a merge that needs a person and for a project with a hook.
    let ok = |args: &[&str]| good(args, run(Some(ari), args));
    let amp = |text: &str| fs::write(folder.path().join("amp.cir"), text).unwrap();
    ok(&["branch", "other"]);
    amp("R1 in out 2k\n");
    ok(&["commit", "-m", "Here"]);
    ok(&["switch", "other"]);
    amp("R1 in out 3k\n");
    ok(&["commit", "-m", "There"]);
    let asked = run(Some(ari), &["merge", "main"]);
    let said = String::from_utf8_lossy(&asked.stderr).into_owned();
    assert!(said.contains("amp.cir"), "{said}");
    ok(&["resolve", "amp.cir", "--mine"]);
    let hook = folder.path().join(".git/hooks/pre-commit");
    fs::create_dir_all(hook.parent().unwrap()).unwrap();
    fs::write(&hook, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    ok(&["merge", "--continue"]);
    assert_eq!(author(), format!("{known}, {known}"));
    amp("R1 in out 4k\n");
    ok(&["commit", "-m", "Checked"]);
    assert_eq!(author(), format!("{known}, {known}"));
    good(
        &["identity"],
        run(Some(ari), &["identity", "Ari Lin", "ari@example.org"]),
    );
    std::fs::write(folder.path().join("amp.cir"), "R1 in out 2k\n").unwrap();
    good(&["commit"], run(Some(ari), &["commit", "-m", "Second"]));
    assert_eq!(
        author(),
        "Ari Lin <ari@example.org>, Ari Lin <ari@example.org>"
    );
}
