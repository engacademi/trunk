//! Filling boxes. Files are read once, and their pieces hashed and compressed on every core. Pieces that are known
//! already are only named.
use crate::{
    boxes::{Made, Writer},
    cut::{cut, MOST},
    times::timed,
    Card, Error, Hasher, Id, Piece, Plan, Press, Report, Result,
};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    fs::File,
    io::{self, ErrorKind, Read},
    mem,
    ops::{Deref, Range},
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{sync_channel, Receiver, SyncSender},
        Arc, Mutex,
    },
    thread::{available_parallelism, scope, sleep, Scope, ScopedJoinHandle},
    time::Duration,
};

/// Where a piece, or a plan, is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place {
    pub in_box: Id,
    pub offset: u32,
    pub stored: u32,
}

/// Pieces that do not have to be stored again.
pub type Known = HashMap<Id, Place>;

/// One file in boxes.
#[derive(Clone, Debug)]
pub struct Filled {
    pub plan: Plan,
    /// Where the plan itself is.
    pub at: Place,
    /// How many bytes of the file no known piece had.
    pub fresh: u64,
}

/// What went wrong, and with which of the files when it was one of them.
pub type Failure = (Option<usize>, Error);

/// `Press::pack`, or what a test puts in its place.
type Pack<'a> = &'a (dyn Fn(&mut Press, &[u8]) -> io::Result<Option<Vec<u8>>> + Sync);

/// How many threads compress. One thread reads and cuts, and it does not have work for more of them.
const PRESSES: usize = 8;
/// How many boxes may get their names while the next one is filled, each in a thread of its own.
const CLOSING: usize = 3;
/// How many pieces may be done before the one that is written next. A thread that the system leaves waiting would let the
/// others pile up everything that comes after its piece.
const AHEAD: usize = 64;
/// How much of a file is read at once.
const READ: usize = 2 * MOST;

/// A stretch of a file. Its pieces are hashed, compressed and written from here and not copied for that, and after the last
/// of them the memory takes the next stretch.
struct Block {
    memory: Vec<u8>,
    back: SyncSender<Vec<u8>>,
}

impl Drop for Block {
    fn drop(&mut self) {
        let _ = self.back.try_send(mem::take(&mut self.memory));
    }
}

/// Some of the bytes of a block.
struct Bytes {
    block: Arc<Block>,
    range: Range<usize>,
}

impl Deref for Bytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.block.memory[self.range.clone()]
    }
}

struct Job {
    number: usize,
    file: usize,
    contents: Bytes,
}

struct Pressed {
    file: usize,
    id: Id,
    length: usize,
    stored: Stored,
}

/// What a box gets of a piece.
enum Stored {
    /// Nothing, because the piece is known.
    Known,
    Packed(Vec<u8>),
    /// The piece as it is, because it does not get shorter.
    Whole(Bytes),
}

/// Put these files into new boxes in `folder`. A plan names boxes by their contents, so the plans are in the last ones.
pub fn fill(
    files: &[&Path],
    folder: &Path,
    known: &Known,
    report: Report,
) -> std::result::Result<(Vec<Filled>, Vec<Made>), Failure> {
    fill_with(files, folder, known, report, &Press::pack)
}

