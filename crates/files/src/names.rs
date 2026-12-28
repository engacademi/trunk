//! File names: which files are designs, and safe names for the files a design holds.
//!
//! A design may come from anyone, so a name inside it is only a wish. Every name that leaves here stays inside the
//! design's folder, is allowed on Windows, macOS and Linux, and cannot be mistaken for Git's own files.
use std::collections::HashSet;

/// The Eng Academi files that Trunk turns into other files.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// `.easim.json`: circuits, logic, imported source projects and firmware.
    Simulation,
    /// `.eapcb.json`: a KiCad board with its project, rules and companions.
    Board,
    /// `.eacad.json`: a saved revision of a drawing, a 3D model or both.
    Checkpoint,
    /// `.eadesign.json`: the same without the revision around it.
    Cad,
    /// `.eamat.json`: material selections.
    Materials,
    /// `.eawave.json`: a recorded digital simulation.
    Waveform,
    /// `.eafigure.json`: results prepared for a project page.
    Figure,
    /// `.studies.json`: mechanical studies.
    Study,
}

const ENDINGS: [(&str, Form); 8] = [
    (".easim.json", Form::Simulation),
    (".eapcb.json", Form::Board),
    (".eacad.json", Form::Checkpoint),
    (".eadesign.json", Form::Cad),
    (".eamat.json", Form::Materials),
    (".eawave.json", Form::Waveform),
    (".eafigure.json", Form::Figure),
    (".studies.json", Form::Study),
];

/// `Simulations/amp.easim.json` is `amp`, a simulation. `None` for every other file.
pub fn split(path: &str) -> Option<(&str, Form)> {
    let name = path.rsplit('/').next()?;
    ENDINGS.iter().find_map(|&(ending, form)| {
        let cut = name.len().checked_sub(ending.len())?;
        let same =
            cut > 0 && name.is_char_boundary(cut) && name[cut..].eq_ignore_ascii_case(ending);
        same.then(|| (&name[..cut], form))
    })
}

/// Names Windows keeps for devices, with any ending: `aux.v` cannot exist there.
const DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];

