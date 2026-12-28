//! Taking back the last revision while nobody else has it, and reversing one that others may have.
use crate::{
    error::{Error, Result},
    history::{ChangedFile, Revision},
    project::{subject, Project, HEADS, SHARED},
    task::Task,
    worktree::{name_a_few, path_of, HOOKS},
};
use git2::{Commit, MergeOptions, Oid, Tree};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Serialize)]
pub struct Undone {
    pub branch: String,
    /// The revision that was taken back. `trunk show` finds it until Git clears it away.
    pub commit: String,
    pub subject: String,
    /// Its changes are in the files and not committed. After a merge the files are as they were before it.
    pub kept: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Reversed {
    pub reversed: String,
    pub subject: String,
    /// The new revision, and what it changed.
    pub commit: String,
    pub files: Vec<ChangedFile>,
}

impl Project {
    /// Take back the last revision of this branch, as long as the shared project does not have it.
    pub fn undo(&self, task: &Task) -> Result<Undone> {
        let _lock = self.lock()?;
        self.not_merging()?;
        let branch = self.on_branch()?;
        let reference = format!("{HEADS}{branch}");
        let last = self
            .head()?
            .ok_or("There is no revision on this branch yet, so there is nothing to take back.")?;
        let shared: Vec<Oid> = self.names(SHARED)?.into_iter().map(|(_, id)| id).collect();
        if self.missing_from(last.id(), &shared)? == 0 {
            return Err(Error::conflict("The last revision is on the project already, so others may have it. trunk revert HEAD makes a new revision that reverses it.", Vec::new()));
        }
        let reason = format!("undo: {}", last.id());
        let kept = last.parent_count() < 2;
        match last.parent(0) {
            Err(_) => self.repo.find_reference(&reference)?.delete()?,
            Ok(before) if kept => self.point(&reference, before.id(), &reason)?,
            Ok(before) => {
                self.require_clean("take back a merge")?;
                self.advance(&reference, &before, &reason, task)?;
            }
        }
        Ok(Undone {
            branch,
            commit: last.id().to_string(),
            subject: subject(&last),
            kept,
        })
    }

    /// The revision that `undo` would take back now. None when there is none, or when that needs something first.
    pub fn can_undo(&self) -> Result<Option<Revision>> {
        let (Some(last), Some(_)) = (self.head()?, self.current_branch()?) else {
            return Ok(None);
        };
        let shared: Vec<Oid> = self.names(SHARED)?.into_iter().map(|(_, id)| id).collect();
        let blocked = self.is_merging()
            || self.missing_from(last.id(), &shared)? == 0
            || last.parent_count() > 1 && !self.files(false)?.is_empty();
        if blocked {
            return Ok(None);
        }
        Ok(self.log(None, 1)?.pop())
    }

    /// Make a new revision that reverses an earlier one. What later revisions changed elsewhere stays.
    pub fn revert(&self, revision: &str, task: &Task) -> Result<Reversed> {
        let _lock = self.lock()?;
        self.not_merging()?;
        let reference = format!("{HEADS}{}", self.on_branch()?);
        let old = self.revision(revision)?;
        self.require_clean("reverse a revision")?;
        let ours = self.head()?.expect("there is a revision to reverse");
        let before = match old.parent(0) {
            Ok(parent) => parent.tree()?,
            Err(_) => {
                let nothing = self.repo.treebuilder(None)?.write()?;
                self.repo.find_tree(nothing)?
            }
        };
        let (after, now) = (old.tree()?, ours.tree()?);
        let options = MergeOptions::new();
        let mut combined = self
            .repo
            .merge_trees(&after, &now, &before, Some(&options))?;
        let both = self.changed_since(&after, &now, &before)?;
        self.merge_designs(&mut combined, &after, &now, &before, &both)?;
        let (id, title) = (old.id().to_string(), subject(&old));
        if combined.has_conflicts() {
            let mut open = BTreeSet::new();
            for conflict in combined.conflicts()? {
                let conflict = conflict?;
                let side = conflict.our.or(conflict.their).or(conflict.ancestor);
                open.extend(side.map(|entry| path_of(&entry.path)));
            }
            let changed = self.names_here(&open.into_iter().collect::<Vec<_>>(), Some(&now));
            return Err(Error::conflict(format!("Later revisions changed {} too, so {} cannot be reversed by itself. Nothing was changed. trunk restore --source {}~1 -- FILE brings back one file as it was before.", name_a_few(&changed), self.short(&id), self.short(&id)), changed));
        }
        let tree = self.repo.find_tree(combined.write_tree_to(&self.repo)?)?;
        if tree.id() == now.id() {
            return Err("Nothing of that revision is left, so there is nothing to reverse.".into());
        }
        let message = format!("Reverse \"{title}\"\n\nThis reverses revision {id}.");
        let made = self.save_and_move(&reference, &ours, &tree, &message, task)?;
        let (_, files) = self.show(&made.to_string())?;
        Ok(Reversed {
            reversed: id,
            subject: title,
            commit: made.to_string(),
            files,
        })
    }

    /// Record `tree` after `ours`, with the files. When a hook refuses, everything is as it was.
    fn save_and_move(
        &self,
        reference: &str,
        ours: &Commit,
        tree: &Tree,
        message: &str,
        task: &Task,
    ) -> Result<Oid> {
        let (author, committer) = (self.author("author")?, self.author("committer")?);
        let text = git2::message_prettify(message, None)?;
        let made = self
            .repo
            .commit(None, &author, &committer, &text, tree, &[ours])?;
        let made = self.repo.find_commit(made)?;
        let reason = format!("revert: {}", subject(&made));
        self.advance(reference, &made, &reason, task)?;
        if self.committing_needs_git(&HOOKS)?.is_none() {
            return Ok(made.id());
        }
        // Git runs its hooks and signs. The files are in place, so only the revision is made anew.
        self.point(reference, ours.id(), &reason)?;
        match self.record(message) {
            Ok(done) => Ok(Oid::from_str(&done.commit)?),
            Err(refused) => {
                self.point(reference, made.id(), &reason)?;
                self.advance(reference, ours, &reason, &Task::quiet())?;
                Err(refused)
            }
        }
    }

    /// Let a branch end at another revision. Neither the index nor the files change.
    fn point(&self, reference: &str, to: Oid, reason: &str) -> Result<()> {
        self.repo.reference(reference, to, true, reason)?;
        Ok(())
    }
}
