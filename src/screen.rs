//! What a terminal adds to an answer: its width and some colour. A file, a pipe or a program never gets either.
use crate::project::steers;
use std::{
    env,
    ffi::OsString,
    io::{stderr, stdout, IsTerminal},
};
use terminal_size::{terminal_size_of, Width};

/// Columns, when the answer goes to a terminal.
pub(crate) fn width() -> Option<usize> {
    let out = stdout();
    if !out.is_terminal() {
        return None;
    }
    let (Width(columns), _) = terminal_size_of(out)?;
    Some(usize::from(columns)).filter(|&columns| columns >= 20)
}

/// Whether this terminal shows colour and the person wants it.
fn coloured() -> bool {
    let off = |name: &str| env::var_os(name).is_some_and(|value| !value.is_empty());
    let plain = env::var_os("TERM").is_some_and(|term| term == "dumb");
    // The old console of Windows prints the codes instead. These three say that it is another one.
    let modern = !cfg!(windows) || ["WT_SESSION", "TERM", "ConEmuANSI"].into_iter().any(off);
    stdout().is_terminal() && modern && !plain && !off("NO_COLOR")
}

/// Two columns. Where they do not fit side by side, the second goes on below itself.
pub(crate) fn table<'a>(
    rows: impl IntoIterator<Item = (&'a str, &'a str)>,
    width: Option<usize>,
) -> String {
    const FIRST: usize = 42;
    let mut text = String::new();
    for (left, right) in rows {
        let start = 2 + FIRST.max(left.chars().count() + 1);
        let start = if width.is_some_and(|width| width < start + 24) {
            6
        } else {
            start
        };
        text.push_str(&format!("  {left}"));
        let mut column = 2 + left.chars().count();
        if column >= start {
            text.push('\n');
            column = 0;
        }
        text.push_str(&" ".repeat(start - column));
        column = start;
        for word in right.split(' ') {
            let long = word.chars().count();
            if column > start && width.is_some_and(|width| column + 1 + long > width) {
                text.push_str(&format!("\n{}", " ".repeat(start)));
                column = start;
            }
            if column > start {
                text.push(' ');
                column += 1;
            }
            text.push_str(word);
            column += long;
        }
        text.push('\n');
    }
    text
}

/// Everything that Trunk prints goes through here. It holds names, messages, lines of files and words of a service, and none of
/// them may steer the terminal.
pub fn harmless(text: &str) -> String {
    let mut signs = text.chars().peekable();
    let mut shown = String::with_capacity(text.len());
    while let Some(c) = signs.next() {
        let fine = match c {
            '\n' | '\t' => true,
            // Windows ends its lines so. Anywhere else a line could write over itself.
            '\r' => signs.peek() == Some(&'\n'),
            c => !steers(c),
        };
        shown.push(if fine { c } else { '\u{fffd}' });
    }
    shown
}

/// An answer for programs. JSON writes most signs that steer a terminal as numbers, and here it does so with all of them.
pub fn json(answer: &serde_json::Value) -> String {
    let mut text = String::new();
    for c in answer.to_string().chars() {
        match steers(c) {
            true => text.push_str(&format!("\\u{:04x}", u32::from(c))),
            false => text.push(c),
        }
    }
    text
}

/// The answer as this terminal shows it best.
pub fn show(args: &[OsString], text: &str) -> String {
    let text = &harmless(text);
    let words: Vec<&str> = args.iter().filter_map(|arg| arg.to_str()).collect();
    let command = words.first().copied().unwrap_or("help");
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    let by_line = ["diff", "show"].contains(&command) || words.starts_with(&["compare", "cloud"]);
    if let Some(width) = width().filter(|_| !by_line) {
        lines.iter_mut().for_each(|line| fit(line, width));
    }
    if coloured() {
        for line in &mut lines {
            *line = paint(command, by_line, line);
        }
    }
    lines.join("\n")
}

