//! Putting a file together under another name, from pieces that arrive in any order. What is there already counts, so
//! a file that was interrupted goes on.
use crate::{cut::MOST, times::timed, Error, Hasher, Id, Plan, Press, Report, Result, PIECE};
use std::{
    fs::File,
    io,
    ops::Range,
    path::Path,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Condvar, Mutex, OnceLock,
    },
    thread::{available_parallelism, scope},
};

/// A file on its way. Several threads may add to it at once.
pub struct Part {
    file: File,
    plan: Plan,
    /// Where each piece begins in the file, and at last where the file ends.
    starts: Vec<u64>,
    /// Nothing was there before, so whatever is not written reads as zeros.
    is_new: bool,
    arrived: Mutex<Arrived>,
    news: Condvar,
}

struct Arrived {
    here: Vec<bool>,
    stopped: bool,
}

impl Part {
    /// Go on with the file at `path`, or begin it. Pieces that are in place already are recognized by their contents.
    pub fn open(path: &Path, plan: Plan, report: Report) -> Result<Self> {
        let mut starts = Vec::with_capacity(plan.pieces.len() + 1);
        starts.push(0);
        for piece in &plan.pieces {
            starts.push(starts[starts.len() - 1] + u64::from(piece.length));
        }
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        let before = file.metadata()?.len();
        let part = Self {
            arrived: Mutex::new(Arrived {
                here: vec![false; plan.pieces.len()],
                stopped: false,
            }),
            file,
            plan,
            starts,
            is_new: before == 0,
            news: Condvar::new(),
        };
        part.file.set_len(part.plan.card.size)?;
        if before > 0 {
            part.recognize(before, report)?;
        }
        Ok(part)
    }

    fn recognize(&self, before: u64, report: Report) -> Result<()> {
        let (next, zeros) = (AtomicUsize::new(0), OnceLock::new());
        let work = || -> Result<()> {
            let mut buffer = Vec::new();
            loop {
                let n = next.fetch_add(1, Ordering::Relaxed);
                if n >= self.plan.pieces.len() || self.starts[n + 1] > before {
                    return Ok(());
                }
                let piece = &self.plan.pieces[n];
                let is_here = if self.was_never_written(n) {
                    // It reads as zeros, which are cut into pieces of the largest size.
                    piece.length as usize == MOST
                        && piece.id == *zeros.get_or_init(|| Id::of(&vec![0; MOST]))
                } else {
                    self.read(n, &mut buffer)?;
                    timed("hashes of pieces", || Id::of(&buffer)) == piece.id
                };
                if is_here {
                    self.note(n..n + 1);
                    if !report(piece.length.into()) {
                        return Err(Error::Stopped);
                    }
                }
            }
        };
        let threads = available_parallelism().map_or(1, |n| n.get());
        scope(|scope| {
            let others: Vec<_> = (1..threads).map(|_| scope.spawn(work)).collect();
            let mine = work();
            others
                .into_iter()
                .map(|other| other.join().expect("reading does not panic"))
                .fold(mine, Result::and)
        })
    }

    /// Whether the disk has nothing at all for this piece. Reading it would be as slow as reading real contents, and most of an
    /// interrupted download can be like that. False where the system does not say.
    fn was_never_written(&self, n: usize) -> bool {
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        {
            use rustix::{fs, io::Errno};
            match fs::seek(&self.file, fs::SeekFrom::Data(self.starts[n])) {
                Ok(next) => next >= self.starts[n + 1],
                Err(error) => error == Errno::NXIO, // nothing at all comes after it
            }
        }
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        {
            let _ = n;
            false
        }
    }

    pub fn plan(&self) -> &Plan {
        &self.plan
    }

    /// Where a piece begins in the file.
    pub fn start(&self, piece: usize) -> u64 {
        self.starts[piece]
    }

    /// The pieces that are not in the file yet.
    pub fn missing(&self) -> Vec<usize> {
        let arrived = self.arrived.lock().unwrap();
        (0..arrived.here.len())
            .filter(|&n| !arrived.here[n])
            .collect()
    }

    /// Unpack one piece as a box keeps it, check it, and put it in its place.
    pub fn put(&self, n: usize, stored: &[u8], press: &mut Press) -> Result<()> {
        let piece = &self.plan.pieces[n];
        if stored.len() != piece.stored as usize {
            return Err(Error::Damaged);
        }
        let contents = press.unpack(stored, piece.length as usize)?;
        if timed("hashes of pieces", || Id::of(&contents)) != piece.id {
            return Err(Error::Damaged);
        }
        self.write(&contents, self.starts[n])?;
        self.note(n..n + 1);
        Ok(())
    }

