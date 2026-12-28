//! What the one button will do, in the words that are on it.
use super::{seen::Seen, theme::Icon, words::count};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Files to commit, commits that will be new in the cloud besides that one, and commits to bring here.
    pub files: usize,
    pub push: usize,
    pub pull: usize,
    /// The branch itself is new in the cloud.
    pub new_branch: bool,
    /// Files that need a choice first.
    pub undecided: usize,
    pub merging: bool,
    pub connected: bool,
    pub read_only: bool,
}

impl Plan {
    /// `files` of the uncommitted ones are chosen, and `undecided` still need a word from the person.
    pub fn new(seen: &Seen, files: usize, undecided: usize) -> Self {
        let beside = seen.beside.as_ref();
        Self {
            files,
            push: beside.map_or(0, |b| b.push),
            pull: beside.map_or(0, |b| b.pull),
            new_branch: seen.unshared_branch(),
            undecided,
            merging: seen.merging.is_some(),
            connected: seen.linked.is_some(),
            read_only: seen.read_only(),
        }
    }

    /// Nothing differs that this account can bring or send, so the button only looks again.
    pub fn is_idle(&self) -> bool {
        let sends = !self.read_only && (self.files + self.push > 0 || self.new_branch);
        !sends && self.pull == 0 && !self.merging
    }

    pub fn icon(&self) -> Icon {
        match self {
            p if p.undecided > 0 => Icon::Warning,
            p if p.merging => Icon::Merge,
            p if !p.connected && p.files > 0 => Icon::Commit,
            p if !p.connected => Icon::Cloud,
            p if p.is_idle() => Icon::Check,
            p if p.pull == 0 => Icon::Push,
            p if p.read_only || p.files + p.push == 0 => Icon::Pull,
            _ => Icon::Refresh,
        }
    }

    pub fn label(&self) -> String {
        if self.merging {
            let finish = if self.connected && !self.read_only {
                "Finish and push"
            } else {
                "Finish"
            };
            return if self.undecided == 0 {
                finish.into()
            } else {
                "Choose what to keep".into()
            };
        }
        if self.read_only {
            // This account cannot push, so its button only brings.
            return match self.pull {
                0 => "Up to date".into(),
                n => format!("Pull {}", count(n, "commit")),
            };
        }
        if self.undecided > 0 && self.pull > 0 {
            return "Choose what to keep".into();
        }
        if !self.connected {
            return match self.files {
                0 => "Connect to the cloud".into(),
                n => format!("Commit {}", count(n, "file")),
            };
        }
        match (self.files, self.push, self.pull) {
            (0, 0, 0) if self.new_branch => "Push this branch".into(),
            (0, 0, 0) => "Up to date".into(),
            (0, push, 0) => format!("Push {}", count(push, "commit")),
            (0, 0, pull) => format!("Pull {}", count(pull, "commit")),
            (0, push, pull) => format!("Pull {pull} and push {push}"),
            (files, _, 0) => format!("Commit and push {}", count(files, "file")),
            (files, _, pull) => format!("Commit {}, pull {pull} and push", count(files, "file")),
        }
    }
}

impl Plan {
    /// What it says while that happens, until the work itself reports.
    pub fn doing(&self) -> String {
        match (self.files, self.push, self.pull) {
            (0, 0, 0) => "Looking at the cloud".into(),
            (0, push, 0) => format!("Pushing {}", count(push, "commit")),
            (0, 0, pull) => format!("Pulling {}", count(pull, "commit")),
            (0, ..) => "Pulling and pushing".into(),
            (files, _, 0) => format!("Pushing {}", count(files, "file")),
            _ => "Committing, pulling and pushing".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_says_what_it_will_do() {
        let plan = |files, push, pull| Plan {
            files,
            push,
            pull,
            connected: true,
            ..Plan::default()
        };
        for (plan, words, icon) in [
            (plan(0, 0, 0), "Up to date", Icon::Check),
            (plan(0, 2, 0), "Push 2 commits", Icon::Push),
            (plan(0, 0, 1), "Pull 1 commit", Icon::Pull),
            (plan(3, 0, 0), "Commit and push 3 files", Icon::Push),
            (plan(1, 2, 0), "Commit and push 1 file", Icon::Push),
            (plan(0, 2, 1), "Pull 1 and push 2", Icon::Refresh),
            (
                plan(3, 1, 2),
                "Commit 3 files, pull 2 and push",
                Icon::Refresh,
            ),
            (
                Plan {
                    new_branch: true,
                    ..plan(0, 0, 0)
                },
                "Push this branch",
                Icon::Push,
            ),
            (
                Plan {
                    undecided: 1,
                    ..plan(1, 0, 1)
                },
                "Choose what to keep",
                Icon::Warning,
            ),
            (
                Plan {
                    undecided: 1,
                    merging: true,
                    ..plan(0, 1, 1)
                },
                "Choose what to keep",
                Icon::Warning,
            ),
            (
                Plan {
                    merging: true,
                    ..plan(0, 1, 1)
                },
                "Finish and push",
                Icon::Merge,
            ),
            (
                Plan {
                    read_only: true,
                    ..plan(2, 1, 3)
                },
                "Pull 3 commits",
                Icon::Pull,
            ),
            (
                Plan {
                    read_only: true,
                    ..plan(2, 1, 0)
                },
                "Up to date",
                Icon::Check,
            ),
            (
                Plan {
                    connected: false,
                    ..plan(2, 0, 0)
                },
                "Commit 2 files",
                Icon::Commit,
            ),
            (
                Plan {
                    connected: false,
                    ..plan(0, 0, 0)
                },
                "Connect to the cloud",
                Icon::Cloud,
            ),
        ] {
            assert_eq!(
                (plan.label().as_str(), plan.icon()),
                (words, icon),
                "{plan:?}"
            );
        }
    }
}
