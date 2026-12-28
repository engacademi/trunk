//! Putting whole files together: from files in the folder and ones that left it, from boxes on this computer, and from
//! the cloud for the rest. A file only counts once all of it was compared with its card.
use super::{cloud::Cloud, *};
use std::{
    fs::File,
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        Mutex,
    },
    thread::{available_parallelism, scope},
};
use trunk_large::join::{read_at, Part};

/// Files that are put together at the same time. Each is open all the while, and few systems allow more than 256.
const AT_ONCE: usize = 32;
/// A file that Trunk writes gets a time that is a little older. See `wait_out_second`.
const BEFORE: Duration = Duration::from_secs(2);
/// More than these bytes at a time only for a file that is larger by itself.
const TOGETHER: u64 = 2_000_000_000;

/// One piece on its way: where it is stored, and where it goes.
#[derive(Clone, Copy, Debug)]
pub(super) struct Job {
    pub in_box: Id,
    pub offset: u32,
    pub stored: u32,
    pub part: usize,
    pub piece: usize,
}

/// Pieces that whole files on this computer have.
struct Near {
    files: Vec<PathBuf>,
    pieces: HashMap<Id, (usize, u64)>,
}

/// How far the whole work is, of which one group of files is a part: bytes that come over the network, and bytes of files.
#[derive(Clone, Copy, Default)]
struct Way {
    received: u64,
    joined: u64,
}

impl Way {
    /// What these files need at most, when nothing of them has arrived yet.
    fn of<'p>(plans: impl IntoIterator<Item = &'p Plan>, near: &Near, store: &Store) -> Self {
        let mut way = Self::default();
        for plan in plans {
            let here: Vec<bool> = plan.boxes.iter().map(|id| store.has_box(*id)).collect();
            let far = plan.pieces.iter().filter(|piece| {
                !here[piece.in_box as usize] && !near.pieces.contains_key(&piece.id)
            });
            way.received += far.map(|piece| u64::from(piece.stored)).sum::<u64>();
            way.joined += plan.card.size;
        }
        way
    }
}

/// The first thing that went wrong. Everybody else stops then.
#[derive(Default)]
pub(super) struct Trouble {
    pub any: AtomicBool,
    first: Mutex<Option<Error>>,
}

impl Trouble {
    pub fn is(&self, error: Error) {
        self.first.lock().unwrap().get_or_insert(error);
        self.any.store(true, Ordering::Relaxed);
    }
    fn result(self) -> Result<()> {
        self.first.into_inner().unwrap().map_or(Ok(()), Err)
    }
}

impl Project {
    /// A file that waits in the store, when it is complete and nobody changed it since.
    pub(super) fn whole(&self, record: &Record, card: Card) -> Result<Option<PathBuf>> {
        let path = self.store().file(card.id);
        let Ok(meta) = path.metadata() else {
            return Ok(None);
        };
        let known = self.gathered.borrow().get(&card.id) == Some(&stamp(&meta));
        if known || record.vouches_for(card.id, &meta) {
            return Ok(Some(path));
        }
        if meta.len() == card.size && hash(&path)? == card.id {
            self.gathered.borrow_mut().insert(card.id, stamp(&meta));
            return Ok(Some(path));
        }
        fs::remove_file(&path)?; // a program was still writing to it when it left the folder
        Ok(None)
    }

    /// Put these files together as far as this computer has all their pieces.
    pub(super) fn gather_here(&self, record: &Record, cards: &[Card], task: &Task) -> Result<()> {
        self.gather(record, cards, None, task)
    }

