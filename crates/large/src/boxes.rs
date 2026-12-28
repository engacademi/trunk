//! A box: up to 32 MiB of pieces and a list of them, in one object that is called by its SHA-256 and never changes.
use crate::{times::timed, Error, Hasher, Id, Result, BOX, PIECE};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
};
use tempfile::NamedTempFile;

const START: &[u8; 8] = b"TRUNKBOX";
const END: &[u8; 8] = b"BOXINDEX";
const VERSION: u8 = 1;
/// What comes before the pieces, what the list has for each of them, and what comes after the list.
pub(crate) const HEAD: usize = 28;
const ENTRY: usize = 44;
const TAIL: usize = 12;
/// The upper 8 bits of a stored length are the form of the piece. 0 is the only one so far.
const LENGTH_BITS: u32 = 24;

/// One piece, as the list of its box has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: Id,
    pub offset: u32,
    pub stored: u32,
    pub length: u32,
}

/// Whether a place and two lengths, which somebody else wrote, can be true.
pub(crate) fn check(offset: u32, stored: u32, length: u32) -> Result<()> {
    if stored >> LENGTH_BITS != 0 {
        return Err(Error::Newer);
    }
    let end = offset as usize + stored as usize;
    if stored == 0
        || stored > length
        || length as usize > PIECE
        || (offset as usize) < HEAD
        || end > BOX - ENTRY - TAIL
    {
        return Err(Error::Damaged);
    }
    Ok(())
}

/// What the first bytes of a box say about the rest: whether anybody without a key can read it.
pub fn check_head(head: &[u8]) -> Result<()> {
    if head.len() < HEAD || !head.starts_with(START) {
        return Err(Error::Damaged);
    }
    match (head[8], head[9], &head[10..12], &head[12..HEAD]) {
        (VERSION, 0, [0, 0], [0, ..]) => Ok(()),
        (VERSION, 1, [0, 0], _) => Err(Error::Encrypted),
        _ => Err(Error::Newer),
    }
}

/// A box that is being filled, under a name of its own until its contents are known.
pub(crate) struct Writer {
    part: NamedTempFile,
    at: usize,
    entries: Vec<Entry>,
}

/// A box on this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Made {
    pub id: Id,
    pub size: u64,
}

impl Writer {
    pub fn new(folder: &Path) -> Result<Self> {
        let mut new = Self {
            part: NamedTempFile::new_in(folder)?,
            at: 0,
            entries: Vec::new(),
        };
        let mut head = [0; HEAD];
        head[..8].copy_from_slice(START);
        head[8] = VERSION;
        new.write(&head)?;
        Ok(new)
    }

    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        timed("write", || self.part.write_all(bytes))?;
        self.at += bytes.len();
        Ok(())
    }

    /// The hash of everything that is in the file now.
    fn id(&mut self) -> Result<Id> {
        let (mut sum, mut buffer) = (Hasher::new(), vec![0; 1 << 20]);
        let file = self.part.as_file_mut();
        file.seek(SeekFrom::Start(0))?;
        loop {
            match file.read(&mut buffer)? {
                0 => return Ok(sum.end()),
                some => sum.add(&buffer[..some]),
            }
        }
    }

    pub fn has_room_for(&self, stored: usize) -> bool {
        self.at + stored + (self.entries.len() + 1) * ENTRY + TAIL <= BOX
    }

    /// Returns the place of the piece.
    pub fn add(&mut self, id: Id, stored: &[u8], length: usize) -> Result<u32> {
        let offset = self.at as u32;
        self.write(stored)?;
        self.entries.push(Entry {
            id,
            offset,
            stored: stored.len() as u32,
            length: length as u32,
        });
        Ok(offset)
    }

    /// Write the list and give the box its name. It is on the disk, and not only on its way there, when this returns. Whoever
    /// fills boxes does this in a thread of its own, because it takes as long as filling the next one.
    pub fn close(mut self, folder: &Path) -> Result<Made> {
        let mut list = Vec::with_capacity(self.entries.len() * ENTRY + TAIL);
        for entry in &self.entries {
            list.extend(entry.id.0);
            for number in [entry.offset, entry.stored, entry.length] {
                list.extend(number.to_le_bytes());
            }
        }
        list.extend((self.entries.len() as u32).to_le_bytes());
        list.extend(END);
        self.write(&list)?;
        let made = Made {
            id: timed("hashes of boxes", || self.id())?,
            size: self.at as u64,
        };
        timed("bring to the disk", || self.part.as_file().sync_all())?;
        // The same contents have the same name, so one that is there already is this one.
        self.part
            .persist(folder.join(made.id.to_string()))
            .map_err(|e| e.error)?;
        Ok(made)
    }
}

/// The pieces of a box, from the list at its end.
pub fn list(file: &mut File) -> Result<Vec<Entry>> {
    let size = file.metadata()?.len();
    if size > BOX as u64 || size < (HEAD + TAIL) as u64 {
        return Err(Error::Damaged);
    }
    let mut head = [0; HEAD];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut head)?;
    check_head(&head)?;
    let mut tail = [0; TAIL];
    file.seek(SeekFrom::End(-(TAIL as i64)))?;
    file.read_exact(&mut tail)?;
    let count = u32::from_le_bytes(tail[..4].try_into().expect("4 bytes")) as usize;
    let room = size as usize - HEAD - TAIL;
    if &tail[4..] != END || count > room / ENTRY {
        return Err(Error::Damaged);
    }
    let mut bytes = vec![0; count * ENTRY];
    file.seek(SeekFrom::End(-((TAIL + bytes.len()) as i64)))?;
    file.read_exact(&mut bytes)?;
    let end = (HEAD + room - bytes.len()) as u64;
    let (entries, _) = bytes.as_chunks::<ENTRY>();
    entries
        .iter()
        .map(|entry| {
            let number =
                |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().expect("4 bytes"));
            let (offset, stored, length) = (number(32), number(36), number(40));
            check(offset, stored, length)?;
            if u64::from(offset) + u64::from(stored) > end {
                return Err(Error::Damaged);
            }
            Ok(Entry {
                id: Id(entry[..32].try_into().expect("32 bytes")),
                offset,
                stored,
                length,
            })
        })
        .collect()
}
