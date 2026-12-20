use std::process::Command;

#[test]
fn production_cli_help_and_untrusted_origin_gate() {
    let project = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_trunk"))
            .current_dir(project.path())
            .env("TRUNK_API_URL", "https://untrusted.example.invalid")
            .env("TRUNK_TOKEN", "fixture")
            .args(args)
            .output()
            .unwrap()
    };
    assert!(run(&["--help"]).status.success());
    assert!(run(&["--version"]).status.success());
    assert!(run(&["auth", "--help"]).status.success());
    assert!(!run(&["init"]).status.success());
    assert!(!project.path().join(".git").exists());
}

#[cfg(not(feature = "development-api"))]
#[test]
fn shipping_binary_refuses_local_account_services() {
    let project = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_trunk"))
        .current_dir(project.path())
        .env("TRUNK_API_URL", "http://127.0.0.1:8901")
        .env("TRUNK_TOKEN", "fixture")
        .arg("init")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr)
        .contains("requires the Eng Academi account service"));
    assert!(!project.path().join(".git").exists());
}

#[cfg(feature = "development-api")]
mod support;

#[cfg(feature = "development-api")]
#[test]
fn valid_account_is_required_before_project_io() {
    let project = tempfile::tempdir().unwrap();
    for token in ["expired", "inactive", "no-identity", "redirect"] {
        let output = support::cli()
            .current_dir(project.path())
            .env("TRUNK_TOKEN", token)
            .arg("init")
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(!project.path().join(".git").exists());
    }
    let output = support::cli().args(["auth", "status"]).output().unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8(output.stdout)
        .unwrap()
        .contains("reviewer"));
    let output = support::cli()
        .current_dir(project.path())
        .arg("init")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(project.path().join(".git").exists());
}

#[cfg(feature = "development-api")]
#[cfg_attr(not(windows), ignore = "requires an unlocked OS credential store")]
#[test]
fn saved_sign_in_is_shared_across_processes_and_removed_on_logout() {
    use std::{io::Write, process::Stdio};
    // Unique listener port isolates the OS entry from the user's production login.
    let run = |args: &[&str], secret: Option<&str>| {
        let mut child = support::cli()
            .env_remove("TRUNK_TOKEN")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        if let Some(secret) = secret {
            child
                .stdin
                .take()
                .unwrap()
                .write_all(secret.as_bytes())
                .unwrap();
        }
        child.wait_with_output().unwrap()
    };
    let logged_out = run(&["auth", "logout"], None);
    assert!(
        logged_out.status.success(),
        "{}",
        String::from_utf8_lossy(&logged_out.stderr)
    );
    assert!(!run(&["auth", "status"], None).status.success());
    assert!(!run(&["auth", "login", "--token-stdin"], Some("expired\n"))
        .status
        .success());
    let login = run(
        &[
            "auth",
            "login",
            "--username",
            "reviewer",
            "--password-stdin",
        ],
        Some("test & = ✓\n"),
    );
    assert!(
        login.status.success(),
        "{}",
        String::from_utf8_lossy(&login.stderr)
    );
    let stored = run(&["auth", "status"], None);
    assert!(
        stored.status.success() && String::from_utf8_lossy(&stored.stdout).contains("reviewer")
    );
    let token_login = run(&["auth", "login", "--token-stdin"], Some(support::TOKEN));
    assert!(token_login.status.success());
    assert!(run(&["auth", "logout"], None).status.success());
    assert!(!run(&["auth", "status"], None).status.success());
}
