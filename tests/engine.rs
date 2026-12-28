//! 3D models and the converter they need: fetched once, refused, unwanted, or brought by another copy.
#![cfg(all(unix, feature = "development-api"))]
mod support;
use serde_json::json;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::TcpListener,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::Output,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};
use support::world::{good, World};

const BRACKET: &str = include_str!("../crates/files/tests/fixtures/bracket.sc");
const STEP: &str = include_str!("../crates/files/tests/fixtures/bracket.step");
/// Stands in for the converter's program.
const PROGRAM: &str = include_str!("../crates/files/tests/fixtures/engine.sh");
const STAYS: &str =
    "3D models stay SolidCraft files for now. trunk formats engine gets the converter later.";

/// Bo's computer: its own home folder, and the place where it finds the converter.
struct Computer<'w> {
    world: &'w World,
    home: tempfile::TempDir,
    release: String,
}

impl<'w> Computer<'w> {
    fn new(world: &'w World, release: &str) -> Self {
        Self {
            world,
            home: tempfile::tempdir().unwrap(),
            release: release.to_owned(),
        }
    }
    fn at(&self, name: &str) -> PathBuf {
        self.home.path().join(name)
    }
    fn run(&self, folder: &Path, args: &[&str]) -> Output {
        let mut command = self.world.trunk(folder);
        command.env("HOME", self.home.path());
        if !self.release.is_empty() {
            command.env("TRUNK_ENGINE_URL", &self.release);
        }
        command.args(args).output().unwrap()
    }
    /// What the command said beside its answer.
    fn said(&self, folder: &Path, args: &[&str]) -> String {
        let out = self.run(folder, args);
        let words = String::from_utf8(out.stderr.clone()).unwrap();
        good(args, out);
        words
    }
    /// A copy of the project, and what was said while it was made.
    fn clone(&self) -> (PathBuf, String) {
        let said = self.said(self.home.path(), &["clone", "motor", "copy"]);
        let copy = self.at("copy");
        self.said(&copy, &["identity", "Bo", "bo@example.org"]);
        self.said(&copy, &["branch", "idea", "trunk/idea"]);
        (copy, said)
    }
    /// Another copy on this computer fetched the converter.
    fn has_converter(&self) -> PathBuf {
        let folder = self.at(".cache/Eng Academi/Trunk/solidcraft-0.42.0");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("made.step"), STEP).unwrap();
        let program = folder.join("solidcraft-cli");
        fs::write(&program, PROGRAM).unwrap();
        fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
        folder
    }
}

/// A project with a 3D model, and a second branch.
fn model() -> World {
    let (world, path) = World::new();
    let ada = world.at(&path);
    ada.ok(&["branch", "idea"]);
    let design =
        json!({"format": "engacademi.design/1", "model": {"name": "part.sc", "text": BRACKET}});
    ada.write("Parts/bracket.eadesign.json", design.to_string());
    ada.ok(&["commit", "-m", "Bracket"]);
    ada.ok(&["push"]);
    ada.ok(&["push", "idea"]);
    world
}

/// Sends whoever asks to another address, which has nothing. Counts the questions.
fn nothing_there() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let (asked, count) = (Arc::new(AtomicUsize::new(0)), Arc::default());
    let seen: Arc<AtomicUsize> = Arc::clone(&count);
    drop(asked);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
            let first = lines.next().unwrap().unwrap();
            let headers: Vec<String> = lines
                .map_while(Result::ok)
                .take_while(|l| !l.is_empty())
                .collect();
            assert!(
                !headers
                    .iter()
                    .any(|h| h.to_lowercase().starts_with("authorization")),
                "nobody else may see the session"
            );
            let answer = if first.starts_with("GET /release ") {
                seen.fetch_add(1, Ordering::Relaxed);
                "302 Found\r\nLocation: /really"
            } else {
                "404 Not Found"
            };
            write!(
                stream,
                "HTTP/1.1 {answer}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .ok();
        }
    });
    (format!("{address}/release"), count)
}

#[test]
fn without_its_converter_a_model_is_a_solidcraft_file_and_nobody_is_nagged() {
    let world = model();
    let (release, asked) = nothing_there();
    let bo = Computer::new(&world, &release);
    let (copy, said) = bo.clone();
    assert_eq!(
        fs::read_to_string(copy.join("Parts/bracket.sc")).unwrap(),
        BRACKET
    );
    assert!(said.contains("Getting the 3D converter, "), "{said}");
    assert!(
        said.ends_with(&format!(
            "The 3D converter could not be downloaded (HTTP 404). {STAYS}\n"
        )),
        "{said}"
    );
    // The next commands do not begin again by themselves, and trunk formats says how.
    for args in [&["pull"][..], &["switch", "idea"], &["switch", "main"]] {
        assert_eq!(bo.said(&copy, args), "");
    }
    assert_eq!(asked.load(Ordering::Relaxed), 1);
    let types = good(&["formats"], bo.run(&copy, &["formats"]));
    assert!(types.contains("One 3D model is a SolidCraft file here until the 3D converter is on this computer. trunk formats engine gets it ("), "{types}");
    let out = bo.run(&copy, &["formats", "engine"]);
    assert_eq!(
        (out.status.code(), asked.load(Ordering::Relaxed)),
        (Some(1), 2)
    );

    let away = Computer::new(&world, "http://127.0.0.1:9/release");
    let (_, said) = away.clone();
    assert!(said.ends_with(&format!("127.0.0.1 cannot be reached. Check your connection. Your work is saved on this computer. {STAYS}\n")), "{said}");
}