    /// Zeros take no room on the disk, and no time, where the system knows files with holes. Point clouds and raw results
    /// can have a lot of them.
    fn write(&self, bytes: &[u8], at: u64) -> Result<()> {
        if self.is_new && bytes.iter().all(|&byte| byte == 0) {
            return Ok(());
        }
        Ok(timed("write", || write_at(&self.file, bytes, at))?)
    }

    /// Take these pieces, which are one after the other, from `from` on in another file that has them. They are not checked
    /// one by one: `follow` finds out whether that file was what it should have been.
    pub fn copy(
        &self,
        mut pieces: Range<usize>,
        other: &File,
        from: u64,
        report: Report,
    ) -> Result<()> {
        let first = self.starts[pieces.start];
        let mut buffer = Vec::new();
        while !pieces.is_empty() {
            // Several at a time, and never more than a piece may have, so that `follow` can go on meanwhile.
            let at = self.starts[pieces.start];
            let some = pieces
                .clone()
                .take_while(|&n| self.starts[n + 1] - at <= PIECE as u64);
            let next = some.last().expect("one piece is no larger") + 1;
            buffer.resize((self.starts[next] - at) as usize, 0);
            read_at(other, &mut buffer, from + (at - first))?;
            self.write(&buffer, at)?;
            self.note(pieces.start..next);
            pieces.start = next;
            if !report(buffer.len() as u64) {
                return Err(Error::Stopped);
            }
        }
        Ok(())
    }

    /// Hash the file while it arrives, from its beginning to its end, and tell whether it is the one that was wanted.
    /// Returns when all pieces are there, so it needs a thread of its own.
    pub fn follow(&self, report: Report) -> Result<bool> {
        let (mut sum, mut buffer) = (Hasher::new(), Vec::new());
        for n in 0..self.plan.pieces.len() {
            let mut arrived = self.arrived.lock().unwrap();
            while !arrived.here[n] {
                if arrived.stopped {
                    return Err(Error::Stopped);
                }
                arrived = self.news.wait(arrived).unwrap();
            }
            drop(arrived);
            self.read(n, &mut buffer)?;
            timed("hash of the file", || sum.add(&buffer));
            if !report(buffer.len() as u64) {
                return Err(Error::Stopped);
            }
        }
        Ok(sum.end() == self.plan.card.id)
    }

    /// Whatever was written is on the disk when this returns.
    pub fn sync(&self) -> Result<()> {
        Ok(timed("bring to the disk", || self.file.sync_data())?)
    }

    /// Nothing more will arrive.
    pub fn stop(&self) {
        self.arrived.lock().unwrap().stopped = true;
        self.news.notify_all();
    }

    /// Look at every piece again, after the whole turned out to be wrong. The ones that are not what the plan says are
    /// missing again.
    pub fn doubt(&self, report: Report) -> Result<()> {
        self.arrived.lock().unwrap().here.fill(false);
        self.recognize(self.plan.card.size, report)
    }

    fn note(&self, pieces: Range<usize>) {
        self.arrived.lock().unwrap().here[pieces].fill(true);
        self.news.notify_all();
    }

    fn read(&self, n: usize, buffer: &mut Vec<u8>) -> Result<()> {
        buffer.resize(self.plan.pieces[n].length as usize, 0);
        let from = self.starts[n];
        Ok(timed("read", || read_at(&self.file, buffer, from))?)
    }
}

#[cfg(unix)]
pub fn read_at(file: &File, buffer: &mut [u8], at: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(file, buffer, at)
}
#[cfg(unix)]
fn write_at(file: &File, bytes: &[u8], at: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(file, bytes, at)
}

#[cfg(windows)]
pub fn read_at(file: &File, mut buffer: &mut [u8], mut at: u64) -> io::Result<()> {
    while !buffer.is_empty() {
        match std::os::windows::fs::FileExt::seek_read(file, buffer, at)? {
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            read => {
                buffer = &mut buffer[read..];
                at += read as u64;
            }
        }
    }
    Ok(())
}
#[cfg(windows)]
fn write_at(file: &File, mut bytes: &[u8], mut at: u64) -> io::Result<()> {
    while !bytes.is_empty() {
        let written = std::os::windows::fs::FileExt::seek_write(file, bytes, at)?;
        bytes = &bytes[written..];
        at += written as u64;
    }
    Ok(())
}
