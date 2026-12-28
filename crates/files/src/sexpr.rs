//! Tells whether two KiCad files say the same thing.
//!
//! KiCad rewrites a file when it is saved: it sorts items, brings an older format up to date, adds settings that did
//! not exist before with their default, and draws its text caches again with the fonts of that computer. None of this
//! is a change somebody made, so none of it is part of what [`meaning`] returns.
use std::collections::HashMap;

const DEEPEST: usize = 64;

/// Lists that say how a file was written, or that KiCad works out again by itself.
const WRITER: [&str; 5] = [
    "version",
    "generator",
    "generator_version",
    "render_cache",
    "net_name",
];

/// Settings newer versions write out although they mean what leaving them out means.
const DEFAULTS: [&str; 9] = [
    "(capping \"no)",
    "(covering(back \"no)(front \"no))",
    "(duplicate_pad_numbers_are_jumpers \"no)",
    "(embedded_fonts \"no)",
    "(filled_areas_thickness \"no)",
    "(filling \"no)",
    "(island_removal_mode 0)",
    "(plugging(back \"no)(front \"no))",
    "(remove_unused_layers \"no)",
];

struct Reader<'a> {
    text: &'a [u8],
    at: usize,
    /// Boards before KiCad 10 number their nets and use the numbers.
    nets: HashMap<String, String>,
}

/// The items of a KiCad file in an order that does not depend on the file. `None` when it is not a KiCad file.
pub fn meaning(text: &str) -> Option<Vec<String>> {
    let mut reader = Reader {
        text: text.as_bytes(),
        at: 0,
        nets: HashMap::new(),
    };
    reader.space();
    let (_, mut items) = reader.list(0)?;
    reader.space();
    if reader.at != reader.text.len() {
        return None;
    }
    items.sort_unstable();
    Some(items)
}

impl Reader<'_> {
    fn space(&mut self) {
        while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    /// A word or a quoted text. Numbers are spelled in one way.
    fn atom(&mut self) -> Option<String> {
        if self.text[self.at] == b'"' {
            let mut value = vec![b'"'];
            self.at += 1;
            loop {
                match *self.text.get(self.at)? {
                    b'"' => break,
                    b'\\' => {
                        self.at += 1;
                        value.push(match *self.text.get(self.at)? {
                            b'n' => b'\n',
                            b'r' => b'\r',
                            b't' => b'\t',
                            other => other,
                        });
                    }
                    other => value.push(other),
                }
                self.at += 1;
            }
            self.at += 1;
            return String::from_utf8(value).ok();
        }
        let start = self.at;
        while self
            .text
            .get(self.at)
            .is_some_and(|c| !c.is_ascii_whitespace() && !b"()\"".contains(c))
        {
            self.at += 1;
        }
        let word = std::str::from_utf8(&self.text[start..self.at]).ok()?;
        Some(match word.parse::<f64>() {
            // The sum turns a minus zero into zero.
            Ok(number) if number.is_finite() && word.ends_with(|c: char| c.is_ascii_digit()) => {
                format!("{}", number + 0.)
            }
            _ => format!("\"{word}"),
        })
    }

    /// The words of a list, then its lists.
    fn list(&mut self, depth: usize) -> Option<(Vec<String>, Vec<String>)> {
        if depth > DEEPEST || self.text.get(self.at) != Some(&b'(') {
            return None;
        }
        self.at += 1;
        let (mut words, mut lists) = (Vec::new(), Vec::new());
        loop {
            self.space();
            match *self.text.get(self.at)? {
                b')' => break,
                b'(' => {
                    let (inner, mut items) = self.list(depth + 1)?;
                    let name = inner
                        .first()
                        .map_or("", |word| word.trim_start_matches('"'));
                    if WRITER.contains(&name) || depth == 0 && name == "property" {
                        continue;
                    }
                    if name == "net" {
                        if depth == 0 && inner.len() == 3 {
                            self.nets.insert(inner[1].clone(), inner[2].clone());
                            continue;
                        }
                        let net = inner.last().map(|net| self.nets.get(net).unwrap_or(net));
                        match net.map(String::as_str) {
                            None | Some("\"" | "0") => continue,
                            Some(net) => lists.push(format!("(net {net})")),
                        }
                        continue;
                    }
                    // Corners make a shape in their order. Everything else is known by its name.
                    if name != "pts" {
                        items.sort_unstable();
                    }
                    let item = format!(
                        "({name}{}{})",
                        if inner.len() > 1 {
                            format!(" {}", inner[1..].join(" "))
                        } else {
                            String::new()
                        },
                        items.concat()
                    );
                    if DEFAULTS.binary_search(&item.as_str()).is_err() {
                        lists.push(item);
                    }
                }
                _ => words.push(self.atom()?),
            }
        }
        self.at += 1;
        Some((words, lists))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_file_means_the_same() {
        let before = "(kicad_pcb (version 20241229) (net 0 \"\") (net 7 \"a b\")\n (via (at 1.50 -0) (net 7)) (segment (start 0 0) (net 7) (net_name \"a b\")) (pad (net 0)))";
        let after = "(kicad_pcb(version 20260206)(generator_version \"10.0\")\r\n(segment (net \"a b\") (start 0 0))(pad)(via (at 1.5 0) (capping no)(net \"a b\")(covering (front no) (back no))))\n";
        assert_eq!(meaning(before), meaning(after));
        for other in [
            after.replace("1.5", "1.6"),
            after.replace("a b", "c"),
            after.replace("(front no)", "(front yes)"),
            after.replace("(pad)", ""),
        ] {
            assert_ne!(meaning(before), meaning(&other), "{other}");
        }
    }

    #[test]
    fn corners_keep_their_order_and_text_is_not_a_number() {
        assert_ne!(
            meaning("(a (pts (xy 0 0) (xy 1 0)))"),
            meaning("(a (pts (xy 1 0) (xy 0 0)))")
        );
        assert_ne!(meaning("(a (pad \"01\"))"), meaning("(a (pad \"1\"))"));
        assert_eq!(meaning("(a (layer F.Cu))"), meaning("(a (layer \"F.Cu\"))"));
    }

    #[test]
    fn broken_files_have_no_meaning() {
        for broken in [
            "",
            "x",
            "(a",
            "(a \"b)",
            "(a) b",
            "(a \"\\",
            &"(".repeat(1000),
        ] {
            assert_eq!(meaning(broken), None, "{broken}");
        }
    }
}