fn fill_with(
    files: &[&Path],
    folder: &Path,
    known: &Known,
    report: Report,
    pack: Pack,
) -> std::result::Result<(Vec<Filled>, Vec<Made>), Failure> {
    let cores = available_parallelism().map_or(1, |n| n.get()).min(PRESSES);
    let blocks = cores + 4; // for reading, hashing and writing, while every press has one
    scope(|threads| {
        let (to_hash, hashing) = sync_channel(blocks);
        let (to_press, pressing) = sync_channel(cores * 2);
        let (to_write, writing) = sync_channel(cores * 2);
        let reading = threads.spawn(move || read(files, blocks, &to_hash, &to_press));
        let hashed = threads.spawn(move || hash(hashing));
        let pressing = Arc::new(Mutex::new(pressing));
        let next = Arc::new(AtomicUsize::new(0));
        let mut presses = Vec::new();
        for _ in 0..cores {
            let (jobs, next, done) = (pressing.clone(), next.clone(), to_write.clone());
            presses.push(threads.spawn(move || press(&jobs, &next, known, pack, &done)));
        }
        // When all threads that take jobs have ended, whoever gives them has to notice.
        drop((pressing, to_write));
        let mut shelf = Shelf::new(folder, threads, files.len());
        let written = write(writing, &next, known, &mut shelf, report);
        next.store(usize::MAX - AHEAD, Ordering::Relaxed); // nobody waits for a piece that is not written any more
        let read = reading.join().expect("reading does not panic");
        let cards = hashed.join().expect("hashing does not panic");
        for press in presses {
            press.join().expect("compressing does not panic");
        }
        read.map_err(|(file, error)| (Some(file), error))?;
        written.map_err(|error| (None, error))?;
        shelf.finish(cards).map_err(|error| (None, error))
    })
}

fn read(
    files: &[&Path],
    blocks: usize,
    to_hash: &SyncSender<Option<Bytes>>,
    to_press: &SyncSender<Job>,
) -> std::result::Result<(), (usize, Error)> {
    let (back, free) = sync_channel(blocks);
    for _ in 0..blocks {
        back.send(Vec::new()).expect("there is a place for each");
    }
    let mut number = 0;
    for (n, path) in files.iter().enumerate() {
        let mut file = File::open(path).map_err(|e| (n, e.into()))?;
        let mut rest: Option<Bytes> = None;
        loop {
            // There is always one on its way back: only the rest of the last block is held here.
            let mut memory: Vec<u8> = free.recv().expect("`back` is still here");
            memory.resize(MOST + READ, 0);
            let kept = rest.as_deref().unwrap_or_default();
            memory[..kept.len()].copy_from_slice(kept);
            let from = kept.len();
            let new = timed("read", || read_all(&mut file, &mut memory[from..]));
            let end = from + new.map_err(|e| (n, e.into()))?;
            let is_last = end < memory.len();
            let block = Arc::new(Block {
                memory,
                back: back.clone(),
            });
            let bytes = |range| Bytes {
                block: block.clone(),
                range,
            };
            if to_hash.send(Some(bytes(from..end))).is_err() {
                return Ok(()); // the other side says what went wrong
            }
            let mut start = 0;
            while end - start >= MOST || is_last && start < end {
                let length = timed("cut", || cut(&block.memory[start..end]));
                let job = Job {
                    number,
                    file: n,
                    contents: bytes(start..start + length),
                };
                (number, start) = (number + 1, start + length);
                if to_press.send(job).is_err() {
                    return Ok(());
                }
            }
            if is_last {
                break;
            }
            rest = Some(bytes(start..end));
        }
        if to_hash.send(None).is_err() {
            return Ok(());
        }
    }
    Ok(())
}

