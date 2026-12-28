//! Signing in, staying signed in, and signing out.
mod support;

#[test]
fn only_the_eng_academi_service_is_trusted_and_local_work_does_not_ask() {
    let project = tempfile::tempdir().unwrap();
    let run = |args: &[&str]| {
        let mut command = support::isolated(env!("CARGO_BIN_EXE_trunk"));
        command
            .current_dir(project.path())
            .env("TRUNK_API_URL", "https://untrusted.example.invalid")
            .env("TRUNK_TOKEN", "fixture");
        command.args(args).output().unwrap()
    };
    for args in [
        &["--help"][..],
        &["--version"],
        &["auth", "--help"],
        &["init"],
        &["status"],
    ] {
        assert!(run(args).status.success(), "{args:?}");
    }
    let refused = run(&["project", "list"]);
    assert_eq!(refused.status.code(), Some(2));
    assert!(
        String::from_utf8_lossy(&refused.stderr).contains("only talks to the Eng Academi service")
    );
}

#[cfg(not(feature = "development-api"))]
#[test]
fn shipping_binary_refuses_local_account_services() {
    let output = support::isolated(env!("CARGO_BIN_EXE_trunk"))
        .env("TRUNK_API_URL", "http://127.0.0.1:8901")
        .env("TRUNK_TOKEN", "fixture")
        .args(["project", "list"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("only talks to the Eng Academi service")
    );
}

#[cfg(feature = "development-api")]
mod with_a_service {
    use super::*;
    use serde_json::{json, Value};
    use std::{
        fs,
        io::Write,
        process::{Command, Stdio},
    };
    use support::service::{Fault, Service};

    struct Person {
        service: Service,
        home: tempfile::TempDir,
    }

    impl Person {
        fn new() -> Self {
            Self {
                service: Service::start(),
                home: tempfile::tempdir().unwrap(),
            }
        }
        /// The session in a file of its own, so that no test touches a real credential store.
        fn trunk(&self) -> Command {
            let mut command = support::isolated(env!("CARGO_BIN_EXE_trunk"));
            command
                .current_dir(self.home.path())
                .env("TRUNK_API_URL", &self.service.address)
                .env(
                    "TRUNK_CREDENTIAL_FILE",
                    self.home.path().join("session.json"),
                )
                .env("XDG_DATA_HOME", self.home.path().join("data"))
                .env("TRUNK_WAIT", "2")
                .env("BROWSER", "true");
            command
        }
        fn run(&self, args: &[&str], input: &str) -> (i32, String, String) {
            let mut child = self
                .trunk()
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .spawn()
                .unwrap();
            child.stdin.take().unwrap().write_all(input.as_bytes()).ok();
            let out = child.wait_with_output().unwrap();
            (
                out.status.code().unwrap(),
                String::from_utf8(out.stdout).unwrap(),
                String::from_utf8(out.stderr).unwrap(),
            )
        }
        fn saved(&self) -> Value {
            serde_json::from_slice(&fs::read(self.home.path().join("session.json")).unwrap())
                .unwrap()
        }
        fn age(&self) {
            let mut saved = self.saved();
            saved["expires_at"] = 1.into();
            fs::write(self.home.path().join("session.json"), saved.to_string()).unwrap();
        }
        fn password(&self) {
            let (code, out, err) = self.run(
                &[
                    "auth",
                    "login",
                    "--username",
                    "reviewer",
                    "--password-stdin",
                ],
                "test & = ✓\n",
            );
            assert_eq!(
                (code, out.as_str()),
                (0, "Signed in as reviewer.\n"),
                "{err}"
            );
        }
    }

    #[test]
    fn a_code_approved_in_the_browser_signs_in() {
        let ada = Person::new();
        assert_eq!(ada.run(&["auth", "status"], "").0, 3);
        let (code, out, err) = ada.run(&["auth", "login"], "");
        assert_eq!(
            (code, out.as_str()),
            (0, "Signed in as reviewer.\n"),
            "{err}"
        );
        assert!(
            err.contains("WDJB-MJHT") && err.contains("https://www.engacademi.org/device"),
            "{err}"
        );
        assert!(
            ada.service.requests("auth/device/token") >= 2,
            "it asked again until somebody approved"
        );
        assert!(!out.contains("access-") && !err.contains("access-") && !err.contains("refresh-"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(ada.home.path().join("session.json"))
                    .unwrap()
                    .permissions()
                    .mode()
                    & 0o777,
                0o600
            );
        }
    }

    #[test]
    fn password_and_token_sign_in_and_sign_out() {
        let ada = Person::new();
        let (code, _, err) = ada.run(
            &[
                "auth",
                "login",
                "--username",
                "reviewer",
                "--password-stdin",
            ],
            "wrong\n",
        );
        assert_eq!(code, 3);
        assert!(
            err.contains("If you use Google to sign in, run trunk auth login without a username"),
            "{err}"
        );
        ada.password();
        assert_eq!(
            ada.run(&["auth", "status"], "").1,
            "Signed in as reviewer.\n"
        );
        assert_eq!(ada.run(&["auth", "logout"], "").0, 0);
        assert!(
            ada.service.state().refresh.is_empty(),
            "the server ended the session too"
        );
        assert_eq!(ada.run(&["auth", "status"], "").0, 3);
        assert_eq!(
            ada.run(&["auth", "login", "--token-stdin"], "expired\n").0,
            3
        );
        assert_eq!(
            ada.run(&["auth", "login", "--token-stdin"], support::TOKEN)
                .0,
            0
        );
        assert!(ada
            .run(&["auth", "status"], "")
            .1
            .contains("cannot renew itself"));
    }

    #[test]
    fn a_session_renews_itself_and_survives_a_lost_network() {
        let ada = Person::new();
        ada.password();
        ada.service.state().access.clear();
        assert_eq!(
            ada.run(&["auth", "status"], "").0,
            0,
            "a refused token is renewed once"
        );
        assert_eq!(ada.saved()["refresh"], "refresh-2");
        ada.age();
        ada.service.requests("");
        assert_eq!(ada.run(&["auth", "status"], "").0, 0);
        assert_eq!(
            ada.service.requests("auth/device/refresh"),
            1,
            "renewed before it was refused"
        );
        // No network: still signed in, says so, and nothing is forgotten.
        ada.age();
        let before = ada.saved();
        let out = ada
            .trunk()
            .env("TRUNK_API_URL", "http://127.0.0.1:9")
            .args(["auth", "status"])
            .output()
            .unwrap();
        let said = String::from_utf8(out.stdout).unwrap();
        assert!(
            out.status.success()
                && said.contains("Signed in as reviewer.")
                && said.contains("cannot be reached right now"),
            "{said}"
        );
        assert_eq!(ada.saved(), before);
        assert_eq!(ada.run(&["auth", "status"], "").0, 0);
    }

    #[test]
    fn a_renewal_whose_answer_was_lost_is_repeated_and_not_taken_for_a_copy() {
        let ada = Person::new();
        ada.password();
        ada.age();
        ada.service.requests("");
        for _ in 0..3 {
            ada.service.fault("auth/device/refresh", Fault::LoseAnswer);
        }
        let (code, _, err) = ada.run(&["auth", "status"], "");
        assert_eq!(
            (code, ada.service.requests("auth/device/refresh")),
            (0, 4),
            "{err}"
        );
        assert_eq!(ada.saved()["refresh"], "refresh-2");
        ada.service.state().later = true;
        ada.age();
        assert_eq!(
            ada.run(&["auth", "status"], "").0,
            0,
            "the new token is in use, so nobody looks like a thief"
        );
    }

    #[test]
    fn many_commands_at_once_spend_one_refresh_token() {
        let ada = Person::new();
        ada.password();
        ada.age();
        ada.service.state().access.clear();
        ada.service.requests("");
        let running: Vec<_> = (0..8)
            .map(|_| {
                ada.trunk()
                    .args(["auth", "status"])
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()
                    .unwrap()
            })
            .collect();
        for child in running {
            let out = child.wait_with_output().unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
        assert_eq!(ada.service.requests("auth/device/refresh"), 1);
    }

    #[test]
    fn a_revoked_device_is_told_to_sign_in_and_keeps_its_work() {
        let ada = Person::new();
        ada.password();
        {
            let mut state = ada.service.state();
            state.access.clear();
            state.refresh.clear();
        }
        let (code, _, err) = ada.run(&["project", "list"], "");
        assert_eq!(code, 3);
        assert!(
            err.contains(
                "Sign in again with trunk auth login. Your work on this computer is safe."
            ),
            "{err}"
        );
        let folder = ada.home.path().join("work");
        fs::create_dir(&folder).unwrap();
        for args in [&["init"][..], &["identity", "Ada", "a@b.c"], &["status"]] {
            assert!(ada
                .trunk()
                .current_dir(&folder)
                .args(args)
                .status()
                .unwrap()
                .success());
        }
    }

    #[test]
    fn the_doctor_names_what_is_wrong_and_what_to_do() {
        let ada = Person::new();
        let said = |out: Value, about: &str| {
            let check = out["checks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|c| c["about"] == about)
                .unwrap_or_else(|| panic!("{about}: {out}"))
                .clone();
            (
                check["state"].as_str().unwrap().to_owned(),
                check["words"].as_str().unwrap().to_owned(),
            )
        };
        let doctor = |folder: &std::path::Path| -> Value {
            let out = ada
                .trunk()
                .current_dir(folder)
                .args(["doctor", "--json"])
                .output()
                .unwrap();
            serde_json::from_slice(&out.stdout).unwrap()
        };
        let out = doctor(ada.home.path());
        assert_eq!(
            (
                said(out.clone(), "account").0.as_str(),
                said(out.clone(), "network").0.as_str(),
                out["problems"].as_u64()
            ),
            ("note", "good", Some(0)),
            "{out}"
        );
        ada.password();
        // The service lives two days in the future, so this clock is behind.
        let there = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs()
            + 2 * 86_400;
        let days = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
        let date = support::isolated("date")
            .env("TZ", "UTC")
            .args(["-d", &format!("@{there}"), "+%d %b %Y %H:%M:%S GMT"])
            .output();
        if let Some(date) = date.ok().filter(|out| out.status.success()) {
            let day = days[(there / 86_400 % 7) as usize];
            ada.service.state().date = Some(format!(
                "{day}, {}",
                String::from_utf8(date.stdout).unwrap().trim()
            ));
            let (state, words) = said(doctor(ada.home.path()), "clock");
            assert!(
                state == "problem"
                    && (words.contains("2 days behind") || words.contains("1 day behind")),
                "{words}"
            );
        }
        let folder = ada.home.path().join("work");
        fs::create_dir(&folder).unwrap();
        assert!(ada
            .trunk()
            .current_dir(&folder)
            .args(["init"])
            .status()
            .unwrap()
            .success());
        // Whoever is signed in is named on the revisions. Without an account and a name, nobody is.
        let checks = doctor(&folder)["checks"].clone();
        assert!(
            checks
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c["about"] != "identity"),
            "{checks}"
        );
        let nobody = ada
            .trunk()
            .env("TRUNK_TOKEN", support::TOKEN)
            .current_dir(&folder)
            .args(["doctor", "--json"])
            .output()
            .unwrap();
        let nobody = serde_json::from_slice(&nobody.stdout).unwrap();
        assert_eq!(said(nobody, "identity").0, "problem");
        assert!(ada
            .trunk()
            .current_dir(&folder)
            .args(["link", "motor"])
            .status()
            .unwrap()
            .success());
        assert!(said(doctor(&folder), "project")
            .1
            .contains("connected to motor"));
        ada.service.state().not_found = true;
        let (state, words) = said(doctor(&folder), "project");
        assert!(
            state == "problem" && words.contains("your account cannot see it any more"),
            "{words}"
        );
        let out = ada
            .trunk()
            .env("TRUNK_API_URL", "http://127.0.0.1:9")
            .args(["doctor"])
            .output()
            .unwrap();
        assert_eq!(
            out.status.code(),
            Some(1),
            "a script sees that something is wrong"
        );
        assert!(String::from_utf8(out.stdout)
            .unwrap()
            .contains("!!   Eng Academi cannot be reached."));
    }

    #[test]
    fn a_token_for_automation_is_never_stored() {
        let ada = Person::new();
        let out = ada
            .trunk()
            .env("TRUNK_TOKEN", support::TOKEN)
            .args(["auth", "status", "--json"])
            .output()
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&out.stdout).unwrap()["online"],
            json!(true)
        );
        assert!(!ada.home.path().join("session.json").exists());
        let refused = ada
            .trunk()
            .env("TRUNK_TOKEN", "expired")
            .args(["auth", "status", "--json"])
            .output()
            .unwrap();
        assert_eq!(refused.status.code(), Some(3));
        assert_eq!(
            serde_json::from_slice::<Value>(&refused.stdout).unwrap()["error"]["kind"],
            "sign_in"
        );
    }
}
