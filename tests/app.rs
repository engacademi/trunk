//! The desktop app in a real window, used as a person uses it: things are found by their names, clicked and typed into,
//! and what they did is checked in the files and on the service. It leaves a picture of every screen.
//!
//! Needs Xvfb, which gives it a screen of its own:
//! cargo test --features desktop,development-api --test app -- --ignored
#![cfg(all(target_os = "linux", feature = "desktop", feature = "development-api"))]
mod support;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    time::{Duration, Instant},
};
use support::world::{Copy, World};

const CIRCUIT: &str = include_str!("../examples/compare/main/filter.easim.json");
const BOARD: &str = include_str!("../crates/files/tests/fixtures/rlc.kicad_pcb");
const FLANGE: &str = include_str!("../examples/compare/main/flange.obj");
const WIDER: &str = include_str!("../examples/compare/wide-bore/flange.obj");
const TRACE: &str = include_str!("../examples/compare/main/drive.vcd");

/// A screen that nobody looks at.
struct Screen(Child, String);

impl Screen {
    fn new() -> Self {
        let mut server = Command::new("Xvfb")
            .args([
                "-displayfd",
                "1",
                "-screen",
                "0",
                "1600x1200x24",
                "-nolisten",
                "tcp",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("this test needs Xvfb");
        let mut number = String::new();
        BufReader::new(server.stdout.take().unwrap())
            .read_line(&mut number)
            .unwrap();
        Self(server, format!(":{}", number.trim()))
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        self.0.kill().ok();
        self.0.wait().ok();
    }
}

struct Window {
    program: Child,
    orders: ChildStdin,
    answers: BufReader<ChildStdout>,
    pictures: PathBuf,
}

impl Window {
    fn open(world: &World, screen: &Screen, home: &Path, scale: &str) -> Self {
        let pictures = PathBuf::from(concat!(env!("CARGO_TARGET_TMPDIR"), "/pictures"));
        fs::create_dir_all(&pictures).unwrap();
        let tools = home.join("tools");
        fs::create_dir_all(&tools).unwrap();
        // Files that the app opens in other programs are only written down.
        let opener = tools.join("xdg-open");
        fs::write(&opener, "#!/bin/sh\necho \"$@\" >> \"$HOME/opened.txt\"\n").unwrap();
        fs::set_permissions(&opener, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let mut program = support::isolated(env!("CARGO_BIN_EXE_trunk-gui"))
            .env("HOME", home)
            .env("XDG_DATA_HOME", home.join("data"))
            .env("PATH", format!("{}:/usr/bin:/bin", tools.display()))
            .env("DISPLAY", &screen.1)
            .env_remove("WAYLAND_DISPLAY")
            .env("LIBGL_ALWAYS_SOFTWARE", "1")
            .env("WINIT_X11_SCALE_FACTOR", scale)
            .env("TRUNK_API_URL", &world.service.address)
            .env("TRUNK_CREDENTIAL_FILE", home.join("session.json"))
            .env(
                "TRUNK_LATEST_URL",
                format!("{}/latest.json", world.service.address),
            )
            .env("TRUNK_DRIVEN", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        Self {
            orders: program.stdin.take().unwrap(),
            answers: BufReader::new(program.stdout.take().unwrap()),
            program,
            pictures,
        }
    }
    #[track_caller]
    fn tell(&mut self, order: &str) {
        writeln!(self.orders, "{order}").unwrap();
        let mut answer = String::new();
        self.answers.read_line(&mut answer).unwrap();
        // One name on a line, because logs cut long lines off.
        let answer = answer.trim_end().replace(" | ", "\n  ");
        assert!(answer == "ok", "{order}\n{answer}");
    }
    #[track_caller]
    fn click(&mut self, name: &str) {
        self.tell(&format!("click {name}"));
    }
    #[track_caller]
    fn wait(&mut self, name: &str) {
        self.tell(&format!("wait {name}"));
    }
    /// Take a picture, and say how large the window is in it.
    #[track_caller]
    fn picture(&mut self, name: &str) -> (u32, u32) {
        let path = self.pictures.join(format!("{name}.png"));
        self.tell(&format!("picture {}", path.display()));
        assert!(path.metadata().unwrap().len() > 5_000, "{name} is empty");
        image::image_dimensions(path).unwrap()
    }
    /// Close it as a person does, and see that it ends well.
    fn close(self) {
        drop(self.orders);
        let mut program = self.program;
        let since = Instant::now();
        loop {
            if let Some(status) = program.try_wait().unwrap() {
                assert!(status.success(), "{status}");
                return;
            }
            assert!(
                since.elapsed() < Duration::from_secs(20),
                "it does not close"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// Something outside of the window that takes a moment.
#[track_caller]
fn soon(what: &str, done: impl Fn() -> bool) {
    let since = Instant::now();
    while !done() {
        assert!(since.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn value(copy: &Copy, file: &str, before: &str, after: &str) {
    let text = copy.read(file);
    let (old, new) = (
        format!("\"Value\" \"{before}\""),
        format!("\"Value\" \"{after}\""),
    );
    assert_eq!(text.matches(&old).count(), 1, "{before} in {file}");
    copy.write(file, text.replace(&old, &new));
}

#[test]
#[ignore = "Opens a window. Needs Xvfb."]
fn a_day_with_the_app() {
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    ada.write("filter.easim.json", CIRCUIT);
    ada.write("flange.obj", FLANGE);
    ada.write("driver.kicad_pcb", BOARD);
    ada.write("drive.vcd", TRACE);
    ada.write("notes.md", "Gate resistors\n\n22 ohm for now.\n");
    ada.ok(&["commit", "-m", "The motor driver"]);
    ada.ok(&["push"]);

    let (screen, home) = (Screen::new(), tempfile::tempdir().unwrap());
    let home = home.path();
    let mut app = Window::open(&world, &screen, home, "1");

    // Sign in with a code. The approval on the website is noticed here.
    app.wait("Sign in to Eng Academi");
    app.picture("sign-in");
    app.click("Sign in with your browser");
    app.wait("*WDJB-MJHT*");
    app.picture("sign-in-code");
    app.wait("Your projects");

    // A newer version is told of once a day, in one line that goes away.
    app.wait("Trunk 99.0.0 is here.");
    app.picture("newer-version");
    app.click("Not now");
    app.tell("gone Trunk 99.0.0 is here.");

    // Get the project with one click.
    app.wait("Copy here Motor driver");
    app.picture("projects");
    app.click("Copy here Motor driver");
    app.wait("Up to date");
    let mine = world.at(&home.join("Eng Academi/motor"));
    assert!(mine.read("filter.kicad_sch").contains("\"Value\" \"100\""));
    app.picture("home-up-to-date");

    // Ada and I change the same circuit in different places, and she pushes. Nothing needs a decision.
    value(&ada, "filter.kicad_sch", "1u", "4.7u");
    ada.write("flange.obj", WIDER);
    ada.write(
        "driver.kicad_pcb",
        BOARD.replacen("(at 4.795 ", "(at 2.255 ", 1),
    );
    ada.ok(&["commit", "-m", "Larger capacitor, wider bore"]);
    ada.ok(&["push"]);
    value(&mine, "filter.kicad_sch", "100", "47");
    // Nobody has to ask for it: the live stream tells.
    app.wait("Commit 1 file, pull 1 and push");
    app.picture("home-both-changed");

    // Every kind of file is compared.
    app.click("Compare filter.kicad_sch*");
    app.wait("C1 Capacitance. This computer: 1 µF. The cloud: 4.7 µF");
    app.picture("compare-circuit");
    app.click("Open in KiCad");
    let opened = || fs::read_to_string(home.join("opened.txt")).unwrap_or_default();
    soon("KiCad gets the file", || {
        opened().contains("Eng Academi/motor/filter.kicad_sch")
    });
    app.click("Compare driver.kicad_pcb");
    app.wait("*Position*");
    app.picture("compare-board");
    app.click("Compare flange.obj");
    app.wait("Bore Bore diameter. This computer: 26 mm. The cloud: 38 mm");
    app.picture("compare-3d");
    app.click("All changes");

    // Commit, pull, combine and push with one button.
    app.click("What did you change?");
    app.tell("type A smaller series resistor");
    app.click("Commit 1 file, pull 1 and push");
    app.wait("Committed 1 file. Pulled 1 commit and pushed 1.");
    app.picture("home-synced");
    app.click("Close this message");
    ada.ok(&["pull"]);
    let combined = ada.read("filter.kicad_sch");
    assert!(combined.contains("\"Value\" \"47\"") && combined.contains("\"Value\" \"4.7u\""));
    assert!(ada.ok(&["log"]).contains("A smaller series resistor"));

    // The same value on both sides needs a person.
    value(&ada, "filter.kicad_sch", "47", "33");
    ada.write("notes.md", "Gate resistors\n\n10 ohm for now.\n");
    ada.ok(&["commit", "-m", "33 ohm is enough"]);
    ada.ok(&["push"]);
    value(&mine, "filter.kicad_sch", "47", "68");
    app.wait("Choose what to keep");
    app.picture("conflict");
    app.click("Keep mine");
    app.click("Commit 1 file, pull 1 and push");
    app.wait("Committed 1 file. Pulled 1 commit and pushed 1.");
    assert!(
        mine.read("filter.kicad_sch").contains("\"Value\" \"68\"")
            && mine.read("notes.md").contains("10 ohm")
    );
    ada.ok(&["pull"]);
    assert!(ada.read("filter.kicad_sch").contains("\"Value\" \"68\""));

    // An edit that was a mistake goes away, after a question.
    let good = mine.read("notes.md");
    mine.write("notes.md", "oops\n");
    app.click("Compare notes.md*");
    app.click("More for this file");
    app.click("Discard my changes…");
    app.wait("Discard your changes in notes.md?");
    app.click("Discard");
    app.wait("Discarded your changes in 1 file.");
    assert_eq!(mine.read("notes.md"), good);
    app.click("All changes");

    // Without a network, work goes on.
    world.service.state().down = true;
    mine.write("notes.md", "Gate resistors\n\n15 ohm after the test.\n");
    app.wait("Offline. Your work is saved on this computer.");
    app.wait("Commit and push 1 file");
    app.picture("offline");
    app.click("Commit 1 file");
    app.wait("Push 1 commit");
    world.service.state().down = false;
    app.click("Try again");
    app.tell("gone Offline. Your work is saved on this computer.");
    app.click("Push 1 commit");
    app.wait("Pushed 1 commit.");
    ada.ok(&["pull"]);
    assert!(ada.read("notes.md").contains("15 ohm"));

    // History shows what each commit changed, and brings an older version of a file back.
    app.tell("key Ctrl+2");
    app.click("Larger capacitor, wider bore. Ada*");
    app.wait("Compare flange.obj*");
    app.picture("history");
    app.click("The motor driver. Ada*");
    app.click("Compare notes.md*");
    app.picture("history-first");
    app.click("Restore this version");
    app.wait("notes.md is as it was then. Commit it to keep it that way.");
    assert!(mine.read("notes.md").contains("22 ohm"));

    // A new branch takes along what is not committed. Later, going back asks what to do with it.
    app.tell("key Ctrl+3");
    app.click("New branch");
    app.click("Name of the branch");
    app.tell("type quieter gates");
    app.click("Create");
    app.wait("You are on quieter-gates now. Your next commits go there.");
    assert!(mine.read("notes.md").contains("22 ohm"));
    app.tell("key Ctrl+1");
    app.click("Commit 1 file");
    app.wait("Push 1 commit");
    mine.write("parts.txt", "22 ohm, 0603\n");
    app.tell("key Ctrl+3");
    app.picture("branches");
    app.click("Switch");
    app.wait("Commit 1 file first?");
    app.picture("question");
    app.click("Commit and switch");
    app.wait("You are on main now.");
    assert!(mine.read("notes.md").contains("15 ohm") && !mine.1.join("parts.txt").exists());

    // Merging a branch that changed the same line asks what to keep, with the names of both.
    app.tell("key Ctrl+1");
    mine.write("notes.md", "Gate resistors\n\n12 ohm for the new motor.\n");
    app.click("Commit 1 file");
    app.wait("Push 1 commit");
    app.tell("key Ctrl+3");
    app.click("More for quieter-gates");
    app.click("Merge it into main");
    app.wait("main and quieter-gates both changed notes.md*");
    app.picture("merge");
    app.click("Use quieter-gates's");
    app.click("Finish and push");
    app.wait("Up to date");
    assert!(mine.read("notes.md").contains("22 ohm"));

    // Circuits become netlists on this computer, at once.
    app.click("File types on this computer");
    app.wait("Circuits: KiCad schematic");
    app.picture("file-types");
    app.click("Circuits: KiCad schematic");
    app.click("SPICE netlist");
    app.wait("Circuits: SPICE netlist");
    let is_here = |file: &str| mine.1.join(file).exists();
    soon("the netlist takes the place of the schematic", || {
        is_here("filter.cir") && !is_here("filter.kicad_sch")
    });
    assert!(mine.read("filter.cir").contains("68"));
    app.tell("key Escape");

    app.tell("type ?");
    app.tell("size 720 520");
    app.wait("Keyboard");
    app.picture("keys-small");
    app.tell("key Escape");
    assert_eq!(app.picture("home-small"), (720, 520));
    app.close();

    // It opens where it was left, also without a network, and in the size that it had. This screen has twice the dots.
    world.service.state().down = true;
    let mut app = Window::open(&world, &screen, home, "2");
    app.wait("File types on this computer");
    app.wait("Offline. Your work is saved on this computer.");
    assert_eq!(app.picture("opened-again-offline"), (1440, 1040));
    app.tell("key Ctrl+P");
    app.wait("The cloud cannot be reached");
    app.picture("projects-offline");
    app.close();
}
