//! Where in the folder Trunk writes and removes files by itself. The names come from other people. A project can hold some
//! that lead out of the folder, to Git's own files or, on Windows, to another drive or computer, and a folder on the way can
//! be a link that somebody put there. libgit2 looks at both for the files that it writes. Everything else goes through here.
use crate::{error::Result, project::plain, working_files::is_missing, worktree::bytes_of};
use folder::{Folder, Kind};
use std::{
    ffi::OsStr,
    fs::{File, Metadata},
    io::{self, Write},
    path::{Component, Path},
    sync::OnceLock,
};

/// Whether this name of Git's leads out of the project or to Git's own files, on any system. No index can hold it.
pub(crate) fn leads(name: &[u8]) -> bool {
    let name = String::from_utf8_lossy(name);
    let mut parts = name.split('/');
    parts.any(|part| matches!(part, "" | "." | "..") || is_git(part))
}

/// Whether any system takes this name for `.git`. Windows drops dots and spaces at the end, cuts names at a colon and
/// knows `.git` as `git~1`. macOS does not see some characters at all.
fn is_git(name: &str) -> bool {
    let seen = |c: &char| !matches!(c, '\u{200c}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{206a}'..='\u{206f}' | '\u{feff}');
    let name: String = name.chars().filter(seen).collect();
    let name = name.split(':').next().unwrap_or_default();
    let name = name.trim_end_matches(['.', ' ']).to_lowercase();
    let short = name.strip_prefix("git~");
    name == ".git" || short.is_some_and(|rest| rest.bytes().all(|b| b.is_ascii_digit()))
}

/// Whether names have to suit Windows here. A test can ask for that on another system.
pub(crate) fn windows() -> bool {
    static ASKED: OnceLock<bool> = OnceLock::new();
    let asked = || std::env::var_os("TRUNK_NAMES").is_some_and(|names| names == "windows");
    cfg!(windows) || cfg!(feature = "development-api") && *ASKED.get_or_init(asked)
}

fn suits(name: &[u8], windows: bool) -> bool {
    let text = String::from_utf8_lossy(name);
    let short = |part: &str| match windows {
        true => part.encode_utf16().count() <= 255,
        false => part.len() <= 255,
    };
    let opens = |part: &str| !windows || trunk_files::opens_on_windows(part);
    !leads(name) && text.split('/').all(|part| short(part) && opens(part))
}

/// The longest path of this system, with room for the name of a file that Trunk writes.
const LONGEST: usize = if cfg!(target_os = "macos") {
    1024
} else {
    4096
} - 300;

/// Whether this computer can have a file at this path below this folder.
pub(crate) fn fits_in(root: &Path, path: &Path) -> bool {
    root.as_os_str().len() + path.as_os_str().len() < LONGEST && fits(path)
}

/// Why this computer cannot have a file, in words that follow its name.
pub(crate) fn why_not(name: &[u8]) -> &'static str {
    match windows() && suits(name, false) && !suits(name, true) {
        true => "because Windows cannot have a file with that name",
        false => "because its name is too long for this computer",
    }
}

/// Whether this computer can have a file at this path. Windows takes some names for devices, drives or other computers,
/// cuts others, and has no file whose name has a `\`. Elsewhere that is a character like any other.
pub(crate) fn fits(path: &Path) -> bool {
    suits(&bytes_of(path), windows())
}

/// A name of Git's as a path of Windows. Git separates folders with `/` alone. To Windows `\`, a letter with a colon and a
/// `/` at the start lead elsewhere, and merely asking whether such a file exists can sign in to another computer. They
/// become a sign that no file of Windows has.
#[cfg(any(windows, test))]
pub(crate) fn tame(name: &[u8]) -> String {
    let text = String::from_utf8_lossy(name);
    let text = match std::str::from_utf8(name) {
        Ok(_) => text.replace('\\', "|"),
        Err(_) => text.replace(['\\', '\u{fffd}'], "|"),
    };
    let below = text.trim_start_matches('/');
    let outside = "|".repeat(text.len() - below.len());
    match below.split_at_checked(1) {
        Some((drive, rest)) if rest.starts_with(':') => outside + drive + "|" + &rest[1..],
        _ => outside + below,
    }
}

/// Whether a folder on the way to this path is a link. Trunk neither reads nor writes through one: it may lead anywhere on
/// the computer, and both the link and the name behind it can come from another person.
pub(crate) fn is_behind_link(root: &Path, path: &Path) -> bool {
    let folders = path.ancestors().skip(1);
    let mut folders = folders.filter(|folder| !folder.as_os_str().is_empty());
    folders.any(|folder| {
        let meta = root.join(folder).symlink_metadata();
        meta.is_ok_and(|meta| meta.is_symlink())
    })
}

