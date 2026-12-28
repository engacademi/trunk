//! The 3D engine: SolidCraft 0.42.0, the version the website uses, as a program of its own.
//!
//! It is large, so it is fetched once, when a design needs it. Nothing of it runs before the SHA-256 of the download is
//! the one that is written here. It works in an empty folder of its own, with nothing but the design it is given, and it
//! is stopped when it takes too long.
use crate::{patience::PATIENCE, zip};
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, File},
    io::{self, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU32, Ordering},
    thread,
    time::{Duration, Instant},
};

const OFFICIAL: &str = "https://github.com/tangency-labs/solidcraft/releases/download/v0.42.0/";
/// The same program without the CAD application beside it, a third of the size. `packaging/engine.py` makes these.
const SMALL: &str = "https://github.com/engacademi/trunk/releases/download/v1.0.0/";
const FOLDER: &str = "solidcraft-0.42.0";
const PROGRAM: &str = if cfg!(windows) {
    "solidcraft-cli.exe"
} else {
    "solidcraft-cli"
};
const TIME: Duration = Duration::from_secs(60);
/// No file the engine makes may be larger.
const LARGEST: u64 = 256 * 1024 * 1024;

#[derive(Clone, Copy)]
struct Package {
    from: &'static str,
    file: &'static str,
    size: u64,
    sha256: &'static str,
}

/// Where this kind of computer can get it, the best place first. The official sums are those of its SHA256SUMS.txt.
const PACKAGES: &[Package] = if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
    &[
        Package {
            from: SMALL,
            file: "solidcraft-cli-0.42.0-linux-x86_64.tar.zst",
            size: 51_853_702,
            sha256: "65070c4858ffffd97f819ebb1246284a06f8deaba6344f5c20fa8732e842d1d3",
        },
        Package {
            from: OFFICIAL,
            file: "solidcraft-0.42.0-linux-x86_64.tar.gz",
            size: 171_500_879,
            sha256: "5c05463c8ea247a49269ba63a0c23a3d6cba4d17ae713c655d2f94872fc4424b",
        },
    ]
} else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
    &[Package {
        from: OFFICIAL,
        file: "solidcraft-0.42.0-linux-aarch64.tar.gz",
        size: 156_118_070,
        sha256: "4c26e591df303c8339a88daa95836ad38072b3806290f0a84d5e67712ad1c634",
    }]
} else if cfg!(target_os = "macos") {
    &[Package {
        from: OFFICIAL,
        file: "solidcraft-cli-0.42.0-macos-universal.zip",
        size: 150_895_537,
        sha256: "c50be9965a9bb4246bbf7cc23471c6eef74fc85a614d5dac546d0a57cd5716a8",
    }]
} else if cfg!(all(windows, target_arch = "x86_64")) {
    &[
        Package {
            from: SMALL,
            file: "solidcraft-cli-0.42.0-windows-x86_64.tar.zst",
            size: 45_141_130,
            sha256: "1b4fe150cd1613d8dcfaa2bfe20b56c7f24f64c5fbbf7ca724bae81332136d03",
        },
        Package {
            from: OFFICIAL,
            file: "solidcraft-0.42.0-windows-x64-portable.zip",
            size: 169_124_290,
            sha256: "fd3671f9c43a1a8ad26e1b6574592170b3fee8e632d05544607a789fbcdb86a0",
        },
    ]
} else if cfg!(all(windows, target_arch = "aarch64")) {
    &[Package {
        from: OFFICIAL,
        file: "solidcraft-0.42.0-windows-arm64-portable.zip",
        size: 153_302_247,
        sha256: "3db7c2813be03e455201b14de8f0988403296e89bdaa7ffa8a65fb8b13cf66b0",
    }]
} else {
    &[]
};

/// What has to be fetched once before 3D models can be converted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Download {
    pub url: String,
    pub size: u64,
    pub sha256: &'static str,
}

pub struct Engine {
    folder: Option<PathBuf>,
    packages: &'static [Package],
    time: Duration,
}

/// Where programs keep what they can fetch again.
fn cache() -> Option<PathBuf> {
    let home = || env::var_os("HOME").map(PathBuf::from);
    let cache = if cfg!(windows) {
        env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        home().map(|home| home.join("Library/Caches"))
    } else {
        let chosen = env::var_os("XDG_CACHE_HOME").map(PathBuf::from);
        let chosen = chosen.filter(|path| path.is_absolute());
        chosen.or_else(|| home().map(|home| home.join(".cache")))
    };
    Some(cache?.join("Eng Academi").join("Trunk"))
}