fn device(stem: &str) -> bool {
    let stem = stem.trim_end_matches(' ').to_lowercase();
    let numbered = stem
        .strip_prefix("com")
        .or_else(|| stem.strip_prefix("lpt"));
    DEVICES.contains(&stem.as_str())
        || numbered.is_some_and(|n| {
            matches!(
                n,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
}

/// Whether Windows can have a file or a folder of this name, and means that one by it.
pub fn opens_on_windows(name: &str) -> bool {
    let odd =
        |c: char| c < ' ' || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\' | '/');
    let stem = name.split('.').next().unwrap_or_default();
    !name.contains(odd) && !name.ends_with(['.', ' ']) && !device(stem)
}

/// Characters some file systems drop when they compare names, so `.g\u{200c}it` would open `.git`.
fn ignored(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
}

const LONGEST: usize = 120;

/// One part of a path, changed as little as possible.
fn part(wish: &str) -> String {
    let mut name: String = wish
        .chars()
        .filter(|&c| !ignored(c))
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\' | '/' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    if name.len() > LONGEST {
        // Keep the ending, which says what the file is.
        let ending = name
            .rfind('.')
            .filter(|&at| at > 0 && name.len() - at <= 16);
        let ending = ending.map(|at| name.split_off(at)).unwrap_or_default();
        let mut cut = LONGEST - ending.len();
        while !name.is_char_boundary(cut) {
            cut -= 1;
        }
        name.truncate(cut);
        name.push_str(&ending);
    }
    let kept = name.trim_end_matches(['.', ' ']).len();
    if kept < name.len() {
        name.truncate(kept);
        name.push('_');
    }
    let lower = name.to_lowercase();
    if lower == ".git" || lower.starts_with("git~") {
        name.insert(0, '_');
    }
    let stem = name.find('.').unwrap_or(name.len());
    if device(&name[..stem]) {
        name.insert(stem, '_');
    }
    name
}

/// Turns the paths a design holds into names to write, always in the same way for the same design.
#[derive(Default)]
pub struct Names(HashSet<String>);

impl Names {
    /// `None` when the path leaves the folder or is no path at all.
    pub fn claim(&mut self, wish: &str) -> Option<String> {
        if wish.is_empty() || wish.len() > 1024 {
            return None;
        }
        let mut parts = Vec::new();
        for wished in wish.split('/') {
            if matches!(wished, "" | "." | "..") || parts.len() >= 32 {
                return None;
            }
            parts.push(part(wished));
        }
        let mut name = parts.join("/");
        // Two names that differ only in case are one file on Windows and macOS.
        let mut number = 2;
        while !self.0.insert(name.to_lowercase()) {
            let last = parts.last()?;
            let at = last.rfind('.').filter(|&at| at > 0).unwrap_or(last.len());
            let changed = format!("{} {number}{}", &last[..at], &last[at..]);
            let folder = &parts[..parts.len() - 1];
            name = folder
                .iter()
                .chain([&changed])
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join("/");
            number += 1;
        }
        Some(name)
    }
}

/// `amp/top.v` belongs to `amp.easim.json`, and so does `amp.kicad_dru`.
pub fn belongs(stem: &str, file: &str) -> bool {
    file.strip_prefix(stem)
        .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('.') && !rest.contains('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_tells_which_kinds_a_design_can_hold() {
        use crate::{holds, Kind};
        assert_eq!(holds("Circuits/amp.easim.json"), [Kind::Circuit]);
        assert_eq!(holds("arm.EACAD.json"), [Kind::Drawing, Kind::Model]);
        assert_eq!(holds("sweep.eafigure.json"), [Kind::Results]);
        assert!(holds("amp.kicad_sch").is_empty() && holds(".easim.json").is_empty());
    }

    #[test]
    fn designs_are_known_by_name() {
        assert_eq!(split("a/b/amp.easim.json"), Some(("amp", Form::Simulation)));
        assert_eq!(
            split("Ünïcode 2.EAPCB.JSON"),
            Some(("Ünïcode 2", Form::Board))
        );
        assert_eq!(
            split("L-motion-20261224T0321.studies.json"),
            Some(("L-motion-20261224T0321", Form::Study))
        );
        for other in [
            "amp.kicad_sch",
            ".easim.json",
            "x/.easim.json",
            "easim.json",
            "é.json",
            "",
        ] {
            assert_eq!(split(other), None, "{other}");
        }
    }

    #[test]
    fn names_stay_in_the_folder_and_open_everywhere() {
        let mut names = Names::default();
        for bad in [
            "",
            "../x.v",
            "a/../../x",
            "/etc/passwd",
            "a//b",
            "./x",
            "a/.",
        ] {
            assert_eq!(names.claim(bad), None, "{bad}");
        }
        for (wish, name) in [
            ("rtl/top.v", "rtl/top.v"),
            ("rtl/TOP.v", "rtl/TOP 2.v"),
            ("rtl/top.V", "rtl/top 3.V"),
            ("aux.v", "aux_.v"),
            ("COM1", "COM1_"),
            ("lpt9.sch.txt", "lpt9_.sch.txt"),
            (".git/hooks/pre-commit", "_.git/hooks/pre-commit"),
            (".GIT/config", "_.GIT/config"),
            (".g\u{200c}it/config", "_.git/config 2"),
            ("GIT~1/config", "_GIT~1/config"),
            ("a:b?.v", "a_b_.v"),
            ("C:\\x\\y.v", "C__x_y.v"),
            ("trailing. ", "trailing_"),
            ("ünïcode 'x'.v", "ünïcode 'x'.v"),
            (".gitignore", ".gitignore"),
        ] {
            assert_eq!(names.claim(wish).as_deref(), Some(name), "{wish}");
        }
        let long = format!("{}.sv", "é".repeat(200));
        let name = names.claim(&long).unwrap();
        assert!(name.len() <= LONGEST && name.ends_with(".sv"), "{name}");
        for wish in [
            "aux",
            "Com1 .v",
            "a:b",
            "x.",
            "nul.tar.gz",
            "a\u{1}b",
            "tab\t.v",
        ] {
            assert!(!opens_on_windows(wish), "{wish}");
            assert!(opens_on_windows(&names.claim(wish).unwrap()), "{wish}");
        }
    }

    #[test]
    fn a_group_is_named_after_its_design() {
        assert!(belongs("amp", "amp.kicad_dru") && belongs("amp", "amp/new.v"));
        for other in [
            "amp 2.kicad_sch",
            "amp.d/x",
            "amplifier.v",
            "b/amp.v",
            "amp",
        ] {
            assert!(!belongs("amp", other), "{other}");
        }
    }
}