/// The folders on the way to a file, from the project's own to the one that the file is in. Each is opened from the one
/// before, and none through a link, so nobody can lead Trunk elsewhere while it works.
struct Way<'p> {
    folders: Vec<Folder>,
    /// The names of all but the first folder, and at the end that of the file.
    names: Vec<&'p OsStr>,
    /// Why the way ends before the folder of the file.
    ends: Option<End>,
}

enum End {
    Link,
    Other(io::Error),
}

impl<'p> Way<'p> {
    fn to(root: &Path, path: &'p Path, make: bool) -> Result<Self> {
        let names = path.components().map(Component::as_os_str).collect();
        let folders = vec![Folder::open(root)?];
        let mut way = Self {
            folders,
            names,
            ends: None,
        };
        for at in 1..way.names.len() {
            let (here, name) = (&way.folders[at - 1], way.names[at - 1]);
            let mut next = here.inside(name);
            if make && matches!(&next, Err(e) if e.kind() == io::ErrorKind::NotFound) {
                match here.make(name) {
                    Err(e) if e.kind() != io::ErrorKind::AlreadyExists => next = Err(e),
                    _ => next = here.inside(name),
                }
            }
            match next {
                Ok(next) => way.folders.push(next),
                Err(_) if here.kind(name) == Some(Kind::Link) => way.ends = Some(End::Link),
                Err(e) => way.ends = Some(End::Other(e)),
            }
            if way.ends.is_some() {
                break;
            }
        }
        Ok(way)
    }

    /// The folder that the file is in, and its name there.
    fn end(&self, path: &Path) -> Result<(&Folder, &'p OsStr)> {
        match &self.ends {
            None => {}
            Some(End::Link) => {
                let name = plain(&path.to_string_lossy());
                return Err(format!("{name} is behind a link to another folder, and Trunk does not write through links. Replace the link with a folder.").into());
            }
            Some(End::Other(e)) => return Err(busy(path, io::Error::new(e.kind(), e.to_string()))),
        }
        let name = self.names.last().ok_or("A file needs a name.")?;
        Ok((self.folders.last().expect("begins with the project"), name))
    }
}

/// Why a file cannot be written.
pub(crate) fn busy(path: &Path, error: io::Error) -> crate::Error {
    use io::ErrorKind::*;
    let name = plain(&path.to_string_lossy());
    match error.kind() {
        PermissionDenied | ResourceBusy => format!("{name} could not be written. It may be open in another program. Close it and try again.").into(),
        StorageFull | QuotaExceeded | ReadOnlyFilesystem => error.into(),
        _ => format!("{name} could not be written: {error}.").into(),
    }
}

/// Refuse a name that no file of a project may have here.
pub(crate) fn check(path: &Path) -> Result<()> {
    if fits(path) {
        return Ok(());
    }
    let name = plain(&path.to_string_lossy());
    let why = match leads(&bytes_of(path)) {
        true => "That name leads out of the project or to Git's own files",
        false => "Windows cannot have a file with that name",
    };
    Err(format!("{why}, so Trunk does not write {name}.").into())
}

/// The name under which a file is written before it takes its place. A long one is cut, because this one is longer.
pub(crate) fn part_name(name: &OsStr) -> String {
    let name: String = name.to_string_lossy().chars().take(60).collect();
    format!(".{name}.trunk-part")
}

/// Refuse a place where nothing of the project can be written, before anything moves.
pub(crate) fn may_write(root: &Path, path: &Path) -> Result<()> {
    check(path)?;
    let way = Way::to(root, path, false)?;
    match &way.ends {
        Some(End::Link) => way.end(path).map(|_| ()),
        _ => Ok(()),
    }
}

/// Write a file whole, in the place of the one that was there. Other programs never see half of it, and what a stopped
/// command left under the name for the time being is used up by the next one. Returns what the system knows of the file.
pub(crate) fn write(root: &Path, path: &Path, bytes: &[u8]) -> Result<Metadata> {
    write_with(root, path, |file| file.write_all(bytes))
}