/// What went wrong, for standard error.
pub fn complain(error: &str) -> String {
    let mut line = harmless(&format!("trunk: {error}"));
    let columns = Some(stderr())
        .filter(IsTerminal::is_terminal)
        .and_then(terminal_size_of);
    if let Some((Width(columns), _)) = columns.filter(|(width, _)| width.0 >= 20) {
        line = line
            .split('\n')
            .map(|line| fold(line, columns.into()))
            .collect::<Vec<_>>()
            .join("\n");
    }
    line
}

/// A row of a list stays one line, with a shorter name. Everything else goes on below itself, whole words at a time.
fn fit(line: &mut String, width: usize) {
    let text = line.trim_start();
    let columns = text.contains("  ")
        || line.get(..3).is_some_and(|start| {
            start.ends_with(' ')
                && start.trim() != ""
                && start[..2].chars().all(|c| "MADRTU? ".contains(c))
        });
    if columns {
        shorten(line, width);
    } else {
        *line = fold(line, width);
    }
}

fn fold(line: &str, width: usize) -> String {
    if line.chars().count() <= width {
        return line.to_owned();
    }
    let start = line.chars().take_while(|c| *c == ' ').count();
    let next = if start == 0 { 0 } else { start + 2 };
    let (mut text, mut column) = (" ".repeat(start), start);
    for (n, word) in line[start..].split(' ').enumerate() {
        let long = word.chars().count();
        if n > 0 && column + 1 + long > width {
            text.push_str(&format!("\n{}", " ".repeat(next)));
            column = next;
        } else if n > 0 {
            text.push(' ');
            column += 1;
        }
        text.push_str(word);
        column += long;
    }
    text
}

/// Take the middle out of the longest word until the line fits: a path is known by its start and its end.
fn shorten(line: &mut String, width: usize) {
    let long = line.chars().count();
    let word = line.split(' ').max_by_key(|word| word.chars().count());
    let (Some(word), true) = (word, long > width) else {
        return;
    };
    let letters: Vec<char> = word.chars().collect();
    let keep = letters.len().saturating_sub(long - width + 1);
    if keep < 12 || word.contains("://") {
        return;
    }
    let (start, end) = (keep / 3, keep - keep / 3);
    let short: String = letters[..start]
        .iter()
        .chain(&['…'])
        .chain(&letters[letters.len() - end..])
        .collect();
    *line = line.replacen(word, &short, 1);
}

const RED: &str = "31";
const GREEN: &str = "32";
const YELLOW: &str = "33";
const CYAN: &str = "36";
const BOLD: &str = "1";

fn in_colour(colour: &str, text: &str) -> String {
    format!("\x1b[{colour}m{text}\x1b[0m")
}

