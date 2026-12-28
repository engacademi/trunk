//! KiCad's files: lists in parentheses. Names, attributes and identifiers are data and are never followed.
use std::borrow::Cow;

/// About 12 MB of text. Larger files are not drawn.
const TOKENS: usize = 3_000_000;

pub(super) enum Term<'a> {
    Atom(Cow<'a, str>),
    List(Vec<Term<'a>>),
}
impl Term<'_> {
    pub fn atom(&self) -> Option<&str> {
        match self {
            Self::Atom(s) => Some(s),
            _ => None,
        }
    }
    pub fn list(&self) -> Option<&[Self]> {
        match self {
            Self::List(v) => Some(v),
            _ => None,
        }
    }
}

pub(super) fn parse(src: &str) -> Result<Vec<Term<'_>>, String> {
    let mut stack = vec![Vec::new()];
    let mut i = 0;
    let mut count = 0;
    let bytes = src.as_bytes();
    while i < bytes.len() {
        if count >= TOKENS {
            return Err("This file is too large to draw.".into());
        }
        let token = match bytes[i] {
            b if b.is_ascii_whitespace() => {
                i += 1;
                continue;
            }
            b';' => {
                i += src[i..].find('\n').unwrap_or(src.len() - i);
                continue;
            }
            b'(' => {
                if stack.len() >= 80 {
                    return Err("KiCad nesting exceeds 80 levels.".into());
                }
                stack.push(Vec::new());
                i += 1;
                count += 1;
                continue;
            }
            b')' => {
                if stack.len() == 1 {
                    return Err("Unexpected closing parenthesis.".into());
                }
                i += 1;
                Term::List(stack.pop().unwrap())
            }
            b'"' => {
                i += 1;
                let start = i;
                let mut escaped = false;
                while i < bytes.len() && bytes[i] != b'"' {
                    if bytes[i] == b'\\' {
                        escaped = true;
                        i += 1;
                    }
                    i += 1;
                }
                if i >= bytes.len() {
                    return Err("Unterminated KiCad string.".into());
                }
                let s = &src[start..i];
                i += 1;
                Term::Atom(if escaped {
                    Cow::Owned(unescape(s))
                } else {
                    Cow::Borrowed(s)
                })
            }
            _ => {
                let start = i;
                while i < bytes.len()
                    && !bytes[i].is_ascii_whitespace()
                    && !matches!(bytes[i], b'(' | b')' | b'"')
                {
                    i += 1;
                }
                Term::Atom(Cow::Borrowed(&src[start..i]))
            }
        };
        count += 1;
        stack.last_mut().unwrap().push(token);
    }
    if stack.len() != 1 {
        return Err("Unclosed KiCad expression.".into());
    }
    Ok(stack.pop().unwrap())
}
fn unescape(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        plain.push(match (letter, letter == '\\') {
            (_, true) => match letters.next() {
                Some('n') => '\n',
                Some('t') => '\t',
                Some(other) => other,
                None => break,
            },
            (letter, false) => letter,
        });
    }
    plain
}

/// The first word of the entry `key`: `(width 0.25)` gives `0.25`.
pub(super) fn value<'a>(list: &'a [Term<'a>], key: &str) -> Option<&'a str> {
    list.iter()
        .filter_map(Term::list)
        .find(|v| v.first().and_then(Term::atom) == Some(key))?
        .get(1)?
        .atom()
}

/// The first word of a list: what kind of thing it is.
pub(super) fn tag<'a>(list: &'a [Term<'a>]) -> &'a str {
    list.first().and_then(Term::atom).unwrap_or("")
}
pub(super) fn child<'a>(list: &'a [Term<'a>], key: &str) -> Option<&'a [Term<'a>]> {
    lists(list).find(|entry| tag(entry) == key)
}
pub(super) fn lists<'a>(list: &'a [Term<'a>]) -> impl Iterator<Item = &'a [Term<'a>]> {
    list.iter().filter_map(Term::list)
}
pub(super) fn number(list: &[Term<'_>], place: usize) -> Option<f64> {
    let value = list.get(place)?.atom()?.parse::<f64>().ok()?;
    (value.is_finite() && value.abs() <= 1.0e8).then_some(value)
}
/// Whether a flag is set: as the word `hide`, as `(hide)` or as `(hide yes)`.
pub(super) fn has(list: &[Term<'_>], key: &str) -> bool {
    list.iter().skip(1).any(|entry| match entry {
        Term::Atom(word) => word == key,
        Term::List(inner) => tag(inner) == key && inner.get(1).and_then(Term::atom) != Some("no"),
    })
}