/// A name nobody else uses at this moment, in this program or in another one.
fn unique(name: &str) -> String {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    format!("{name}.{}-{count}", std::process::id())
}

/// A folder that disappears with everything in it.
struct Room(PathBuf);
impl Room {
    fn new(within: &Path, name: &str) -> io::Result<Self> {
        let path = within.join(unique(name));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut folder = fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut folder, 0o700);
        folder.create(&path)?;
        Ok(Room(path))
    }
}
impl Drop for Room {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Engine {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Engine {
            folder: folder.or_else(cache),
            packages: PACKAGES,
            time: TIME,
        }
    }

    fn program(&self) -> Option<PathBuf> {
        Some(self.folder.as_ref()?.join(FOLDER).join(PROGRAM))
    }
    pub fn ready(&self) -> bool {
        self.program().is_some_and(|program| program.is_file())
    }
    /// The best place first. Nothing when SolidCraft has no release for this kind of computer.
    pub fn downloads(&self) -> Vec<Download> {
        self.packages
            .iter()
            .map(|package| Download {
                url: format!("{}{}", package.from, package.file),
                size: package.size,
                sha256: package.sha256,
            })
            .collect()
    }

    /// Takes the downloaded archive, checks it, and keeps the one program that is needed.
    pub fn install(&self, archive: &mut dyn Read) -> Result<(), String> {
        let no_place = "There is no folder to keep the 3D engine in.".to_string();
        let folder = self.folder.as_ref().ok_or(no_place)?;
        let largest = self.packages.iter().map(|package| package.size).max();
        let largest = largest.ok_or("There is no 3D engine for this kind of computer.")?;
        let failed = |why: io::Error| {
            format!(
                "The 3D engine could not be saved in {}: {why}.",
                folder.display()
            )
        };
        fs::create_dir_all(folder).map_err(failed)?;
        let room = Room::new(folder, "fetching").map_err(failed)?;
        let path = room.0.join("archive");
        let (mut file, mut hash, mut size) =
            (File::create(&path).map_err(failed)?, Sha256::new(), 0);
        let mut part = vec![0; 256 * 1024];
        loop {
            let count = match archive.read(&mut part) {
                Ok(0) => break,
                Ok(count) => count,
                Err(why) if why.kind() == io::ErrorKind::Interrupted => continue,
                Err(why) => {
                    return Err(format!(
                        "The download of the 3D engine stopped: {why}. Try again."
                    ))
                }
            };
            size += count as u64;
            if size > largest {
                break;
            }
            hash.update(&part[..count]);
            file.write_all(&part[..count]).map_err(failed)?;
        }
        file.flush().map_err(failed)?;
        drop(file);
        let sum: String = hash
            .finalize()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let of_its_size = |package: &&Package| package.size == size;
        let Some(package) = self
            .packages
            .iter()
            .find(|package| of_its_size(package) && package.sha256 == sum)
        else {
            return Err(if size > largest || self.packages.iter().any(|p| of_its_size(&p)) {
                "The download of the 3D engine is not the published file, so Trunk did not use it. Try again later."
            } else {
                "The download of the 3D engine is not complete. Try again."
            }
            .into());
        };
        let made = room.0.join(FOLDER);
        fs::create_dir(&made).map_err(failed)?;
        let source = File::open(&path).map_err(failed)?;
        let mut found = false;
        let mut keep = |name: &str, data: &mut dyn Read| -> io::Result<()> {
            let name = name.rsplit('/').next().unwrap_or_default();
            let program = name == PROGRAM;
            // Whoever has the program has its licences beside it.
            if !program
                && !["LICENSE", "NOTICE", "THIRD-PARTY"]
                    .iter()
                    .any(|start| name.starts_with(start))
            {
                return Ok(());
            }
            found |= program;
            let mut file = File::create(made.join(name))?;
            io::copy(data, &mut file)?;
            #[cfg(unix)]
            if program {
                file.set_permissions(std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
            }
            file.sync_all()
        };
        let unpacked = if package.file.ends_with(".zip") {
            unzip(source, &mut keep)
        } else if package.file.ends_with(".zst") {
            zstd::Decoder::new(source).and_then(|archive| untar(archive, &mut keep))
        } else {
            untar(GzDecoder::new(BufReader::new(source)), &mut keep)
        };
        unpacked.map_err(failed)?;
        if !found {
            return Err("The 3D engine is not in its download. Please report this.".into());
        }
        // Another run of Trunk may have been faster.
        fs::rename(&made, folder.join(FOLDER))
            .or_else(|why| if self.ready() { Ok(()) } else { Err(why) })
            .map_err(failed)
    }

    /// Makes one 3D file from another. The endings say what they are, and `output` is also the name inside the new file.
    pub fn convert(&self, ending: &str, design: &[u8], output: &str) -> Result<Vec<u8>, String> {
        let (room, _) = self.run(ending, design, |input, room| {
            vec![
                "run".into(),
                "--in".into(),
                input.into(),
                "--out".into(),
                room.join(output).into(),
                "--quiet".into(),
            ]
        })?;
        let made = room.0.join(output);
        match fs::metadata(&made) {
            Ok(file) if file.len() > LARGEST => Err("gives a file of more than 256 MB".into()),
            Ok(_) => fs::read(&made).map_err(|why| format!("could not be read: {why}")),
            Err(_) => Err("gives no file".into()),
        }
    }

    /// Volume, faces, place and the like of every body, as the engine measures them.
    pub fn measure(&self, ending: &str, design: &[u8]) -> Result<serde_json::Value, String> {
        let (room, output) = self.run(ending, design, |input, room| {
            vec![
                "eval".into(),
                "--in".into(),
                input.into(),
                "--json-out".into(),
                room.join(MEASURED).into(),
            ]
        })?;
        drop(output);
        let text = fs::read(room.0.join(MEASURED)).map_err(|_| "cannot be measured")?;
        serde_json::from_slice(&text).map_err(|_| "cannot be measured".into())
    }

    fn run(
        &self,
        ending: &str,
        design: &[u8],
        arguments: impl FnOnce(&Path, &Path) -> Vec<std::ffi::OsString>,
    ) -> Result<(Room, String), String> {
        let program = self
            .program()
            .filter(|program| program.is_file())
            .ok_or(MISSING)?;
        let failed = |why: io::Error| format!("could not be given to the 3D engine: {why}");
        let room = Room::new(&env::temp_dir(), "trunk-3d").map_err(failed)?;
        let input = room.0.join(format!("input.{ending}"));
        fs::write(&input, design).map_err(failed)?;
        let said = room.0.join("said.txt");
        let mut command = Command::new(program);
        command
            .args(arguments(&input, &room.0))
            .current_dir(&room.0)
            .env_clear()
            .envs(
                ["SystemRoot", "SystemDrive", "WINDIR"]
                    .iter()
                    .filter_map(|&name| Some((name, env::var_os(name)?))),
            )
            .envs(
                ["HOME", "USERPROFILE", "TEMP", "TMP", "TMPDIR"].map(|name| (name, room.0.clone())),
            )
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(File::create(&said).map_err(failed)?);
        limit(&mut command);
        let mut child = Killed(command.spawn().map_err(|why| {
            format!("cannot be converted, because the 3D engine does not start: {why}")
        })?);
        let (begin, mut pause) = (Instant::now(), Duration::from_millis(2));
        let time = PATIENCE.allows(self.time, begin);
        let status = loop {
            match child.0.try_wait().map_err(failed)? {
                Some(status) => break status,
                None if begin.elapsed() > time => {
                    PATIENCE.lost(time, Instant::now());
                    return Err("takes too long to convert".into());
                }
                None => thread::sleep(pause),
            }
            pause = (pause * 2).min(Duration::from_millis(50));
        };
        let mut words = String::new();
        if let Ok(file) = File::open(&said) {
            let mut bytes = Vec::new();
            let _ = file.take(4096).read_to_end(&mut bytes);
            words = String::from_utf8_lossy(&bytes).trim().to_string();
        }
        if status.success() {
            return Ok((room, words));
        }
        // The engine names the step of the design that fails in its last line.
        let reason = words
            .lines()
            .next_back()
            .unwrap_or_default()
            .trim()
            .trim_end_matches('.');
        let reason: String = reason
            .trim_start_matches("error: ")
            .chars()
            .take(200)
            .collect();
        Err(if reason.is_empty() {
            "stops the 3D engine".into()
        } else {
            format!("stops the 3D engine: {reason}")
        })
    }
}

pub const MISSING: &str = "needs the 3D engine, which is not on this computer yet";
const MEASURED: &str = "measured.json";

/// Whatever happens here, no engine is left running.
struct Killed(Child);
impl Drop for Killed {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

#[cfg(unix)]
fn limit(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    // SAFETY: `setrlimit` may be called between fork and exec, and nothing else happens there.
    unsafe {
        command.pre_exec(|| {
            let limits = [
                (libc::RLIMIT_CORE, 0),
                (libc::RLIMIT_FSIZE, LARGEST),
                #[cfg(target_os = "linux")]
                (libc::RLIMIT_AS, 8 << 30),
            ];
            for (kind, most) in limits {
                let most = most as libc::rlim_t;
                libc::setrlimit(
                    kind,
                    &libc::rlimit {
                        rlim_cur: most,
                        rlim_max: most,
                    },
                );
            }
            Ok(())
        });
    }
}
#[cfg(windows)]
fn limit(command: &mut Command) {
    // Without a console window that flashes up on the desktop.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::os::windows::process::CommandExt::creation_flags(command, CREATE_NO_WINDOW);
}

type Keep<'a> = dyn FnMut(&str, &mut dyn Read) -> io::Result<()> + 'a;

fn unzip(mut archive: File, keep: &mut Keep) -> io::Result<()> {
    let damaged = || io::Error::other("the archive is damaged");
    for entry in zip::entries(&mut archive).ok_or_else(damaged)? {
        let mut data = entry.open(&mut archive).ok_or_else(damaged)?;
        keep(&entry.name, &mut *data)?;
    }
    Ok(())
}

fn untar(mut archive: impl Read, keep: &mut Keep) -> io::Result<()> {
    let mut head = [0; 512];
    loop {
        archive.read_exact(&mut head)?;
        if head.iter().all(|&byte| byte == 0) {
            return Ok(());
        }
        let text = |range: std::ops::Range<usize>| {
            let field = &head[range];
            let end = field
                .iter()
                .position(|&byte| byte == 0)
                .unwrap_or(field.len());
            String::from_utf8_lossy(&field[..end]).trim().to_string()
        };
        let size = u64::from_str_radix(&text(124..136), 8)
            .map_err(|_| io::Error::other("the archive is damaged"))?;
        let mut data = archive.by_ref().take(size);
        if matches!(head[156], b'0' | 0) {
            keep(&text(0..100), &mut data)?;
        }
        // Whatever was not wanted, and the rest of the last block.
        let left = data.limit() + (512 - size % 512) % 512;
        io::copy(&mut archive.by_ref().take(left), &mut io::sink())?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::DeflateEncoder, write::GzEncoder, Compression, Crc};

    const FILES: [(&str, &[u8]); 5] = [
        ("solidcraft/bin/", b""),
        ("solidcraft/LICENSE-MIT", b"MIT"),
        ("solidcraft/share/logo.png", b"png"),
        (
            if cfg!(windows) {
                "solidcraft/../../solidcraft-cli.exe"
            } else {
                "solidcraft/../../solidcraft-cli"
            },
            b"#!/bin/sh\necho made > \"$5\"\n",
        ),
        ("solidcraft/bin/solidcraft-cli.txt", b"notes"),
    ];

    fn gz(bytes: &[u8]) -> Vec<u8> {
        let mut archive = GzEncoder::new(Vec::new(), Compression::default());
        archive.write_all(bytes).unwrap();
        archive.finish().unwrap()
    }
    fn tar() -> Vec<u8> {
        let mut archive = Vec::new();
        for (name, bytes) in FILES {
            let mut head = [0; 512];
            head[..name.len()].copy_from_slice(name.as_bytes());
            head[124..135].copy_from_slice(format!("{:011o}", bytes.len()).as_bytes());
            head[156] = if name.ends_with('/') { b'5' } else { b'0' };
            archive.write_all(&head).unwrap();
            archive.write_all(bytes).unwrap();
            let rest = (512 - bytes.len() % 512) % 512;
            archive.write_all(&vec![0; rest]).unwrap();
        }
        archive.write_all(&[0; 1024]).unwrap();
        archive
    }
    fn zip() -> Vec<u8> {
        let (mut archive, mut table) = (Vec::new(), Vec::new());
        for (name, bytes) in FILES {
            let mut packed = DeflateEncoder::new(Vec::new(), Compression::default());
            packed.write_all(bytes).unwrap();
            let packed = packed.finish().unwrap();
            let mut sum = Crc::new();
            sum.update(bytes);
            let mut fields = [20_u16, 0, 8, 0, 0].map(u16::to_le_bytes).concat();
            for size in [sum.sum(), packed.len() as u32, bytes.len() as u32] {
                fields.extend(size.to_le_bytes());
            }
            fields.extend((name.len() as u16).to_le_bytes());
            fields.extend([0; 2]);
            table.extend([&b"PK\x01\x02\x14\0"[..], &fields, &[0; 10]].concat());
            table.extend((archive.len() as u32).to_le_bytes());
            table.extend(name.as_bytes());
            archive.extend([&b"PK\x03\x04"[..], &fields, name.as_bytes(), &packed].concat());
        }
        let (start, count) = (archive.len() as u32, FILES.len() as u16);
        archive.extend(&table);
        archive.extend(b"PK\x05\x06\0\0\0\0");
        archive.extend([count.to_le_bytes(), count.to_le_bytes()].concat());
        archive.extend((table.len() as u32).to_le_bytes());
        archive.extend(start.to_le_bytes());
        archive.extend([0; 2]);
        archive
    }
    fn engine(folder: &Path, file: &'static str, archive: &[u8]) -> Engine {
        let sum: String = Sha256::digest(archive)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        Engine {
            folder: Some(folder.into()),
            packages: vec![Package {
                from: OFFICIAL,
                file,
                size: archive.len() as u64,
                sha256: sum.leak(),
            }]
            .leak(),
            time: Duration::from_millis(400),
        }
    }
    fn listed(folder: &Path) -> Vec<String> {
        let entries = fs::read_dir(folder).into_iter().flatten();
        let mut names: Vec<_> = entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn only_the_published_archive_becomes_the_engine() {
        let room = Room::new(&env::temp_dir(), "trunk-engine-test").unwrap();
        let tar = tar();
        for (file, archive) in [
            ("x.tar.gz", gz(&tar)),
            ("x.tar.zst", zstd::encode_all(&tar[..], 1).unwrap()),
            ("x.zip", zip()),
        ] {
            let folder = room.0.join(file).join("not made yet");
            let engine = engine(&folder, file, &archive);
            let mut other = archive.clone();
            other[60] ^= 1;
            for (bytes, reason) in [
                (&other[..], "is not the published file"),
                (&archive[..archive.len() - 1], "is not complete"),
                (
                    &[&archive[..], b"more"].concat(),
                    "is not the published file",
                ),
            ] {
                let why = engine.install(&mut &*bytes).unwrap_err();
                assert!(why.contains(reason), "{why}");
                assert!(!engine.ready() && listed(&folder).is_empty());
            }
            engine.install(&mut &archive[..]).unwrap();
            assert!(engine.ready());
            assert_eq!(listed(&folder), [FOLDER]);
            assert_eq!(listed(&folder.join(FOLDER)), ["LICENSE-MIT", PROGRAM]);
            // Twice at once ends with one of them.
            engine.install(&mut &archive[..]).unwrap();
            assert_eq!(listed(&folder), [FOLDER]);
        }
    }

    #[test]
    #[cfg(unix)]
    fn the_engine_is_stopped_and_says_why() {
        let room = Room::new(&env::temp_dir(), "trunk-engine-test").unwrap();
        let engine = engine(&room.0, "x.zip", b"");
        let program = engine.program().unwrap();
        fs::create_dir_all(program.parent().unwrap()).unwrap();
        let act = |script: &str| {
            fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
            let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
            fs::set_permissions(&program, mode).unwrap();
            engine.convert("sc", b"{}", "a.step")
        };
        assert_eq!(act("cat input.sc > \"$5\""), Ok(b"{}".to_vec()));
        // Its home is its own folder, and the settings of this computer do not reach it.
        let clean = "cd \"$HOME\" && test -f input.sc && test -z \"$CARGO\" && echo clean > \"$5\"";
        assert!(env::var_os("CARGO").is_some());
        assert_eq!(act(clean), Ok(b"clean\n".to_vec()));
        let started = Instant::now();
        let left = room.0.join("still running");
        let endless = format!("sleep 3; touch '{}'", left.display());
        assert_eq!(act(&endless), Err("takes too long to convert".into()));
        assert!(started.elapsed() < Duration::from_secs(2));
        assert_eq!(act("echo 'reading' >&2; echo 'error: step 3 (fillet): the radius is too large.' >&2; exit 1"),
            Err("stops the 3D engine: step 3 (fillet): the radius is too large".into()));
        assert_eq!(act("kill -9 $$"), Err("stops the 3D engine".into()));
        assert_eq!(act("true"), Err("gives no file".into()));
        fs::remove_file(&program).unwrap();
        assert_eq!(engine.convert("sc", b"{}", "a.step"), Err(MISSING.into()));
    }
}