/// Read until the buffer is full or the file ends.
fn read_all(file: &mut File, buffer: &mut [u8]) -> io::Result<usize> {
    let mut end = 0;
    while end < buffer.len() {
        match file.read(&mut buffer[end..]) {
            Ok(0) => break,
            Ok(more) => end += more,
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(end)
}

/// The cards of the files. None in between marks the end of each.
fn hash(contents: Receiver<Option<Bytes>>) -> Vec<Card> {
    let mut cards = Vec::new();
    let (mut sum, mut size) = (Hasher::new(), 0);
    for part in contents {
        match part {
            Some(bytes) => {
                timed("hash of the file", || sum.add(&bytes));
                size += bytes.len() as u64;
            }
            None => {
                let id = mem::take(&mut sum).end();
                cards.push(Card { id, size });
                size = 0;
            }
        }
    }
    cards
}

/// Do one piece after the other. When one fails, whoever writes hears of it in its place: everybody waits for that piece.
fn press(
    jobs: &Mutex<Receiver<Job>>,
    next: &AtomicUsize,
    known: &Known,
    pack: Pack,
    done: &SyncSender<Result<(usize, Pressed)>>,
) {
    let mut press = match Press::new() {
        Ok(press) => press,
        Err(error) => return drop(done.send(Err(error.into()))),
    };
    loop {
        let job = jobs.lock().expect("receiving does not panic").recv();
        let Ok(job) = job else {
            return;
        };
        while job.number > next.load(Ordering::Relaxed) + AHEAD {
            sleep(Duration::from_millis(1));
        }
        let id = timed("hashes of pieces", || Id::of(&job.contents));
        let length = job.contents.len();
        let stored = match known.contains_key(&id) {
            true => Ok(Stored::Known),
            false => pack(&mut press, &job.contents).map(|packed| match packed {
                Some(packed) => Stored::Packed(packed),
                None => Stored::Whole(job.contents),
            }),
        };
        let pressed = stored.map(|stored| Pressed {
            file: job.file,
            id,
            length,
            stored,
        });
        let pressed = pressed.map(|pressed| (job.number, pressed));
        if done.send(pressed.map_err(Error::from)).is_err() {
            return;
        }
    }
}

/// Pieces are done in any order and written in that of the files, so that later one request brings many of them.
fn write(
    done: Receiver<Result<(usize, Pressed)>>,
    next: &AtomicUsize,
    known: &Known,
    shelf: &mut Shelf,
    report: Report,
) -> Result<()> {
    let mut early = BTreeMap::new();
    for pressed in done {
        let (number, pressed) = pressed?;
        early.insert(number, pressed);
        while let Some(pressed) = early.remove(&next.load(Ordering::Relaxed)) {
            next.fetch_add(1, Ordering::Relaxed);
            let length = pressed.length as u64;
            shelf.add(pressed, known)?;
            if !report(length) {
                return Err(Error::Stopped);
            }
        }
    }
    Ok(())
}

/// The boxes of one run, and which pieces of which file are in them. Boxes have numbers until they have names.
struct Shelf<'s, 't> {
    folder: &'s Path,
    threads: &'s Scope<'s, 't>,
    open: Option<(u32, Writer)>,
    closing: VecDeque<(u32, ScopedJoinHandle<'s, Result<Made>>)>,
    boxes: Vec<Id>,
    /// The numbers of boxes from before.
    old: HashMap<Id, u32>,
    made: Vec<Made>,
    /// Pieces that this run stored.
    new: HashMap<Id, (u32, u32, u32)>,
    files: Vec<(Vec<Piece>, u64)>,
}

impl<'s, 't> Shelf<'s, 't> {
    fn new(folder: &'s Path, threads: &'s Scope<'s, 't>, files: usize) -> Self {
        Self {
            folder,
            threads,
            open: None,
            closing: VecDeque::new(),
            boxes: Vec::new(),
            old: HashMap::new(),
            made: Vec::new(),
            new: HashMap::new(),
            files: vec![(Vec::new(), 0); files],
        }
    }

    fn add(&mut self, piece: Pressed, known: &Known) -> Result<()> {
        let length = piece.length;
        let (in_box, offset, stored) = match (known.get(&piece.id), self.new.get(&piece.id)) {
            (Some(place), _) => {
                let boxes = &mut self.boxes;
                let number = *self.old.entry(place.in_box).or_insert_with(|| {
                    boxes.push(place.in_box);
                    boxes.len() as u32 - 1
                });
                (number, place.offset, place.stored)
            }
            (None, Some(place)) => *place,
            (None, None) => {
                let stored = match &piece.stored {
                    Stored::Packed(packed) => packed,
                    Stored::Whole(bytes) => &bytes[..],
                    Stored::Known => unreachable!("it is not among the known ones"),
                };
                let place = self.store(piece.id, stored, length)?;
                self.new.insert(piece.id, place);
                self.files[piece.file].1 += length as u64;
                place
            }
        };
        self.files[piece.file].0.push(Piece {
            in_box,
            offset,
            stored,
            length: length as u32,
            id: piece.id,
        });
        Ok(())
    }

    fn store(&mut self, id: Id, stored: &[u8], length: usize) -> Result<(u32, u32, u32)> {
        if self
            .open
            .as_ref()
            .is_some_and(|(_, open)| !open.has_room_for(stored.len()))
        {
            self.close()?;
        }
        if self.open.is_none() {
            self.open = Some((self.boxes.len() as u32, Writer::new(self.folder)?));
            self.boxes.push(Id::default());
        }
        let (number, open) = self.open.as_mut().expect("just opened");
        let offset = open.add(id, stored, length)?;
        Ok((*number, offset, stored.len() as u32))
    }

    /// Bringing a box to the disk takes a moment, in which the next one is filled already.
    fn close(&mut self) -> Result<()> {
        if let Some((number, open)) = self.open.take() {
            let folder = self.folder;
            let closing = self.threads.spawn(move || open.close(folder));
            self.closing.push_back((number, closing));
        }
        self.wait_for(CLOSING)
    }

    fn wait_for(&mut self, left: usize) -> Result<()> {
        while self.closing.len() > left {
            let (number, closing) = self.closing.pop_front().expect("counted");
            let made = closing.join().expect("closing does not panic")?;
            self.boxes[number as usize] = made.id;
            self.made.push(made);
        }
        Ok(())
    }

    fn finish(mut self, cards: Vec<Card>) -> Result<(Vec<Filled>, Vec<Made>)> {
        self.close()?;
        self.wait_for(0)?;
        let mut press = Press::new()?;
        let mut plans = Vec::with_capacity(cards.len());
        for (card, (mut pieces, fresh)) in cards.into_iter().zip(mem::take(&mut self.files)) {
            // Only the boxes that this file needs, in the order in which it does.
            let (mut numbers, mut boxes) = (HashMap::new(), Vec::new());
            for piece in &mut pieces {
                let number = piece.in_box;
                piece.in_box = *numbers.entry(number).or_insert_with(|| {
                    boxes.push(self.boxes[number as usize]);
                    boxes.len() as u32 - 1
                });
            }
            let plan = Plan {
                card,
                boxes,
                pieces,
            };
            let bytes = plan.bytes();
            let stored = press.pack(&bytes)?.unwrap_or_else(|| bytes.clone());
            let place = self.store(Id::of(&bytes), &stored, bytes.len())?;
            plans.push((plan, place, fresh));
        }
        self.close()?;
        self.wait_for(0)?;
        let filled = plans
            .into_iter()
            .map(|(plan, (number, offset, stored), fresh)| {
                let in_box = self.boxes[number as usize];
                Filled {
                    plan,
                    at: Place {
                        in_box,
                        offset,
                        stored,
                    },
                    fresh,
                }
            });
        Ok((filled.collect(), self.made))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::mpsc::channel, thread::spawn};

    /// All others are done sooner or later and wait for the one that failed, with everything that they hold.
    #[test]
    fn a_piece_that_cannot_be_compressed_stops_everything() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("file");
        let mut state = 5u64;
        let noise = std::iter::repeat_with(|| {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            (state >> 56) as u8
        });
        std::fs::write(&path, noise.take(80 << 20).collect::<Vec<u8>>()).unwrap();
        let (sender, answer) = channel();
        spawn(move || {
            let count = AtomicUsize::new(0);
            let pack = |press: &mut Press, bytes: &[u8]| match count.fetch_add(1, Ordering::Relaxed)
            {
                2 => Err(ErrorKind::OutOfMemory.into()),
                _ => press.pack(bytes),
            };
            let done = fill_with(&[&path], folder.path(), &Known::new(), &|_| true, &pack);
            sender.send(done.err()).ok();
        });
        let failure = answer.recv_timeout(Duration::from_secs(60));
        let failure = failure.expect("nobody waits for ever");
        assert!(
            matches!(failure, Some((None, Error::Io(e))) if e.kind() == ErrorKind::OutOfMemory)
        );
    }
}
