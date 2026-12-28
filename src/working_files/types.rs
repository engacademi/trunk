//! Which files a person gets for each kind of design.
use super::*;

impl Project {
    /// The types this person gets for designs here.
    pub fn file_types(&self) -> Result<FileTypes> {
        let state = self.link()?.map(|url| self.state(&url)).unwrap_or_default();
        let chosen = state
            .file_types
            .unwrap_or_else(|| self.ledger().choices.clone());
        let mut here: BTreeSet<trunk_files::Kind> = BTreeSet::new();
        for entry in self.repo.index()?.iter() {
            here.extend(std::str::from_utf8(&entry.path).map_or(&[][..], trunk_files::holds));
        }
        Ok(FileTypes {
            present: here.iter().map(|kind| kind.id()).collect(),
            linked: self.converts(),
            effective: trunk_files::Kind::ALL
                .iter()
                .map(|kind| (kind.id(), chosen.get(*kind).to_owned()))
                .collect(),
            not_sent: !state.types_to_send.is_empty(),
        })
    }

    /// Choose what designs of one kind become on this computer. It applies here at once, and the next sync tells the
    /// website. `everywhere` makes it the choice for all of this person's projects.
    pub fn choose_file_type(
        &self,
        kind: trunk_files::Kind,
        id: &str,
        everywhere: bool,
        task: &Task,
    ) -> Result<()> {
        let _lock = self.lock()?;
        self.not_merging()?;
        let url = self.link()?.ok_or("This copy is not connected to a project on Eng Academi, so its designs stay as they are. Connect it with trunk link PROJECT.")?;
        let mut choices = self
            .state(&url)
            .file_types
            .unwrap_or_else(|| self.ledger().choices.clone());
        choices.set(kind, id).map_err(Error::usage)?;
        self.choose_files(choices.clone(), task)?;
        let _sync = self.sync_lock()?;
        let mut state = self.state(&url);
        state.file_types = Some(choices);
        match state
            .types_to_send
            .last_mut()
            .filter(|last| last.everywhere == everywhere)
        {
            Some(last) => drop(last.types.insert(kind.id().into(), id.into())),
            None => state.types_to_send.push(TypesToSend {
                types: BTreeMap::from([(kind.id().into(), id.into())]),
                everywhere,
            }),
        }
        self.save_state(&state)
    }

    /// Take over the types this person picked on the website, as the last look at the cloud reported them.
    pub(super) fn take_chosen_types(&self, task: &Task) -> Result<()> {
        let Some(url) = self.link()? else {
            return Ok(());
        };
        let Some(chosen) = self.state(&url).file_types else {
            return Ok(());
        };
        match self.choose_files(chosen, task) {
            // The files keep their present types until the edits in them are committed.
            Err(e) if e.kind() == crate::Kind::Conflict => Ok(()),
            done => done,
        }
    }

    /// Change which files designs become here, and write them again.
    pub(crate) fn choose_files(&self, choices: Choices, task: &Task) -> Result<()> {
        let mut ledger = Ledger::clone(&self.ledger());
        if trunk_files::Kind::ALL
            .iter()
            .all(|kind| ledger.choices.get(*kind) == choices.get(*kind))
        {
            return Ok(());
        }
        let mut index = self.repo.index()?;
        let (mut list, mut edited) = (Vec::new(), Vec::new());
        for (master, design) in &ledger.designs {
            // An edit can only be read back with the types it was made in.
            if design.shows != design.index
                || self.holds_work(&ledger, master, design, &design.index)?
            {
                edited.push(plain(design.files.first().map_or(master, |f| &f.path)));
            }
            list.push((master.clone(), design.index.clone()));
        }
        if !edited.is_empty() {
            return Err(Error::conflict(format!("You changed {} and have not committed it. Run trunk commit -m TEXT first, then the files can change their type.", name_a_few(&edited)), edited));
        }
        ledger.choices = choices;
        self.put(&mut ledger, &index, &list, false, task)?;
        self.save_ledger(&mut ledger)?;
        self.mark(&ledger, &mut index)
    }
}
