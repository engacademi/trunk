#![cfg(feature = "development-api")]
mod support;

#[test]
fn member_list_supports_remote_search_cursor_and_expired_accounts() {
    fn run(args: &[&str], token: &str) -> std::process::Output {
        support::cli()
            .env("TRUNK_TOKEN", token)
            .args(["project", "list"])
            .args(args)
            .output()
            .unwrap()
    }
    let first = run(&[], support::TOKEN);
    assert!(first.status.success());
    assert_eq!(
        String::from_utf8_lossy(&first.stdout),
        "mech\teditor\tMounting flange\nNext cursor: more==\n"
    );
    let second = run(&["--cursor", "more=="], support::TOKEN);
    assert_eq!(
        String::from_utf8_lossy(&second.stdout),
        "clock\towner\tClock\n"
    );
    let filtered = run(&["--search", "Filter & PCB", "--archived"], support::TOKEN);
    assert_eq!(
        String::from_utf8_lossy(&filtered.stdout),
        "No matching projects.\n"
    );
    assert!(!run(&["--cursor", "bad-url"], support::TOKEN)
        .status
        .success());
    for token in ["expired", "inactive"] {
        let result = run(&[], token);
        assert!(!result.status.success() && result.stdout.is_empty());
    }
}

#[test]
fn open_checks_membership_before_showing_a_website_only_project() {
    let data = tempfile::tempdir().unwrap();
    let run = |slug: &str| {
        support::cli()
            .env("LOCALAPPDATA", data.path())
            .env("HOME", data.path())
            .env("XDG_DATA_HOME", data.path())
            .env("TRUNK_WAIT", "1")
            .args(["project", "open", slug])
            .output()
            .unwrap()
    };
    let member = run("mech");
    assert!(
        member.status.success(),
        "{}",
        String::from_utf8_lossy(&member.stderr)
    );
    let detail = String::from_utf8(member.stdout).unwrap();
    assert!(
        detail.contains("Mounting flange (editor)")
            && detail.contains("https://www.engacademi.org/community/projects/mech/workspace")
    );
    for (slug, expected) in [
        ("forbidden", "does not have access to this project"),
        ("missing", "you are not a member of it"),
        ("retry", "Too many requests"),
        (
            "expired",
            "Your session has ended. Sign in again with trunk auth login.",
        ),
        ("mixed", "answered about another project"),
    ] {
        let result = run(slug);
        assert!(!result.status.success() && result.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(expected),
            "{slug}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
    }
    assert!(!data.path().join("Eng Academi/Trunk/Projects").exists());
}

#[test]
fn website_files_follow_the_scoped_cursor() {
    let run = |args: &[&str]| {
        support::cli()
            .args(["project", "files", "mech"])
            .args(args)
            .output()
            .unwrap()
    };
    let page = run(&[]);
    assert!(page.status.success());
    assert_eq!(
        String::from_utf8_lossy(&page.stdout),
        "model.stl\tv2\t4096 B\nNext cursor: 112\n"
    );
    let next = run(&["--before", "112"]);
    assert!(next.status.success());
    assert_eq!(
        String::from_utf8_lossy(&next.stdout),
        "No files in this project.\n"
    );
    assert!(!run(&["--before", "4"]).status.success());
    assert!(!run(&["--before", "0"]).status.success());
}

#[test]
fn active_branches_span_folder_pages_and_keep_the_recorded_sources_and_creator() {
    let result = support::cli()
        .args(["project", "branches", "mech"])
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&result.stdout),
        "Branch\tSources\tCreator\tFolder\nmain\t\t\t7\ntune\tmain, bias\tAda\t12\n"
    );
    let files = support::cli()
        .args(["project", "files", "mech", "--folder", "12"])
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&files.stdout),
        "tune.csv\tv3\t800 B\n"
    );
}

#[test]
fn native_asset_links_follow_the_website_file_classifier() {
    use trunk::projects::WebsiteFile;
    for (name, mime, route) in [
        ("Heat.EAMAT.json", "", "toolbox?stream=materials&asset=42"),
        ("Part 1.DXF", "", "toolbox?stream=mechanical&asset=42"),
        (
            "Board.KICAD_PCB",
            "",
            "toolbox?stream=electrical&circuit_asset=42",
        ),
        ("Model.easIm.json", "", "toolbox?asset=42"),
        (
            "Filter.asc",
            "",
            "toolbox?stream=electrical&circuit_asset=42",
        ),
        ("Cooling.step", "", "media?asset=42"),
        ("Results.xlsx", "", "media?asset=42"),
        ("script", "text/x-python; charset=utf-8", "github?asset=42"),
        ("circuit.sv", "", "github?asset=42"),
    ] {
        let mut file = WebsiteFile {
            id: 42,
            name: name.into(),
            mime: mime.into(),
            size: 350,
            version: 3,
        };
        assert_eq!(
            file.website_url("sample").unwrap(),
            format!("https://www.engacademi.org/community/projects/sample/workspace/{route}")
        );
        assert!(file.website_url("../outside").is_none());
        file.id = 0;
        assert!(file.website_url("sample").is_none());
    }
}
