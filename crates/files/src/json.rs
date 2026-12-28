//! Changes one value in a JSON text and leaves every other byte alone.
//!
//! A design that comes back from another program keeps its own spacing, key order and number spelling this way, so two
//! versions of it differ only where somebody changed something.
use serde::de::IgnoredAny;
use std::ops::Range;

#[derive(Clone, Copy)]
pub enum Key<'a> {
    Name(&'a str),
    At(usize),
}

impl<'a> From<&'a str> for Key<'a> {
    fn from(name: &'a str) -> Self {
        Key::Name(name)
    }
}
impl From<usize> for Key<'_> {
    fn from(at: usize) -> Self {
        Key::At(at)
    }
}

/// Whether the whole text is JSON. The functions below rely on it.
pub fn valid(text: &[u8]) -> bool {
    std::str::from_utf8(text).is_ok() && serde_json::from_slice::<IgnoredAny>(text).is_ok()
}

struct Scan<'a>(&'a [u8], usize);

impl Scan<'_> {
    fn space(&mut self) {
        while matches!(self.0.get(self.1), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.1 += 1;
        }
    }
    fn peek(&mut self) -> Option<u8> {
        self.space();
        self.0.get(self.1).copied()
    }
    fn string(&mut self) -> Option<Range<usize>> {
        let start = self.1;
        self.1 += 1;
        loop {
            match self.0.get(self.1)? {
                b'"' => break,
                b'\\' => self.1 += 2,
                _ => self.1 += 1,
            }
        }
        self.1 += 1;
        Some(start..self.1)
    }
    fn value(&mut self) -> Option<Range<usize>> {
        self.space();
        let start = self.1;
        let mut open = 0usize;
        loop {
            match self.0.get(self.1)? {
                b'"' => {
                    self.string()?;
                }
                b'{' | b'[' => {
                    open += 1;
                    self.1 += 1;
                }
                b'}' | b']' => {
                    open = open.checked_sub(1)?;
                    self.1 += 1;
                }
                _ if open > 0 => {
                    self.1 += 1;
                    continue;
                }
                _ => {
                    // A number, true, false or null.
                    while !matches!(
                        self.0.get(self.1),
                        None | Some(b',' | b'}' | b']' | b' ' | b'\t' | b'\n' | b'\r')
                    ) {
                        self.1 += 1;
                    }
                }
            }
            if open == 0 {
                return Some(start..self.1);
            }
        }
    }
}

/// Every entry of the object at `within`, with its decoded key.
pub fn entries(text: &[u8], within: Range<usize>) -> Option<Vec<(String, Range<usize>)>> {
    let mut scan = Scan(&text[..within.end], within.start);
    if scan.peek()? != b'{' {
        return None;
    }
    scan.1 += 1;
    let mut found = Vec::new();
    while scan.peek()? != b'}' {
        let key = scan.string()?;
        let key = serde_json::from_slice(&text[key]).ok()?;
        if scan.peek()? != b':' {
            return None;
        }
        scan.1 += 1;
        found.push((key, scan.value()?));
        if scan.peek()? == b',' {
            scan.1 += 1;
        }
    }
    Some(found)
}

fn item(text: &[u8], within: Range<usize>, at: usize) -> Option<Range<usize>> {
    let mut scan = Scan(&text[..within.end], within.start);
    if scan.peek()? != b'[' {
        return None;
    }
    scan.1 += 1;
    for _ in 0..at {
        if scan.peek()? == b']' {
            return None;
        }
        scan.value()?;
        if scan.peek()? == b',' {
            scan.1 += 1;
        }
    }
    (scan.peek()? != b']').then(|| scan.value())?
}

/// Where the value at `path` stands. With two equal keys the last one counts, as in every browser.
pub fn find(text: &[u8], path: &[Key]) -> Option<Range<usize>> {
    let mut at = Scan(text, 0).value()?;
    for key in path {
        at = match *key {
            Key::Name(name) => {
                entries(text, at)?
                    .into_iter()
                    .rfind(|(key, _)| key == name)?
                    .1
            }
            Key::At(index) => item(text, at, index)?,
        };
    }
    Some(at)
}