    /// The same, and get what is missing from the cloud.
    pub(super) fn gather(
        &self,
        record: &Record,
        cards: &[Card],
        cloud: Option<&Cloud>,
        task: &Task,
    ) -> Result<()> {
        let store = self.store();
        let (mut wanted, mut seen) = (Vec::new(), HashSet::new());
        for card in cards {
            if seen.insert(card.id) && self.whole(record, *card)?.is_none() {
                wanted.push(*card);
            }
        }
        if wanted.is_empty() {
            return Ok(());
        }
        let mut plans = Vec::new();
        let mut unknown = Vec::new();
        for card in wanted {
            match store.plan(card) {
                Some((plan, _)) => plans.push(plan),
                None => unknown.push(card),
            }
        }
        if let Some(cloud) = cloud {
            plans.extend(cloud.plans(&store, &unknown)?);
        }
        let near = self.near(record, &plans)?;
        if cloud.is_none() {
            // Without the cloud, a file that lacks one piece is not begun at all.
            let boxes: HashSet<Id> = plans
                .iter()
                .flat_map(|plan| &plan.boxes)
                .copied()
                .filter(|id| store.has_box(*id))
                .collect();
            plans.retain(|plan| {
                plan.pieces.iter().all(|piece| {
                    near.pieces.contains_key(&piece.id)
                        || boxes.contains(&plan.boxes[piece.in_box as usize])
                })
            });
        }
        self.make_sure_of_room(&plans, &near)?;
        let total = Way::of(&plans, &near, &store);
        let mut before = Way::default();
        let mut rest = plans.as_slice();
        while !rest.is_empty() {
            let mut size = 0;
            let fits = |plan: &&Plan| {
                size += plan.card.size;
                size <= TOGETHER
            };
            let count = rest.iter().take(AT_ONCE).take_while(fits).count().max(1);
            let (some, after) = rest.split_at(count);
            let group = Way::of(some, &near, &store);
            self.gather_some(some, &near, cloud, [before, group, total], task)?;
            before.received += group.received;
            before.joined += group.joined;
            rest = after;
        }
        Ok(())
    }

    /// Say at once when the disk cannot hold these files, and not after an hour of downloading.
    fn make_sure_of_room(&self, plans: &[Plan], near: &Near) -> Result<()> {
        let mut needed: u64 = plans.iter().map(Plan::room).sum();
        for plan in plans {
            // What an interrupted download has written already.
            let part = self.store().part(plan.card.id)?.metadata();
            needed = needed.saturating_sub(part.map_or(0, |part| on_disk(&part)));
        }
        let Some(mut room) = trunk_large::room(self.repo.commondir()) else {
            return Ok(());
        };
        if room < needed {
            // Older versions make room when that is enough, but not what these files are made of.
            let store = self.store();
            let boxes = plans.iter().flat_map(|plan| &plan.boxes);
            let boxes = boxes.map(|id| store.sent_box(*id));
            let keep = boxes.chain(near.files.iter().cloned()).collect();
            if room + store.could_free(&keep) >= needed {
                room += store.make_room(needed - room, &keep)?;
            }
        }
        match room < needed {
            true => Err(format!("The large files need {}, and this disk has {} left. Free some space and try again, or leave them in the cloud with trunk clone --without-large.", size(needed), size(room)).into()),
            false => Ok(()),
        }
    }

    /// Whole files with pieces that these plans need.
    fn near(&self, record: &Record, plans: &[Plan]) -> Result<Near> {
        let store = self.store();
        let mut needed: HashSet<Id> = plans
            .iter()
            .flat_map(|plan| &plan.pieces)
            .map(|piece| piece.id)
            .collect();
        let mut near = Near {
            files: Vec::new(),
            pieces: HashMap::new(),
        };
        let aside = store.files().into_iter().map(|id| (store.file(id), id));
        for (path, id) in record.known(self.root()).into_iter().chain(aside) {
            let Ok(meta) = path.metadata() else { continue };
            let Some((plan, _)) = store.plan(Card {
                id,
                size: meta.len(),
            }) else {
                continue;
            };
            let mut at = 0;
            let mut found = Vec::new();
            for piece in &plan.pieces {
                if needed.remove(&piece.id) {
                    found.push((piece.id, at));
                }
                at += u64::from(piece.length);
            }
            if found.is_empty() {
                continue;
            }
            let number = near.files.len();
            near.files.push(path);
            near.pieces
                .extend(found.into_iter().map(|(piece, at)| (piece, (number, at))));
        }
        Ok(near)
    }

