//! What changed in ordinary files, in words. The library says it for designs. Both versions have to be read for it, so the
//! list shows first and the words follow.
use super::{
    background::Load,
    seen::{Item, Seen, State},
};
use eframe::egui;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};
use trunk::{
    cloud::{Changed, Which},
    Error, Project,
};
use trunk_viewer::view::{File, View};

/// The file, what both sides had before, and what one side has now.
type Key = (PathBuf, Option<String>, String);

/// How many sentences are kept before all of them are forgotten and asked for again.
const KEPT: usize = 4_000;
/// Larger files are compared when somebody opens them.
pub const READ: u64 = 6 * 1024 * 1024;
/// After this time the words that are there show, and the next round goes on with the rest.
const ROUND: Duration = Duration::from_millis(600);

#[derive(Default)]
pub struct Sayings {
    known: HashMap<Key, Vec<String>>,
    load: Load<Vec<(Key, Vec<String>)>>,
}

struct Question {
    key: Key,
    before: Which,
    after: Which,
}

impl Sayings {
    /// Put the words that are known into the list, and look for the rest.
    pub fn follow(&mut self, ctx: &egui::Context, root: &Path, seen: &mut Arc<Seen>, new: bool) {
        let answer = self.load.take();
        if let Some(Ok(words)) = &answer {
            if self.known.len() > KEPT {
                self.known.clear();
            }
            self.known.extend(words.iter().cloned());
        }
        if new || answer.is_some() {
            self.fill(seen);
        }
        if self.load.running() || !(new || answer.is_some()) {
            return;
        }
        let questions: Vec<Question> = questions(seen)
            .filter(|q| !self.known.contains_key(&q.key))
            .collect();
        if questions.is_empty() {
            return;
        }
        let root = root.to_owned();
        self.load.start(ctx, move || {
            let started = Instant::now();
            let project = Project::open(&root).ok();
            let mut words = Vec::new();
            for question in questions {
                words.push((
                    question.key.clone(),
                    project
                        .as_ref()
                        .and_then(|p| answer_to(p, &question).ok())
                        .unwrap_or_default(),
                ));
                if started.elapsed() > ROUND {
                    break;
                }
            }
            words
        });
    }

    fn fill(&self, seen: &mut Arc<Seen>) {
        let words: Vec<[Option<&Vec<String>>; 2]> = seen
            .files
            .iter()
            .map(|file| {
                sides(seen.base(), file).map(|q| {
                    q.and_then(|q| self.known.get(&q.key))
                        .filter(|w| !w.is_empty())
                })
            })
            .collect();
        if words.iter().flatten().all(Option::is_none) {
            return;
        }
        for (file, [here, cloud]) in Arc::make_mut(seen).files.iter_mut().zip(words) {
            if let Some(here) = here {
                file.words_here.clone_from(here);
            }
            if let Some(cloud) = cloud {
                file.words_cloud.clone_from(cloud);
            }
        }
    }
}

fn questions(seen: &Seen) -> impl Iterator<Item = Question> + '_ {
    seen.files
        .iter()
        .flat_map(|file| sides(seen.base(), file))
        .flatten()
}

/// What to find out about the version here and the one in the cloud.
fn sides(base: Option<&str>, file: &Item) -> [Option<Question>; 2] {
    let ask = |changed: bool, state: State, contents: &Option<String>, after| {
        let before = if base.is_some() {
            Which::Before
        } else {
            Which::Committed
        };
        let key = (
            file.path.clone(),
            base.map(str::to_owned),
            contents.clone()?,
        );
        (changed && state == State::Edited && file.design.is_none() && file.size <= READ)
            .then_some(Question { key, before, after })
    };
    [
        ask(
            file.changed != Changed::Cloud,
            file.here,
            &file.contents[0],
            Which::Working,
        ),
        ask(
            file.changed != Changed::Here,
            file.cloud,
            &file.contents[1],
            Which::Cloud,
        ),
    ]
}

fn answer_to(project: &Project, question: &Question) -> Result<Vec<String>, Error> {
    let path = &question.key.0;
    let get = |which| project.contents(path, which);
    Ok(say(
        &path.to_string_lossy(),
        [get(question.before)?, get(question.after)?],
    ))
}

/// What changed between two versions of a file. Empty when there is only one, and when nobody can tell.
pub fn say(name: &str, sides: [Option<Vec<u8>>; 2]) -> Vec<String> {
    let [Some(before), Some(after)] = sides else {
        return Vec::new();
    };
    let file = |bytes| Some(File { name, bytes });
    View::new(file(&before), file(&after)).says()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_files_are_asked_about_and_designs_are_not() {
        let item = |design: Option<&str>| Item {
            path: "firmware/a.c".into(),
            design: design.map(str::to_owned),
            changed: Changed::Both,
            uncommitted: true,
            here: State::Edited,
            cloud: State::Deleted,
            combines: false,
            words_here: Vec::new(),
            words_cloud: Vec::new(),
            author: None,
            date: None,
            commit: None,
            contents: [Some("1".into()), None],
            size: 1_000,
        };
        let [here, cloud] = sides(Some("base"), &item(None));
        assert_eq!(
            here.unwrap().key,
            ("firmware/a.c".into(), Some("base".into()), "1".into())
        );
        assert!(cloud.is_none(), "a deleted file has no changes");
        assert!(sides(Some("base"), &item(Some("a.easim.json")))
            .iter()
            .all(Option::is_none));
        assert!(
            sides(
                Some("base"),
                &Item {
                    size: READ + 1,
                    ..item(None)
                }
            )
            .iter()
            .all(Option::is_none),
            "a huge file is not read for a few words"
        );
        // A folder that is not connected is compared with its last commit.
        assert_eq!(
            sides(None, &item(None))[0].as_ref().unwrap().before,
            Which::Committed
        );
    }

    #[test]
    fn a_new_file_says_nothing() {
        assert!(say("a.c", [None, Some(b"one".to_vec())]).is_empty());
        assert_eq!(
            say("a.c", [Some(b"one\n".to_vec()), Some(b"two\n".to_vec())]),
            ["1 line changed"]
        );
    }
}