/// The same for whoever fills the file.
pub(crate) fn write_with(
    root: &Path,
    path: &Path,
    fill: impl FnOnce(&mut File) -> io::Result<()>,
) -> Result<Metadata> {
    check(path)?;
    let way = Way::to(root, path, true)?;
    let (folder, name) = way.end(path)?;
    let part = part_name(name);
    let part = OsStr::new(&part);
    let written = || {
        match folder.remove(part) {
            Err(e) if !is_missing(&e) => return Err(e),
            _ => {}
        }
        let mut file = folder.create(part)?;
        fill(&mut file)?;
        drop(file);
        let meta = root.join(path).with_file_name(part).symlink_metadata()?;
        folder.rename(part, folder, name).map(|()| meta)
    };
    written().map_err(|e| {
        folder.remove(part).ok();
        busy(path, e)
    })
}

/// Put an empty folder in the place of a file.
pub(crate) fn make_folder(root: &Path, path: &Path) -> Result<()> {
    check(path)?;
    let way = Way::to(root, path, true)?;
    let (folder, name) = way.end(path)?;
    if folder.kind(name) != Some(Kind::Folder) {
        folder.remove(name).ok();
        folder.make(name).map_err(|e| busy(path, e))?;
    }
    Ok(())
}

/// Move a whole file from Trunk's store to its place in the project. An error of the kind `CrossesDevices` says that it has to be
/// copied.
pub(crate) fn bring(root: &Path, path: &Path, file: &Path) -> Result<io::Result<()>> {
    check(path)?;
    let way = Way::to(root, path, true)?;
    let (folder, name) = way.end(path)?;
    Ok(beside(file).and_then(|(store, whole)| store.rename(whole, folder, name)))
}

/// Move a file of the project to Trunk's store. The folders it leaves empty stay.
pub(crate) fn take(root: &Path, path: &Path, file: &Path) -> Result<io::Result<()>> {
    let way = Way::to(root, path, false)?;
    let (folder, name) = way.end(path)?;
    Ok(beside(file).and_then(|(store, kept)| folder.rename(name, &store, kept)))
}

/// Remove a file of the project. The folder that it leaves empty stays.
pub(crate) fn remove_only(root: &Path, path: &Path) -> Result<()> {
    let way = Way::to(root, path, false)?;
    let (folder, name) = way.end(path)?;
    folder.remove(name).map_err(|e| busy(path, e))
}