    fn gather_some(
        &self,
        plans: &[Plan],
        near: &Near,
        cloud: Option<&Cloud>,
        way: [Way; 3],
        task: &Task,
    ) -> Result<()> {
        let store = self.store();
        let on = |_| !task.is_cancelled();
        let open = |plan: &Plan| {
            let path = store.part(plan.card.id)?;
            Part::open(&path, plan.clone(), &on).map_err(|e| problem(e, None))
        };
        let parts = plans.iter().map(open).collect::<Result<Vec<_>>>()?;
        let mut wrong: Vec<usize> = (0..parts.len()).collect();
        // The second time only pieces from boxes count: a file in the folder was not what it seemed.
        for near in [Some(near), None] {
            let filled = self.fill_parts(&parts, &wrong, near, cloud, way, task);
            if filled.as_ref().is_err_and(Error::is_full_disk) {
                // Nobody is helped by a full disk. What was brought can be brought again.
                for part in &parts {
                    fs::remove_file(store.part(part.plan().card.id)?).ok();
                }
            }
            wrong = filled?;
            if wrong.is_empty() {
                break;
            }
            for &part in &wrong {
                parts[part].doubt(&on).map_err(|e| problem(e, None))?;
            }
        }
        for (number, part) in parts.into_iter().enumerate() {
            let card = part.plan().card;
            let path = store.part(card.id)?;
            drop(part);
            if wrong.contains(&number) {
                fs::remove_file(path)?;
                continue;
            }
            let whole = store.file_to_be(card.id)?;
            let file = File::options().write(true).open(&path)?;
            file.set_modified(std::time::SystemTime::now() - BEFORE)?;
            drop(file);
            fs::rename(path, &whole)?;
            self.gathered
                .borrow_mut()
                .insert(card.id, stamp(&whole.metadata()?));
        }
        match wrong.is_empty() {
            true => Ok(()),
            false => Err(problem(trunk_large::Error::Damaged, None)),
        }
    }

