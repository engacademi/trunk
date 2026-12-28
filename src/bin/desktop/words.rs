//! Numbers, times and names as people say them.
use std::path::Path;

pub fn count(n: usize, one: &str) -> String {
    format!("{n} {one}{}", if n == 1 { "" } else { "s" })
}

pub fn size(bytes: u64) -> String {
    let value = bytes as f64;
    match bytes {
        0..1_000 => format!("{bytes} B"),
        1_000..1_000_000 => format!("{:.1} KB", value / 1e3),
        1_000_000..1_000_000_000 => format!("{:.1} MB", value / 1e6),
        _ => format!("{:.2} GB", value / 1e9),
    }
}

/// "22 hours ago", "yesterday", "3 weeks ago", for a date of the library.
pub fn ago(iso: &str, now: i64) -> String {
    let Some(then) = trunk::time::from_iso(iso) else {
        return String::new();
    };
    const DAY: i64 = 86_400;
    match now - then {
        ..DAY => trunk::time::ago(then, now),
        DAY..172_800 => "yesterday".into(),
        s if s < 14 * DAY => format!("{} days ago", s / DAY),
        s if s < 61 * DAY => format!("{} weeks ago", s / (7 * DAY)),
        _ => iso.get(..10).unwrap_or_default().to_owned(),
    }
}

/// "27 December 2026", for a calendar day as the library writes it.
pub fn day(iso: &str) -> String {
    const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let mut parts = iso.splitn(3, '-');
    let year = parts.next();
    let month = parts
        .next()
        .and_then(|m| MONTHS.get(m.parse::<usize>().ok()?.checked_sub(1)?));
    let day = parts.next().and_then(|d| d.get(..2)?.parse::<u8>().ok());
    match (year, month, day) {
        (Some(year), Some(month), Some(day)) => format!("{day} {month} {year}"),
        _ => clean(iso),
    }
}

/// The name of a file, and the folder it is in.
pub fn split(path: &Path) -> (String, String) {
    let text = |part: Option<&Path>| part.map_or(String::new(), |p| clean(&p.to_string_lossy()));
    let name = path.file_name().map(Path::new);
    (text(name), text(path.parent()))
}

/// Names come from other people. Signs that steer the direction of writing or hide in a line would let one pose as another.
pub fn clean(text: &str) -> String {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
    };
    text.chars()
        .map(|c| if hidden(c) { '\u{fffd}' } else { c })
        .collect()
}

/// The same for text of several lines.
pub fn clean_lines(text: &str) -> String {
    text.lines()
        .map(clean)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

pub fn capital(text: &str) -> String {
    let mut letters = text.chars();
    letters.next().map_or(String::new(), |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// The first line of a commit's message. Older versions of Trunk wrote one that only Git users understand.
pub fn subject(text: &str) -> String {
    let own = text
        .strip_prefix("Merge trunk/")
        .and_then(|rest| rest.split_once(" into "));
    match own {
        Some((from, to)) if from == to => "Combined with the cloud".into(),
        _ => clean(text),
    }
}

/// "amp.kicad_sch, board.kicad_pcb and 2 more"
pub fn a_few(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [one, two] => format!("{one} and {two}"),
        [one, two, rest @ ..] => format!("{one}, {two} and {} more", rest.len()),
    }
}

/// A folder as people write it, with their own home as `~`.
pub fn folder(path: &Path) -> String {
    let home = std::env::home_dir().filter(|home| home.components().count() > 1);
    let inside = home
        .as_deref()
        .and_then(|home| path.strip_prefix(home).ok());
    match inside {
        Some(inside) if !cfg!(windows) => clean(&format!("~/{}", inside.display())),
        _ => clean(&path.display().to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_sizes_read_naturally() {
        let now = trunk::time::from_iso("2026-12-27T12:00:00Z").unwrap();
        for (date, words) in [
            ("2026-12-27T11:59:40Z", "just now"),
            ("2026-12-27T09:00:00Z", "3 hours ago"),
            ("2026-12-26T09:00:00Z", "yesterday"),
            ("2026-12-20T12:00:00Z", "7 days ago"),
            ("2026-12-01T12:00:00Z", "3 weeks ago"),
            ("2026-07-01T12:00:00Z", "2026-07-01"),
            ("no date", ""),
        ] {
            assert_eq!(ago(date, now), words);
        }
        for (bytes, words) in [(0, "0 B"), (3_049, "3.0 KB"), (82_000_000, "82.0 MB")] {
            assert_eq!(size(bytes), words);
        }
    }

    #[test]
    fn a_merge_with_the_cloud_reads_like_words() {
        assert_eq!(
            subject("Merge trunk/main into main"),
            "Combined with the cloud"
        );
        assert_eq!(
            subject("Merge hall-sensor into main"),
            "Merge hall-sensor into main"
        );
    }

    #[test]
    fn a_name_cannot_pretend_to_be_another() {
        assert_eq!(
            clean("amp\u{202e}hcs_dacik.exe"),
            "amp\u{fffd}hcs_dacik.exe"
        );
        assert_eq!(clean("größe – 1.step"), "größe – 1.step");
    }
}
