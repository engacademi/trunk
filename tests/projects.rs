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
