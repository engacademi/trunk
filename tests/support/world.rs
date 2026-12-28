//! Copies of one project that share through the service in this process.
use super::service::Service;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

pub struct World {
    pub service: Service,
    pub folder: tempfile::TempDir,
}

pub struct Copy<'w>(pub &'w World, pub PathBuf);

impl World {
    /// A project with one revision by Ada, and Ada's copy of it.
    pub fn new() -> (Self, PathBuf) {
        let world = Self {
            service: Service::start(),
            folder: tempfile::tempdir().unwrap(),
        };
        let path = world.folder.path().join("ada");
        fs::create_dir(&path).unwrap();
        let ada = Copy(&world, path.clone());
        ada.ok(&["init"]);
        ada.ok(&["identity", "Ada", "ada@example.org"]);
        ada.write(
            "amp.cir",
            "R1 in out 1k\nR2 out 0 1k\nC1 out 0 1u\nV1 in 0 1\n.end\n",
        );
        ada.write("README.md", "Amplifier\n");
        ada.ok(&["commit", "-m", "Baseline"]);
        ada.ok(&["link", "motor"]);
        ada.ok(&["push"]);
        (world, path)
    }
    pub fn at(&self, path: &Path) -> Copy<'_> {
        Copy(self, path.to_owned())
    }
    pub fn trunk(&self, cwd: &Path) -> Command {
        let mut command = super::isolated(env!("CARGO_BIN_EXE_trunk"));
        command
            .current_dir(cwd)
            .env("TRUNK_TOKEN", super::TOKEN)
            .env("TRUNK_API_URL", &self.service.address)
            .env("TRUNK_WAIT", "20");
        command
    }
    pub fn clone(&self, name: &str) -> Copy<'_> {
        let out = self
            .trunk(self.folder.path())
            .args(["clone", "motor", name])
            .output()
            .unwrap();
        good(&["clone"], out);
        let copy = self.at(&self.folder.path().join(name));
        copy.ok(&["identity", name, "copy@example.org"]);
        copy
    }
}

impl Copy<'_> {
    pub fn write(&self, name: &str, data: impl AsRef<[u8]>) {
        fs::create_dir_all(self.1.join(name).parent().unwrap()).unwrap();
        fs::write(self.1.join(name), data).unwrap();
    }
    pub fn read(&self, name: &str) -> String {
        fs::read_to_string(self.1.join(name)).unwrap_or_else(|e| e.to_string())
    }
    pub fn run(&self, args: &[&str]) -> Output {
        self.0.trunk(&self.1).args(args).output().unwrap()
    }
    pub fn ok(&self, args: &[&str]) -> String {
        good(args, self.run(args))
    }
    pub fn json(&self, args: &[&str]) -> Value {
        serde_json::from_str(&self.ok(&[args, &["--json"]].concat())).unwrap()
    }
    pub fn bad(&self, args: &[&str], code: i32) -> String {
        let out = self.run(args);
        let words = String::from_utf8(out.stderr).unwrap();
        assert_eq!(out.status.code(), Some(code), "{args:?}: {words}");
        words
    }
    pub fn git(&self, args: &[&str]) -> String {
        good(args, super::git(&self.1, args))
    }
    pub fn save(&self, name: &str, data: &str, message: &str) {
        self.write(name, data);
        self.ok(&["commit", "-m", message]);
    }
}

pub fn good(args: &[&str], out: Output) -> String {
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}
