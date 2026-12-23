//! File formats surfaced by the website. Git storage and revision export also accept unlisted files.
use std::{collections::BTreeMap, ffi::OsString};

const INVENTORY: &str = include_str!("../research/website-formats.tsv");

pub struct Format {
    pub space: &'static str,
    pub pattern: &'static str,
    pub operation: &'static str,
    pub review: &'static str,
}
pub fn catalog() -> impl Iterator<Item = Format> {
    INVENTORY.lines().filter_map(|line| {
        if line.is_empty() || line.starts_with('#') {
            return None;
        }
        let mut cells = line.split('\t');
        let space = cells.next()?;
        if space.eq_ignore_ascii_case("space") {
            return None;
        }
        Some(Format {
            space,
            pattern: cells.next()?,
            operation: cells.next()?,
            review: cells.next()?,
        })
    })
}

fn matches(file: &str, pattern: &str) -> bool {
    let pat = pattern.trim_start_matches('*').to_ascii_lowercase();
    if matches!(pat.as_str(), ".env" | ".gitignore") {
        return file == pat;
    }
    if let Some(prefix) = pat.strip_suffix('*') {
        return !prefix.is_empty() && file.starts_with(prefix) && file.len() > prefix.len();
    }
    if let Some(prefix) = pat.strip_suffix("<number>") {
        let Some((_, digits)) = file.rsplit_once(prefix) else {
            return false;
        };
        return !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit());
    }
    if pat.starts_with('.') {
        file.ends_with(&pat)
    } else {
        file == pat
    }
}

pub(crate) fn command(args: &[OsString]) -> Result<String, String> {
    match args {
        [] => {
            let mut groups = BTreeMap::<_, std::collections::BTreeSet<_>>::new();
            for f in catalog() {
                groups.entry(f.space).or_default().insert(f.pattern);
            }
            let mut output = String::new();
            for (space, patterns) in groups {
                output.push_str(&format!(
                    "{space}\n  {}\n",
                    patterns.into_iter().collect::<Vec<_>>().join(", ")
                ));
            }
            Ok(output)
        }
        [name] => {
            let name = name.to_string_lossy();
            let filename = name
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or_default()
                .to_lowercase();
            let entries = catalog()
                .filter(|f| matches(&filename, f.pattern))
                .map(|f| format!("{} · {} · {}", f.space, f.operation, f.review))
                .collect::<std::collections::BTreeSet<_>>();
            if entries.is_empty() {
                return Ok("Stored and exported as original bytes. No website format entry matches this name.\n".into());
            }
            Ok(entries.into_iter().collect::<Vec<_>>().join("\n") + "\n")
        }
        _ => Err("Usage: trunk formats [FILENAME]".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_registered_filename_reports_its_space_and_review() {
        for f in catalog() {
            let name = if f.pattern.contains('*') || matches!(f.pattern, ".env" | ".gitignore") {
                f.pattern.replace('*', "fixture")
            } else if f.pattern.starts_with('.') {
                format!("study{}", f.pattern.replace("<number>", "27"))
            } else {
                f.pattern.to_owned()
            };
            let result =
                command(&[OsString::from(format!("sample/{}", name.to_uppercase()))]).unwrap();
            assert!(
                result.contains(f.space) && result.contains(f.review),
                "{name}: {result}"
            );
        }
        assert!(!matches("not.env.foo", ".env.*"));
        assert!(!matches("example.gitignore", ".gitignore"));
        assert!(!matches("process.env", ".env"));
        assert!(!matches("layer.gbr", ".g<number>"));
    }
}
