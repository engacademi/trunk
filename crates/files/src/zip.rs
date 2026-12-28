//! Reads single files out of a ZIP archive.
use std::io::{Read, Seek, SeekFrom};

pub struct Entry {
    pub name: String,
    method: u16,
    sum: u32,
    packed: u64,
    start: u64,
}

fn number(bytes: &[u8], at: usize, size: usize) -> Option<u64> {
    let bytes = bytes.get(at..at + size)?;
    Some(
        bytes
            .iter()
            .rev()
            .fold(0, |all, &byte| all << 8 | u64::from(byte)),
    )
}

/// The table of contents. `None` when this is no archive, or one that is damaged.
pub fn entries(archive: &mut (impl Read + Seek)) -> Option<Vec<Entry>> {
    // The table is named by a record at the very end, after which only a comment may follow.
    let end = archive.seek(SeekFrom::End(0)).ok()?;
    let from = end.saturating_sub(65_557);
    let mut tail = Vec::new();
    archive.seek(SeekFrom::Start(from)).ok()?;
    archive.take(65_557).read_to_end(&mut tail).ok()?;
    let record = tail.windows(4).rposition(|four| four == b"PK\x05\x06")?;
    let comment = number(&tail, record + 20, 2)? as usize;
    tail.get(record + 22..record + 22 + comment)?;
    let (size, start) = (
        number(&tail, record + 12, 4)?,
        number(&tail, record + 16, 4)?,
    );
    let mut table = Vec::new();
    archive.seek(SeekFrom::Start(start)).ok()?;
    archive.take(size).read_to_end(&mut table).ok()?;
    let (mut found, mut at) = (Vec::new(), 0);
    for _ in 0..number(&tail, record + 10, 2)? {
        if !table.get(at..)?.starts_with(b"PK\x01\x02") {
            return None;
        }
        let length = |field: usize| number(&table, at + field, 2).map(|length| length as usize);
        let name = table.get(at + 46..at + 46 + length(28)?)?;
        found.push(Entry {
            name: String::from_utf8_lossy(name).into_owned(),
            method: number(&table, at + 10, 2)? as u16,
            sum: number(&table, at + 16, 4)? as u32,
            packed: number(&table, at + 20, 4)?,
            start: number(&table, at + 42, 4)?,
        });
        at += 46 + length(28)? + length(30)? + length(32)?;
    }
    Some(found)
}

impl Entry {
    /// The whole file. `None` when it is larger than `most` or is not what was packed.
    pub fn read(&self, archive: &mut (impl Read + Seek), most: u64) -> Option<Vec<u8>> {
        let (mut bytes, mut sum) = (Vec::new(), flate2::Crc::new());
        let mut data = self.open(archive)?.take(most + 1);
        data.read_to_end(&mut bytes).ok()?;
        sum.update(&bytes);
        (bytes.len() as u64 <= most && sum.sum() == self.sum).then_some(bytes)
    }
    /// The file, unpacked while it is read.
    pub fn open<'a>(&self, archive: &'a mut (impl Read + Seek)) -> Option<Box<dyn Read + 'a>> {
        let mut head = [0; 30];
        archive.seek(SeekFrom::Start(self.start)).ok()?;
        archive.read_exact(&mut head).ok()?;
        let skip = number(&head, 26, 2)? + number(&head, 28, 2)?;
        archive.seek(SeekFrom::Current(skip as i64)).ok()?;
        let packed = archive.take(self.packed);
        match self.method {
            0 => Some(Box::new(packed)),
            8 => Some(Box::new(flate2::read::DeflateDecoder::new(packed))),
            _ => None,
        }
    }
}
