//! A disk that is full, and one that cannot be written. Both need a small file system of their own, which only an
//! administrator can make. Without that right, these tests say so and check nothing.
#![cfg(all(target_os = "linux", feature = "development-api"))]
mod support;
use std::{fs, path::Path, process::Command};
use support::world::World;

struct Disk(tempfile::TempDir);

impl Disk {
    fn new(size: &str) -> Option<Self> {
        let folder = tempfile::tempdir().unwrap();
        let made = Command::new("mount")
            .args(["-t", "tmpfs", "-o", &format!("size={size}"), "tmpfs"])
            .arg(folder.path())
            .output();
        if made.is_ok_and(|out| out.status.success()) {
            return Some(Self(folder));
        }
        eprintln!("not checked: mounting a small disk needs an administrator");
        None
    }
    fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for Disk {
    fn drop(&mut self) {
        Command::new("umount")
            .arg("-l")
            .arg(self.0.path())
            .status()
            .ok();
    }
}

fn noise(size: usize, seed: u64) -> Vec<u8> {
    let mut state = seed | 1;
    let next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state.to_le_bytes()
    };
    std::iter::repeat_with(next)
        .take(size / 8)
        .flatten()
        .collect()
}

#[test]
fn a_full_disk_loses_nothing_and_work_goes_on_once_there_is_room() {
    let Some(disk) = Disk::new("8m") else { return };
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let place = disk.path().join("bo");
    let out = world
        .trunk(disk.path())
        .args(["clone", "motor", "bo"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let bo = world.at(&place);
    bo.ok(&["identity", "Bo", "bo@example.org"]);
    ada.write("sweep.raw", noise(3 << 20, 5));
    ada.save("README.md", "New words\n", "A sweep");
    ada.ok(&["push"]);

    // There is room for neither the pack nor the files.
    let filler = disk.path().join("filler");
    fs::write(&filler, noise(7 << 20, 9)).ok();
    let before = bo.git(&["rev-parse", "HEAD"]);
    let words = bo.bad(&["pull"], 1);
    assert_eq!(
        words,
        "trunk: This disk is full. Free some space and try again.\n"
    );
    assert_eq!(
        (
            bo.git(&["rev-parse", "HEAD"]),
            bo.read("README.md").as_str()
        ),
        (before.clone(), "Amplifier\n")
    );
    fs::write(place.join("own.csv"), "1,2\n").ok();
    let words = bo.bad(&["commit", "-m", "No room"], 1);
    assert!(words.contains("This disk is full"), "{words}");

    // Now the pack fits, and the files do not.
    fs::write(&filler, noise(3 << 20, 9)).unwrap();
    let words = bo.bad(&["pull"], 1);
    assert!(words.contains("This disk is full"), "{words}");
    assert_eq!(
        (
            bo.git(&["rev-parse", "HEAD"]),
            bo.read("README.md").as_str()
        ),
        (before, "Amplifier\n")
    );

    fs::remove_file(&filler).unwrap();
    fs::write(place.join("own.csv"), "1,2\n").unwrap();
    bo.ok(&["pull"]);
    bo.ok(&["commit", "-m", "Room again"]);
    assert_eq!(bo.read("README.md"), "New words\n");
    assert_eq!(fs::read(place.join("sweep.raw")).unwrap().len(), 3 << 20);
    bo.git(&["fsck", "--full", "--strict"]);
    assert_eq!(bo.git(&["status", "--porcelain"]), "");
}

#[test]
fn a_large_file_that_does_not_fit_changes_nothing() {
    let Some(disk) = Disk::new("64m") else { return };
    let (world, ada) = World::new();
    let ada = world.at(&ada);
    let out = world
        .trunk(disk.path())
        .args(["clone", "motor", "bo"])
        .output()
        .unwrap();
    support::world::good(&["clone"], out);
    let bo = world.at(&disk.path().join("bo"));
    bo.ok(&["identity", "Bo", "bo@example.org"]);
    let same = |name: &str, contents: &[u8]| fs::read(bo.1.join(name)).unwrap() == contents;
    let own = noise(12 << 20, 7);
    fs::write(bo.1.join("own.bin"), &own).unwrap();
    let filler = disk.path().join("filler");
    fs::write(&filler, noise(42 << 20, 9)).unwrap();

    // The file is there, and its pieces do not fit beside it.
    let before = bo.git(&["rev-parse", "HEAD"]);
    let words = bo.bad(&["commit", "-m", "No room"], 1);
    assert!(words.contains("This disk is full"), "{words}");
    assert_eq!(bo.git(&["rev-parse", "HEAD"]), before);
    assert!(same("own.bin", &own) && bo.ok(&["status"]).contains("?? own.bin"));
    fs::write(&filler, noise(20 << 20, 9)).unwrap();
    bo.ok(&["commit", "-m", "Room again"]);
    bo.ok(&["push"]);

    // Too large for this disk, and that is known before anything is brought.
    let scan = noise(36 << 20, 5);
    ada.ok(&["pull"]);
    ada.write("scan.e57", &scan);
    ada.save("README.md", "New words\n", "A scan");
    ada.ok(&["push"]);
    world.service.requests("");
    let before = bo.git(&["rev-parse", "HEAD"]);
    let words = bo.bad(&["pull"], 1);
    assert!(
        words.contains("The large files need 37.7 MB, and this disk has "),
        "{words}"
    );
    assert!(world.service.requests("GET /box/") <= 1, "only the plan");
    assert_eq!(
        (
            bo.git(&["rev-parse", "HEAD"]),
            bo.read("README.md").as_str()
        ),
        (before, "Amplifier\n")
    );

    // It fits once the boxes go that are only kept to save time.
    fs::write(&filler, noise(10 << 20, 9)).unwrap();
    let kept = || {
        fs::read_dir(bo.1.join(".git/trunk/large/sent"))
            .unwrap()
            .count()
    };
    assert!(kept() > 0);
    bo.ok(&["pull"]);
    assert_eq!(kept(), 0);
    assert!(same("scan.e57", &scan) && same("own.bin", &own));
    assert_eq!(bo.git(&["status", "--porcelain"]), "");
}

#[test]
fn a_disk_that_cannot_be_written_can_still_be_read() {
    let Some(disk) = Disk::new("8m") else { return };
    let (world, _) = World::new();
    let out = world
        .trunk(disk.path())
        .args(["clone", "motor", "bo"])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let bo = world.at(&disk.path().join("bo"));
    bo.write("amp.cir", "R1 in out 9k\n");
    bo.write(
        "board.eapcb.json",
        "{\"format\":\"engacademi.pcb.project.v1\"}",
    );
    assert!(Command::new("mount")
        .args(["-o", "remount,ro"])
        .arg(disk.path())
        .status()
        .unwrap()
        .success());
    assert!(bo.ok(&["status"]).contains(" M amp.cir"));
    for args in [
        &["log"][..],
        &["branch"],
        &["diff"],
        &["show", "HEAD"],
        &["compare", "main", "trunk/main"],
    ] {
        bo.ok(args);
    }
    for args in [
        &["commit", "-m", "No"][..],
        &["branch", "new"],
        &["add", "amp.cir"],
        &["pull"],
    ] {
        let words = bo.bad(args, 1);
        assert_eq!(words, "trunk: This folder is on a read-only disk. Copy the project somewhere you can write.\n", "{args:?}");
    }
}