/// Trunk's own small archive comes first where there is one, and then the official release.
#[test]
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn when_one_place_does_not_have_it_the_next_one_is_asked() {
    let world = model();
    let (first, second) = (nothing_there(), nothing_there());
    let bo = Computer::new(&world, &format!("{} {}", first.0, second.0));
    let (_, said) = bo.clone();
    assert_eq!(
        said.matches("Getting the 3D converter, ").count(),
        2,
        "{said}"
    );
    let asked = [&first, &second].map(|place| place.1.load(Ordering::Relaxed));
    assert_eq!(asked, [1, 1]);
    assert!(
        said.contains("could not be downloaded (HTTP 404)")
            && said.ends_with(&format!("{STAYS}\n")),
        "{said}"
    );
}

#[test]
fn a_computer_can_do_without_the_converter() {
    let world = model();
    let (release, asked) = nothing_there();
    let bo = Computer::new(&world, &release);
    fs::write(
        bo.at(".gitconfig"),
        "[user]\n\tname = Bo\n[trunk]\n\tengine = never\n",
    )
    .unwrap();
    let (copy, said) = bo.clone();
    assert!(!said.contains("3D"), "{said}");
    let types = good(&["formats"], bo.run(&copy, &["formats"]));
    assert!(!types.contains("formats engine"), "{types}");
    assert_eq!(asked.load(Ordering::Relaxed), 0);

    bo.said(&copy, &["formats", "engine", "auto"]);
    assert_eq!(
        fs::read_to_string(bo.at(".gitconfig")).unwrap().trim_end(),
        "[user]\n\tname = Bo\n[trunk]"
    );
    assert!(bo.said(&copy, &["pull"]).contains(STAYS));
    bo.said(&copy, &["formats", "engine", "never"]);
    assert!(fs::read_to_string(bo.at(".gitconfig"))
        .unwrap()
        .contains("engine = never"));
}

#[test]
fn models_that_waited_are_written_once_the_converter_is_here() {
    let world = model();
    let bo = Computer::new(&world, "http://127.0.0.1:9/release");
    let (copy, _) = bo.clone();
    let (sc, step) = (
        copy.join("Parts/bracket.sc"),
        copy.join("Parts/bracket.step"),
    );
    let clean = || {
        let status = good(&["status"], bo.run(&copy, &["status", "--json"]));
        assert!(status.contains("\"files\":[]"), "{status}");
        assert_eq!(good(&[], support::git(&copy, &["status", "--short"])), "");
    };
    // Somebody works in it while it waits. That edit is not taken away, and it is in the design afterwards.
    let edited = BRACKET.replacen("\"units\"", "\"note\":\"mine\",\"units\"", 1);
    assert_ne!(edited, BRACKET);
    fs::write(&sc, &edited).unwrap();
    let engine = bo.has_converter();
    bo.said(&copy, &["formats", "engine"]);
    assert_eq!(fs::read_to_string(&sc).unwrap(), edited);
    bo.said(&copy, &["commit", "-m", "A note"]);
    assert_eq!(
        (fs::read_to_string(&step).unwrap().as_str(), sc.exists()),
        (STEP, false)
    );
    clean();

    // The converter leaves this computer, and a changed STEP file needs it.
    fs::remove_file(engine.join("solidcraft-cli")).unwrap();
    clean();
    fs::write(
        &step,
        STEP.replacen("DATA;", "DATA;\n#99999=CARTESIAN_POINT('',(1.,2.,3.));", 1),
    )
    .unwrap();
    let out = bo.run(&copy, &["commit", "-m", "Other shape"]);
    let words = String::from_utf8(out.stderr).unwrap();
    assert_eq!(out.status.code(), Some(4), "{words}");
    assert!(words.contains("which is not on this computer yet. Nothing was saved. Get it with trunk formats engine, then try again."), "{words}");
    fs::write(&step, STEP).unwrap();

    // Without it a model that arrives is a SolidCraft file. With it again, the next command that moves files converts.
    bo.said(&copy, &["switch", "idea"]);
    bo.said(&copy, &["switch", "main"]);
    assert_eq!(
        (step.exists(), fs::read_to_string(&sc).unwrap()),
        (false, edited)
    );
    bo.has_converter();
    let said = bo.said(&copy, &["pull"]);
    assert_eq!(said, "Converted: Parts/bracket.step.\n");
    assert!(step.exists() && !sc.exists());
    clean();
}

/// Run it with `cargo test --features development-api --test engine -- --ignored`.
#[test]
#[ignore = "Downloads the real converter, 52 MB, or 172 MB from its official release."]
fn the_real_converter_is_fetched_once() {
    let world = model();
    let bo = Computer::new(&world, "");
    let (copy, said) = bo.clone();
    assert!(said.ends_with("Converted: Parts/bracket.step.\n"), "{said}");
    let step = fs::read_to_string(copy.join("Parts/bracket.step")).unwrap();
    assert!(step.starts_with("ISO-10303-21;"));
    let other = bo.at("other");
    let said = bo.said(bo.home.path(), &["clone", "motor", "other"]);
    assert!(!said.contains("Getting"), "{said}");
    assert_eq!(
        fs::read_to_string(other.join("Parts/bracket.step")).unwrap(),
        step
    );
}
