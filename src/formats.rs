//! Which files a design becomes on this computer, and which files the website can open. Trunk stores every other file
//! as well.
use crate::{
    cli::Reply,
    engine::{megabytes, set_wanted},
    error::{Error, Result},
    project::{plain, Project},
    task::Task,
    worktree::name_a_few,
};
use serde_json::json;
use std::collections::BTreeMap;
use trunk_files::{types, Back, Choices, Kind, LIGHT};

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

/// The types this person gets, and what else they can choose.
pub(crate) fn chosen(project: Option<&Project>) -> Result<Reply> {
    let now = project.map(Project::file_types).transpose()?;
    let type_of = |kind: Kind| match now.as_ref().and_then(|now| now.effective.get(kind.id())) {
        Some(id) => id.clone(),
        None => Choices::default().get(kind).to_owned(),
    };
    let mut text = String::from("Each design becomes these files on your computer. The cloud keeps one light file of it.\n\n");
    let mut kinds = Vec::new();
    for kind in Kind::ALL {
        let id = type_of(kind);
        text.push_str(&format!("{} ({kind})\n", kind.label()));
        for t in types(kind) {
            let kept = if t.back == Back::Copy {
                " Changes in it are not saved."
            } else {
                ""
            };
            text.push_str(&format!(
                "  {} {:<10} {}. {}{kept}\n",
                if t.id == id { '*' } else { ' ' },
                t.id,
                t.label,
                t.hint
            ));
        }
        let offered: Vec<_> = types(kind).iter().map(|t| json!({ "id": t.id, "label": t.label, "ending": t.ending, "hint": t.hint, "copy": t.back == Back::Copy })).collect();
        kinds.push(
            json!({ "id": kind.id(), "label": kind.label(), "chosen": id, "types": offered }),
        );
    }
    text.push_str("\nChange one with trunk formats set KIND TYPE. Add --everywhere to change it in all your projects.\n");
    let waiting = project.map(Project::waiting_models).transpose()?.flatten();
    if let Some(waiting) = &waiting {
        text.push_str(&format!(
            "\n{} here until the 3D converter is on this computer. trunk formats engine gets it ({}, once).\n",
            match waiting.models {
                1 => "One 3D model is a SolidCraft file".to_owned(),
                n => format!("{n} 3D models are SolidCraft files"),
            },
            megabytes(waiting.size)
        ));
    }
    match &now {
        Some(now) if !now.linked => text.push_str(
            "This copy is not connected to the cloud, so its designs stay as Eng Academi files.\n",
        ),
        Some(now) if now.not_sent => {
            text.push_str("Your last change is not on the website yet. The next sync sends it.\n")
        }
        _ => {}
    }
    let not_sent = now.is_some_and(|now| now.not_sent);
    Ok(Reply {
        text,
        json: json!({ "kinds": kinds, "not_sent": not_sent, "waiting_models": waiting }),
        code: 0,
    })
}

pub(crate) fn choose(
    project: &Project,
    kind: &str,
    id: &str,
    everywhere: bool,
    task: &Task,
) -> Result<Reply> {
    let kind: Kind = kind.parse().map_err(|_| {
        let known: Vec<_> = Kind::ALL.iter().map(|kind| kind.id()).collect();
        Error::usage(format!(
            "{} is not a kind of design. Choose {}.",
            plain(kind),
            known.join(", ")
        ))
    })?;
    project.choose_file_type(kind, id, everywhere, task)?;
    let chosen = types(kind)
        .iter()
        .find(|t| t.id == id)
        .expect("just accepted");
    let place = if everywhere {
        "all your projects"
    } else {
        "this project"
    };
    let how = if id == LIGHT {
        "stay Eng Academi files".to_owned()
    } else {
        format!("become: {}", chosen.label)
    };
    Ok(Reply {
        text: format!("{} in {place} now {how}.\n", kind.label()),
        json: json!({ "kind": kind.id(), "type": id, "everywhere": everywhere }),
        code: 0,
    })
}

/// Get the 3D converter now, also when a download did not work out today.
pub(crate) fn engine(project: &Project, task: &Task) -> Result<Reply> {
    let files = project.fetch_engine(task)?;
    let mut text = String::from("The 3D converter is on this computer.\n");
    if !files.is_empty() {
        text.push_str(&format!("Converted: {}.\n", name_a_few(&files)));
    }
    Ok(Reply {
        text,
        json: json!({ "converted": files }),
        code: 0,
    })
}

pub(crate) fn want_engine(wanted: bool) -> Result<Reply> {
    set_wanted(wanted)?;
    Ok(Reply::text(if wanted {
        "Trunk gets the 3D converter when a 3D model needs it.\n"
    } else {
        "Trunk does not get the 3D converter on this computer. 3D models are SolidCraft files (.sc). trunk formats engine auto changes that.\n"
    }))
}

/// What can follow `trunk formats set`: a kind, then one of its types.
pub(crate) fn choices(before: &[&str]) -> Vec<String> {
    match before {
        [] => Kind::ALL.iter().map(|kind| kind.id().to_owned()).collect(),
        [kind] => match kind.parse() {
            Ok(kind) => types(kind).iter().map(|t| t.id.to_owned()).collect(),
            Err(_) => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// What the website can open and compare: everything, or one file by its name.
pub(crate) fn known(name: Option<&str>) -> Result<String> {
    match name {
        None => {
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
        Some(name) => {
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
            let result = known(Some(&format!("sample/{}", name.to_uppercase()))).unwrap();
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