fn paint(command: &str, by_line: bool, line: &str) -> String {
    if by_line {
        let colour = match line {
            _ if line.starts_with("+++") || line.starts_with("---") => BOLD,
            _ if line.starts_with("diff ") => BOLD,
            _ if line.starts_with("@@") => CYAN,
            _ if line.starts_with('+') => GREEN,
            _ if line.starts_with('-') => RED,
            _ if line.starts_with("commit ") => YELLOW,
            _ => return line.to_owned(),
        };
        return in_colour(colour, line);
    }
    let letters: Vec<char> = line.chars().take(3).collect();
    match (command, letters.as_slice()) {
        ("status", [a, b, ' ']) if "MADRTU? ".contains(*a) && "MADRTU? ".contains(*b) => {
            let part = |letter: &char, colour| match letter {
                ' ' => " ".to_owned(),
                letter => in_colour(colour, &letter.to_string()),
            };
            let first = if *a == '?' || *a == 'U' { RED } else { GREEN };
            format!("{}{}{}", part(a, first), part(b, RED), &line[2..])
        }
        ("pull" | "sync" | "revert", ['A' | 'M' | 'D' | 'R' | 'T', ' ', ' ']) => {
            let colour = match letters[0] {
                'A' => GREEN,
                'D' => RED,
                _ => YELLOW,
            };
            format!("{}{}", in_colour(colour, &line[..1]), &line[1..])
        }
        ("branch", ['*', ' ', _]) => in_colour(GREEN, line),
        ("log", ['c', 'o', 'm']) if line.starts_with("commit ") => in_colour(YELLOW, line),
        ("compare", _) if line.starts_with("Changed ") => in_colour(BOLD, line),
        ("help", _)
            if line.starts_with("Share with")
                || line.starts_with("On this")
                || line == "Example" =>
        {
            in_colour(BOLD, line)
        }
        _ => line.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_fit_the_terminal_and_lose_nothing() {
        let rows = [
            ("push [NAME]", "Send your branch to the project"),
            (
                "restore --source REVISION -- FILE... and more",
                "Bring files back",
            ),
        ];
        let wide = table(rows, None);
        assert_eq!(wide.lines().count(), 2);
        assert!(wide.starts_with(&format!("  push [NAME]{}Send your branch", " ".repeat(31))));
        for width in [30, 60, 80, 100] {
            let narrow = table(rows, Some(width));
            assert!(
                narrow
                    .lines()
                    .all(|line| line.chars().count() <= width.max(48)),
                "{narrow}"
            );
            let words = |text: &str| {
                text.split_whitespace()
                    .map(str::to_owned)
                    .collect::<Vec<_>>()
            };
            assert_eq!(words(&narrow), words(&wide));
        }
    }

    #[test]
    fn a_long_path_keeps_its_start_and_its_end() {
        let mut line =
            " M Simulations/Power/Rectifiers/VersionThree/rectifier.kicad_sch".to_owned();
        shorten(&mut line, 50);
        assert_eq!(line, " M Simulations/Pow…ersionThree/rectifier.kicad_sch");
        assert_eq!(line.chars().count(), 50);
        let address = "https://www.engacademi.org/community/projects/a/workspace/version-control";
        let mut line = address.to_owned();
        shorten(&mut line, 40);
        assert_eq!(line, address);
    }

    #[test]
    fn sentences_break_between_words_and_rows_stay_rows() {
        let words = "Your own files are not in the project yet. trunk commit -m TEXT saves them.";
        let folded = fold(words, 40);
        assert!(
            folded.lines().all(|line| line.chars().count() <= 40),
            "{folded}"
        );
        assert_eq!(folded.replace('\n', " "), words);
        assert_eq!(
            fold("  README.md, board/driver.kicad_pcb and 9 more", 38),
            "  README.md, board/driver.kicad_pcb\n    and 9 more"
        );
        assert_eq!(
            fold("      C1: 100 µF → 470 µF", 20),
            "      C1: 100 µF →\n        470 µF"
        );
        let address = "https://www.engacademi.org/community/projects/a";
        assert_eq!(fold(address, 20), address);
        let after = |line: &str, width| {
            let mut line = line.to_owned();
            fit(&mut line, width);
            line
        };
        for row in [
            " M Simulations/Power/Rectifiers/rectifier.kicad_sch",
            "A  Simulations/Power/Rectifiers/rectifier.kicad_sch",
            "  amp.kicad_sch  (new, daniel in the cloud 2 minutes ago)",
        ] {
            assert_eq!(after(row, 40).lines().count(), 1, "{row}");
        }
        assert_eq!(
            after("A file was changed on both sides of this merge.", 30)
                .lines()
                .count(),
            2
        );
    }

    #[test]
    fn colour_changes_no_words() {
        for (command, by_line, line, painted) in [
            (
                "status",
                false,
                "MD a.txt",
                "\x1b[32mM\x1b[0m\x1b[31mD\x1b[0m a.txt",
            ),
            ("status", false, " M a.txt", " \x1b[31mM\x1b[0m a.txt"),
            ("status", false, "On main", "On main"),
            ("diff", true, "-R1 1k", "\x1b[31m-R1 1k\x1b[0m"),
            ("pull", false, "D  a.txt", "\x1b[31mD\x1b[0m  a.txt"),
            ("log", false, "    commit to it", "    commit to it"),
        ] {
            assert_eq!(paint(command, by_line, line), painted);
        }
    }
}