fn beside(file: &Path) -> io::Result<(Folder, &OsStr)> {
    match (file.parent(), file.file_name()) {
        (Some(folder), Some(name)) => Ok((Folder::open(folder)?, name)),
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

/// Give a file of the project another place in it.
pub(crate) fn rename(root: &Path, from: &Path, to: &Path) -> Result<()> {
    check(to)?;
    let (old, new) = (Way::to(root, from, false)?, Way::to(root, to, true)?);
    let ((folder, name), (other, new)) = (old.end(from)?, new.end(to)?);
    folder.rename(name, other, new).map_err(|e| busy(to, e))
}

/// Remove a file and the folders it leaves empty, as Git does. What is behind a link, or under a name that the project cannot
/// have here, belongs to somebody else and stays.
pub(crate) fn remove(root: &Path, path: &Path) -> Result<()> {
    if !fits(path) {
        return Ok(());
    }
    let way = Way::to(root, path, false)?;
    let folder = way.folders.last().expect("begins with the project");
    match (&way.ends, way.names.last()) {
        (Some(End::Link), _) | (_, None) => return Ok(()),
        (Some(End::Other(e)), _) if is_missing(e) => {}
        (Some(End::Other(e)), _) => {
            return Err(busy(path, io::Error::new(e.kind(), e.to_string())))
        }
        (None, Some(name)) => match folder.remove(name) {
            Err(e) if !is_missing(&e) && folder.kind(name) != Some(Kind::Folder) => {
                return Err(e.into())
            }
            _ => {}
        },
    }
    for at in (1..way.folders.len()).rev() {
        if way.folders[at - 1]
            .remove_folder(way.names[at - 1])
            .is_err()
        {
            break;
        }
    }
    Ok(())
}

/// What a name in a folder is.
#[cfg(unix)]
mod folder {
    use rustix::fs::{
        mkdirat, open, openat, renameat, statat, unlinkat, AtFlags, FileType, Mode, OFlags,
    };
    use std::{ffi::OsStr, fs::File, io, os::fd::OwnedFd, path::Path};

    #[derive(Clone, Copy, PartialEq)]
    pub enum Kind {
        Link,
        Folder,
        Other,
    }

    /// An open folder. What happens in it stays in it, also when somebody puts a link in its place in the meantime.
    pub struct Folder(OwnedFd);

    impl Folder {
        pub fn open(path: &Path) -> io::Result<Self> {
            let how = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
            Ok(Self(open(path, how, Mode::empty())?))
        }
        pub fn inside(&self, name: &OsStr) -> io::Result<Self> {
            let how = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            Ok(Self(openat(&self.0, name, how, Mode::empty())?))
        }
        pub fn kind(&self, name: &OsStr) -> Option<Kind> {
            let seen = statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW).ok()?;
            Some(match FileType::from_raw_mode(seen.st_mode) {
                FileType::Symlink => Kind::Link,
                FileType::Directory => Kind::Folder,
                _ => Kind::Other,
            })
        }
        pub fn make(&self, name: &OsStr) -> io::Result<()> {
            Ok(mkdirat(&self.0, name, Mode::from_raw_mode(0o777))?)
        }
        /// A new file. It fails when anything has that name, also a link.
        pub fn create(&self, name: &OsStr) -> io::Result<File> {
            let how = OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::CLOEXEC;
            Ok(openat(&self.0, name, how, Mode::from_raw_mode(0o666))?.into())
        }
        pub fn rename(&self, name: &OsStr, to: &Self, new: &OsStr) -> io::Result<()> {
            Ok(renameat(&self.0, name, &to.0, new)?)
        }
        pub fn remove(&self, name: &OsStr) -> io::Result<()> {
            Ok(unlinkat(&self.0, name, AtFlags::empty())?)
        }
        pub fn remove_folder(&self, name: &OsStr) -> io::Result<()> {
            Ok(unlinkat(&self.0, name, AtFlags::REMOVEDIR)?)
        }
    }
}

#[cfg(not(unix))]
mod folder {
    use std::{
        ffi::OsStr,
        fs::{self, File},
        io,
        path::{Path, PathBuf},
    };

    #[derive(Clone, Copy, PartialEq)]
    pub enum Kind {
        Link,
        Folder,
        Other,
    }

    /// A folder that was no link a moment ago, and none of those above it. A junction counts as a link.
    pub struct Folder(PathBuf);

    impl Folder {
        pub fn open(path: &Path) -> io::Result<Self> {
            Ok(Self(path.to_owned()))
        }
        pub fn inside(&self, name: &OsStr) -> io::Result<Self> {
            self.0.join(name).symlink_metadata()?;
            match self.kind(name) {
                Some(Kind::Folder) => Ok(Self(self.0.join(name))),
                _ => Err(io::ErrorKind::NotADirectory.into()),
            }
        }
        pub fn kind(&self, name: &OsStr) -> Option<Kind> {
            let meta = self.0.join(name).symlink_metadata().ok()?;
            Some(match () {
                _ if meta.is_symlink() => Kind::Link,
                _ if meta.is_dir() => Kind::Folder,
                _ => Kind::Other,
            })
        }
        pub fn make(&self, name: &OsStr) -> io::Result<()> {
            fs::create_dir(self.0.join(name))
        }
        /// A new file. It fails when anything has that name, also a link.
        pub fn create(&self, name: &OsStr) -> io::Result<File> {
            File::create_new(self.0.join(name))
        }
        pub fn rename(&self, name: &OsStr, to: &Self, new: &OsStr) -> io::Result<()> {
            fs::rename(self.0.join(name), to.0.join(new))
        }
        pub fn remove(&self, name: &OsStr) -> io::Result<()> {
            fs::remove_file(self.0.join(name))
        }
        pub fn remove_folder(&self, name: &OsStr) -> io::Result<()> {
            fs::remove_dir(self.0.join(name))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn no_name_leads_out_of_the_project() {
        for bad in [
            "",
            "/etc/cron.d/x",
            "../x",
            "a/../../x",
            "a/./x",
            "a//x",
            ".git/config",
            ".GIT/hooks/post-checkout",
            "a/.git ",
            ".git./x",
            ".git:x",
            "git~1/config",
            "GIT~12",
            ".g\u{200c}it/x",
            ".git::$INDEX_ALLOCATION/x",
        ] {
            assert!(leads(bad.as_bytes()), "{bad}");
            assert!(!suits(bad.as_bytes(), false), "{bad}");
        }
        for good in [
            "board.step",
            ".github/x",
            ".gitignore",
            "git~x",
            "größe 1.step",
            "git/x",
            "a\\b",
            "C:/x",
            "aux.c",
            "...",
        ] {
            assert!(suits(good.as_bytes(), false), "{good}");
        }
        assert!(
            suits("ö".repeat(127).as_bytes(), false) && !suits("ö".repeat(128).as_bytes(), false)
        );
    }

    #[test]
    fn windows_gets_no_name_that_it_reads_in_another_way() {
        for bad in [
            "C:/Users/ada/AppData/x.bat",
            "C:x.dxf",
            "\\\\elsewhere.example\\share\\x.step",
            "\\Users\\Public\\x.csv",
            "a\\..\\..\\x",
            "a\\.git\\config",
            "a\\b.step",
            "part.step:hidden",
            &"x".repeat(256),
            "NUL",
            "a/con.txt",
            "Lpt1 .csv",
            "com¹.csv",
            "CONIN$",
            "dot.",
            "space /x",
            "a?.csv",
            "two\nlines.csv",
        ] {
            assert!(!suits(bad.as_bytes(), true), "{bad}");
        }
        for good in ["console.log", "com10.csv", "größe 1.step", "a.b/c d.csv"] {
            assert!(suits(good.as_bytes(), true), "{good}");
            assert_eq!(tame(good.as_bytes()), good);
        }
        // Even as a path that somebody only looks at, none of these leaves the folder.
        for bad in [
            &b"C:/Users/ada/x"[..],
            b"c:x",
            b"\\\\elsewhere.example\\share\\x",
            b"//elsewhere.example/share/x",
            b"/Users/x",
            b"a\\..\\..\\x",
            b"caf\xe9.csv",
        ] {
            let tamed = tame(bad);
            assert!(!tamed.contains('\\') && !tamed.starts_with('/'), "{tamed}");
            assert!(tamed.as_bytes().get(1) != Some(&b':'), "{tamed}");
            assert!(!suits(tamed.as_bytes(), true), "{tamed}");
        }
    }

    #[test]
    fn files_come_and_go_with_their_folders() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let path = Path::new("a/b/top.v");
        for text in ["one", "two"] {
            // What a stopped command left, or somebody put there on purpose.
            fs::write(root.join("top.v"), "elsewhere").unwrap();
            fs::create_dir_all(root.join("a/b")).unwrap();
            fs::write(root.join("a/b/.top.v.trunk-part"), "half").unwrap();
            let meta = write(root, path, text.as_bytes()).unwrap();
            assert_eq!(meta.len(), 3);
            assert_eq!(fs::read_to_string(root.join(path)).unwrap(), text);
            assert!(!root.join("a/b/.top.v.trunk-part").exists());
        }
        fs::write(root.join("a/notes.txt"), "mine").unwrap();
        rename(root, path, Path::new("a/c/d/top.v")).unwrap();
        assert_eq!(fs::read_to_string(root.join("a/c/d/top.v")).unwrap(), "two");
        remove(root, Path::new("a/c/d/top.v")).unwrap();
        remove(root, path).unwrap();
        remove(root, Path::new("a/b")).unwrap(); // a folder is no file of the project
        assert!(root.join("a/notes.txt").exists() && !root.join("a/c").exists());
        fs::remove_file(root.join("a/notes.txt")).unwrap();
        remove(root, Path::new("a/gone/x")).unwrap();
        assert!(!root.join("a").exists() || root.join("a/b").exists());
        for bad in ["", "../x", ".git/config"] {
            assert!(write(root, Path::new(bad), b"x").is_err(), "{bad}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn nothing_happens_behind_a_link() {
        use std::os::unix::fs::symlink;
        let folder = tempfile::tempdir().unwrap();
        let (root, home) = (folder.path().join("project"), folder.path().join("home"));
        fs::create_dir_all(root.join("real")).unwrap();
        fs::create_dir_all(home.join("deep")).unwrap();
        fs::write(home.join("deep/thesis.docx"), "mine").unwrap();
        symlink(&home, root.join("link")).unwrap();
        symlink(
            home.join("deep/thesis.docx"),
            root.join("real/.x.trunk-part"),
        )
        .unwrap();
        symlink(home.join("deep/thesis.docx"), root.join("real/x")).unwrap();
        let behind = Path::new("link/deep/thesis.docx");
        remove(&root, behind).unwrap();
        let words = write(&root, behind, b"theirs").unwrap_err().to_string();
        assert!(words.contains("behind a link"), "{words}");
        assert!(write(&root, Path::new("link/new/x"), b"theirs").is_err());
        assert!(rename(&root, behind, Path::new("real/y")).is_err());
        // A link in the place of the file itself is replaced, and not followed.
        write(&root, Path::new("real/x"), b"theirs").unwrap();
        assert!(!root.join("real/x").symlink_metadata().unwrap().is_symlink());
        assert_eq!(fs::read_dir(&home).unwrap().count(), 1);
        assert_eq!(
            fs::read_to_string(home.join("deep/thesis.docx")).unwrap(),
            "mine"
        );
    }
}