/// The string at `path`.
pub fn string(text: &[u8], path: &[Key]) -> Option<String> {
    serde_json::from_slice(&text[find(text, path)?]).ok()
}

/// A string the way browsers write it.
pub fn quoted(value: &str) -> Vec<u8> {
    serde_json::to_vec(value).expect("a string is always JSON")
}

/// Puts `value`, which must be JSON, at `path`. A name that is missing in its object is added there.
pub fn put(text: &mut Vec<u8>, path: &[Key], value: &[u8]) -> Option<()> {
    if let Some(at) = find(text, path) {
        text.splice(at, value.iter().copied());
        return Some(());
    }
    let (Key::Name(name), object) = path.split_last().map(|(last, rest)| (*last, rest))? else {
        return None;
    };
    let object = find(text, object)?;
    let first = entries(text, object.clone())?.is_empty();
    let mut entry = if first { vec![] } else { vec![b','] };
    entry.extend(quoted(name));
    entry.push(b':');
    entry.extend_from_slice(value);
    // Before the closing brace, and before the line break that sets it on its own line.
    let mut end = object.end - 1;
    while text[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    text.splice(end..end, entry);
    Some(())
}

/// The value without spacing, which is how browsers write it when nobody asks for a readable file.
pub fn compact(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    let mut scan = Scan(text, 0);
    while scan.peek().is_some() {
        let start = scan.1;
        if text[start] == b'"' {
            match scan.string() {
                Some(range) => out.extend_from_slice(&text[range]),
                None => break,
            }
        } else {
            out.push(text[start]);
            scan.1 += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "{ \"a\" : [1, {\"b\\u0021\": \"x\\\"}\"}, [] ],\n \"n\":null, \"a\": [-1.0e3 , {\"b!\":\"é\"}, true] }";

    #[test]
    fn finds_and_replaces_one_value() {
        let text = TEXT.as_bytes();
        assert!(valid(text));
        assert_eq!(
            &text[find(text, &["a".into(), 0.into()]).unwrap()],
            b"-1.0e3"
        );
        assert_eq!(
            string(text, &["a".into(), 1.into(), "b!".into()]).as_deref(),
            Some("é")
        );
        assert_eq!(&text[find(text, &["a".into(), 2.into()]).unwrap()], b"true");
        assert_eq!(&text[find(text, &["n".into()]).unwrap()], b"null");
        for missing in [
            &["a".into(), 3.into()][..],
            &["b".into()],
            &["n".into(), "x".into()],
            &["n".into(), 0.into()],
        ] {
            assert_eq!(find(text, missing), None);
        }
        let mut changed = text.to_vec();
        put(
            &mut changed,
            &["a".into(), 1.into(), "b!".into()],
            &quoted("a\n\"\u{1}\u{2028}"),
        )
        .unwrap();
        assert_eq!(
            String::from_utf8(changed).unwrap(),
            TEXT.replace("\"é\"", "\"a\\n\\\"\\u0001\u{2028}\"")
        );
        assert_eq!(compact(b" { \"a b\" : [ 1 , 2 ] } "), b"{\"a b\":[1,2]}");
        let mut added = b"{\"a\": {}, \"b\": {\n  \"c\": 1\n}}".to_vec();
        put(&mut added, &["a".into(), "x".into()], b"null").unwrap();
        put(&mut added, &["b".into(), "x".into()], b"2").unwrap();
        assert_eq!(
            added,
            b"{\"a\": {\"x\":null}, \"b\": {\n  \"c\": 1,\"x\":2\n}}"
        );
        assert!(put(&mut added, &["b".into(), "c".into(), "d".into()], b"1").is_none());
    }

    #[test]
    fn broken_or_deep_text_is_refused() {
        assert!(!valid(b"{\"a\":"));
        assert!(!valid(b"{\"a\":1}x"));
        assert!(!valid(b"{\"a\":\"\xff\"}"));
        assert!(!valid("[".repeat(100_000).as_bytes()));
        assert_eq!(find(b"{\"a\":\"", &["a".into()]), None);
    }
}