    /// Bring what these files lack, and tell which of them did not become what their card says.
    fn fill_parts(
        &self,
        parts: &[Part],
        numbers: &[usize],
        near: Option<&Near>,
        cloud: Option<&Cloud>,
        [before, group, whole]: [Way; 3],
        task: &Task,
    ) -> Result<Vec<usize>> {
        let store = self.store();
        // Pieces that follow each other in both files are copied at once: part, pieces, file, and where they begin there.
        let mut copies: Vec<(usize, std::ops::Range<usize>, usize, u64)> = Vec::new();
        let (mut here, mut far) = (Vec::new(), Vec::new());
        for &part in numbers {
            let plan = parts[part].plan();
            let local: Vec<bool> = plan.boxes.iter().map(|id| store.has_box(*id)).collect();
            for n in parts[part].missing() {
                let piece = &plan.pieces[n];
                if let Some(&(file, at)) = near.and_then(|near| near.pieces.get(&piece.id)) {
                    match copies.last_mut() {
                        Some((last, pieces, from, start))
                            if (*last, pieces.end, *from) == (part, n, file)
                                && *start
                                    + (parts[part].start(n) - parts[part].start(pieces.start))
                                    == at =>
                        {
                            pieces.end += 1;
                        }
                        _ => copies.push((part, n..n + 1, file, at)),
                    }
                    continue;
                }
                let job = Job {
                    in_box: plan.boxes[piece.in_box as usize],
                    offset: piece.offset,
                    stored: piece.stored,
                    part,
                    piece: n,
                };
                if local[piece.in_box as usize] {
                    &mut here
                } else {
                    &mut far
                }
                .push(job);
            }
        }
        if !far.is_empty() && cloud.is_none() {
            return Err(problem(trunk_large::Error::Damaged, None));
        }
        let (joined, trouble) = (AtomicU64::new(before.joined), Trouble::default());
        // What comes over the network takes longer than anything else. Its progress is the one to show.
        let receiving = AtomicBool::new(!far.is_empty());
        let goes_on = |_: u64| !task.is_cancelled() && !trouble.any.load(Ordering::Relaxed);
        let report = |bytes: u64| {
            let done = joined.fetch_add(bytes, Ordering::Relaxed) + bytes;
            if !receiving.load(Ordering::Relaxed) {
                task.step(Stage::Joining, done.min(whole.joined), whole.joined);
            }
            goes_on(bytes)
        };
        let cores = available_parallelism().map_or(1, |n| n.get());
        let (next_copy, next_job, next_part) = (
            AtomicUsize::new(0),
            AtomicUsize::new(0),
            AtomicUsize::new(0),
        );
        let wrong = Mutex::new(Vec::new());
        let check = |result: Result<()>| {
            if let Err(error) = result {
                trouble.is(error);
                numbers.iter().for_each(|&n| parts[n].stop());
            }
        };
        scope(|scope| {
            for _ in 0..cores.min(numbers.len()) {
                scope.spawn(|| {
                    while let Some(&n) = numbers.get(next_part.fetch_add(1, Ordering::Relaxed)) {
                        let done = parts[n].follow(&report).and_then(|right| {
                            if right {
                                parts[n].sync()?;
                            } else {
                                wrong.lock().unwrap().push(n);
                            }
                            Ok(())
                        });
                        match done {
                            Err(trunk_large::Error::Stopped) => return,
                            done => check(done.map_err(|e| problem(e, None))),
                        }
                    }
                });
            }
            for _ in 0..cores {
                scope.spawn(|| {
                    let copy = || -> Result<()> {
                        while let Some((part, pieces, file, at)) =
                            copies.get(next_copy.fetch_add(1, Ordering::Relaxed))
                        {
                            let file = File::open(&near.expect("has these pieces").files[*file])?;
                            parts[*part]
                                .copy(pieces.clone(), &file, *at, &goes_on)
                                .map_err(|e| problem(e, None))?;
                        }
                        let mut press = Press::new()?;
                        while let Some(job) = here.get(next_job.fetch_add(1, Ordering::Relaxed)) {
                            let file = store.open_box(job.in_box).ok_or(
                                "A box of a large file is gone from this computer. Try again.",
                            )?;
                            let mut stored = vec![0; job.stored as usize];
                            read_at(&file, &mut stored, job.offset.into())?;
                            parts[job.part]
                                .put(job.piece, &stored, &mut press)
                                .map_err(|e| problem(e, None))?;
                            if !goes_on(0) {
                                return Err(problem(trunk_large::Error::Stopped, None));
                            }
                        }
                        Ok(())
                    };
                    check(copy());
                });
            }
            if let Some(cloud) = cloud.filter(|_| !far.is_empty()) {
                // What an interrupted download brought counts as received.
                let left: u64 = far.iter().map(|job| u64::from(job.stored)).sum();
                let done = before.received + group.received.saturating_sub(left);
                check(cloud.fetch(&far, parts, (done, whole.received), &trouble));
                receiving.store(false, Ordering::Relaxed);
            }
        });
        trouble.result()?;
        Ok(wrong.into_inner().unwrap())
    }
}

/// The room that a file takes, which is less than its size while it still has holes.
fn on_disk(meta: &fs::Metadata) -> u64 {
    #[cfg(unix)]
    return std::os::unix::fs::MetadataExt::blocks(meta) * 512;
    #[cfg(not(unix))]
    return if meta.len() > 0 { u64::MAX } else { 0 };
}

pub(super) fn hash(path: &Path) -> Result<Id> {
    use std::io::Read;
    let mut file = File::open(path)?;
    let (mut sum, mut buffer) = (trunk_large::Hasher::new(), vec![0; 1 << 20]);
    loop {
        match file.read(&mut buffer)? {
            0 => return Ok(sum.end()),
            some => sum.add(&buffer[..some]),
        }
    }
}
