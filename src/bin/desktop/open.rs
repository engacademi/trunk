//! Handing files and folders to the programs they belong to.
use std::{
    ffi::OsString,
    io,
    path::Path,
    process::{Child, Command, Stdio},
};

/// Files that a program only shows or edits. Everything else could be a program itself, and files come from other
/// people, so those are only shown in their folder.
const DOCUMENTS: &[&str] = &[
    "kicad_sch",
    "kicad_pcb",
    "kicad_pro",
    "kicad_sym",
    "kicad_mod",
    "kicad_dru",
    "cir",
    "net",
    "asc",
    "sp",
    "spice",
    "raw",
    "dxf",
    "dwg",
    "step",
    "stp",
    "iges",
    "igs",
    "stl",
    "3mf",
    "obj",
    "glb",
    "gltf",
    "sc",
    "gbr",
    "drl",
    "gcode",
    "vcd",
    "csv",
    "tsv",
    "xlsx",
    "docx",
    "pptx",
    "pdf",
    "png",
    "jpg",
    "jpeg",
    "webp",
    "gif",
    "bmp",
    "txt",
    "md",
    "v",
    "sv",
    "vhd",
    "vhdl",
    "c",
    "h",
    "cpp",
    "hpp",
    "ino",
    "json",
    "yaml",
    "yml",
    "toml",
    "log",
];

pub fn can_open(path: &Path) -> bool {
    let ending = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    DOCUMENTS.contains(&ending.as_str())
}

/// The program people usually open this kind of file with, for the words on the button.
pub fn program(path: &Path) -> Option<&'static str> {
    let ending = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    match ending.as_str() {
        "kicad_sch" | "kicad_pcb" | "kicad_pro" | "kicad_sym" | "kicad_mod" => Some("KiCad"),
        "sc" => Some("SolidCraft"),
        _ => None,
    }
}

/// Open a file of a project with the program that this computer uses for it.
pub fn file(root: &Path, path: &Path) -> Result<(), String> {
    let full = inside(root, path)?;
    // A link called `notes.md` can lead to a program in the same project.
    let real = full.canonicalize().map_err(|e| failed(&e))?;
    if !can_open(&full) || !can_open(&real) || !real.is_file() {
        return Err("Trunk only opens documents and designs. Open this one from its folder if you trust it.".into());
    }
    let started = if cfg!(windows) {
        explorer("", &full)
    } else if cfg!(target_os = "macos") {
        quietly(Command::new("open").arg(&full))
    } else {
        quietly(Command::new("xdg-open").arg(&full))
    };
    started.map(reap).map_err(|e| failed(&e))
}

/// What Explorer reads. A comma ends a name there, so `run.exe,manual.pdf` would start `run.exe`. In quotes it does not, and
/// no file of Windows has a quote in its name.
fn quoted(how: &str, path: &Path) -> OsString {
    let mut words = OsString::from(format!("{how}\""));
    words.push(path);
    words.push("\"");
    words
}

fn explorer(how: &str, path: &Path) -> io::Result<Child> {
    let mut command = Command::new("explorer.exe");
    #[cfg(windows)]
    std::os::windows::process::CommandExt::raw_arg(&mut command, quoted(how, path));
    #[cfg(not(windows))]
    command.arg(quoted(how, path));
    quietly(&mut command)
}

/// Show a file in its folder, or the project's folder itself.
pub fn folder(root: &Path, path: Option<&Path>) -> Result<(), String> {
    let full = path.map(|path| inside(root, path)).transpose()?;
    let started = match &full {
        Some(file) if cfg!(windows) => explorer("/select,", file),
        Some(file) if cfg!(target_os = "macos") => {
            quietly(Command::new("open").arg("-R").arg(file))
        }
        Some(file) => quietly(Command::new("xdg-open").arg(file.parent().unwrap_or(root))),
        None if cfg!(windows) => explorer("", root),
        None if cfg!(target_os = "macos") => quietly(Command::new("open").arg(root)),
        None => quietly(Command::new("xdg-open").arg(root)),
    };
    started.map(reap).map_err(|e| failed(&e))
}

/// The full path, if the file is there and does not lead out of the project.
fn inside(root: &Path, path: &Path) -> Result<std::path::PathBuf, String> {
    let gone = |_| "This file is not in the folder any more.".to_owned();
    let full = root.join(path);
    if !full
        .canonicalize()
        .map_err(gone)?
        .starts_with(root.canonicalize().map_err(gone)?)
    {
        return Err("This name leads out of the project, so Trunk does not open it.".into());
    }
    Ok(full)
}

/// The other program needs no session of Eng Academi.
fn quietly(command: &mut Command) -> io::Result<Child> {
    command.env_remove("TRUNK_TOKEN");
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}

fn reap(mut child: Child) {
    std::thread::spawn(move || child.wait());
}

fn failed(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::NotFound => "This computer has no program that opens files from other programs. Open it from its folder.".into(),
        _ => format!("The program could not be started: {error}."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_documents_inside_the_project_are_opened() {
        for name in ["amp.kicad_sch", "a/part.STEP", "notes.md", "curve.csv"] {
            assert!(can_open(Path::new(name)), "{name}");
        }
        for name in [
            "setup.exe",
            "run.bat",
            "tool.py",
            "x.sh",
            "a.desktop",
            "page.html",
            "a.js",
            "noending",
            "macro.xlsm",
            "a.lnk",
        ] {
            assert!(!can_open(Path::new(name)), "{name}");
        }
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("project");
        std::fs::create_dir(&root).unwrap();
        std::fs::write(folder.path().join("outside.md"), "x").unwrap();
        std::fs::write(root.join("in.md"), "x").unwrap();
        assert!(inside(&root, Path::new("in.md")).is_ok());
        assert!(inside(&root, Path::new("../outside.md")).is_err());
        assert!(inside(&root, Path::new("gone.md")).is_err());
        assert!(file(&root, Path::new("in.md.exe")).is_err());
        std::fs::create_dir(root.join("folder.md")).unwrap();
        assert!(file(&root, Path::new("folder.md")).is_err());
        #[cfg(unix)]
        {
            std::fs::write(root.join("run.command"), "x").unwrap();
            std::os::unix::fs::symlink("run.command", root.join("notes.md")).unwrap();
            assert!(file(&root, Path::new("notes.md")).is_err());
        }
    }

    #[test]
    fn explorer_reads_a_name_with_a_comma_as_one() {
        let path = Path::new("C:\\a\\run.exe,manual.pdf");
        assert_eq!(quoted("", path), "\"C:\\a\\run.exe,manual.pdf\"");
        assert_eq!(
            quoted("/select,", path),
            "/select,\"C:\\a\\run.exe,manual.pdf\""
        );
    }
}
