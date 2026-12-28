//! A ZIP of a revision with its large files. Git makes one with their cards, following the rules of the project, and this
//! puts the contents where the cards are. Sizes and places are 64 bits wide where they have to be.
use super::*;
use flate2::{write::DeflateEncoder, Compression, Crc};
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
};

const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
const END_64: u32 = 0x0606_4b50;
const END_64_PLACE: u32 = 0x0706_4b50;
const WIDE: u32 = u32::MAX;
/// The version of the format that knows 64-bit numbers.
const VERSION_64: u16 = 45;
const DEFLATED: u16 = 8;
/// Names are UTF-8.
const UTF_8: u16 = 1 << 11;

/// One file in the list at the end of a ZIP.
struct Listed {
    made_by: u16,
    version: u16,
    flags: u16,
    method: u16,
    time: [u8; 4],
    sum: u32,
    packed: u64,
    size: u64,
    name: Vec<u8>,
    extra: Vec<u8>,
    comment: Vec<u8>,
    inside: [u8; 6],
    place: u64,
}

fn broken() -> Error {
    "Git made a ZIP that Trunk cannot read. Update Git and try again.".into()
}

struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let (found, rest) = self.0.split_at_checked(count).ok_or_else(broken)?;
        self.0 = rest;
        Ok(found)
    }
    fn two(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(
            self.take(2)?.try_into().expect("2 bytes"),
        ))
    }
    fn four(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(
            self.take(4)?.try_into().expect("4 bytes"),
        ))
    }
    fn eight(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(
            self.take(8)?.try_into().expect("8 bytes"),
        ))
    }
}

impl Listed {
    fn read(bytes: &mut Bytes) -> Result<Self> {
        if bytes.four()? != CENTRAL {
            return Err(broken());
        }
        let (made_by, version, flags, method) =
            (bytes.two()?, bytes.two()?, bytes.two()?, bytes.two()?);
        let time = bytes.take(4)?.try_into().expect("4 bytes");
        let (sum, packed, size) = (bytes.four()?, bytes.four()?, bytes.four()?);
        let lengths = [bytes.two()?, bytes.two()?, bytes.two()?].map(usize::from);
        bytes.take(2)?; // the disk it is on
        let inside = bytes.take(6)?.try_into().expect("6 bytes");
        let place = bytes.four()?;
        let name = bytes.take(lengths[0])?.to_vec();
        let mut fields = Bytes(bytes.take(lengths[1])?);
        let mut listed = Self {
            made_by,
            version,
            flags,
            method,
            time,
            sum,
            packed: packed.into(),
            size: size.into(),
            name,
            extra: Vec::new(),
            comment: bytes.take(lengths[2])?.to_vec(),
            inside,
            place: place.into(),
        };
        while !fields.0.is_empty() {
            let (id, length) = (fields.two()?, fields.two()?);
            let field = fields.take(length.into())?;
            if id == 1 {
                let mut wide = Bytes(field);
                for number in [&mut listed.size, &mut listed.packed, &mut listed.place] {
                    if *number == u64::from(WIDE) {
                        *number = wide.eight()?;
                    }
                }
            } else {
                listed.extra.extend(id.to_le_bytes());
                listed.extra.extend(length.to_le_bytes());
                listed.extra.extend(field);
            }
        }
        Ok(listed)
    }

    fn write(&self, out: &mut Vec<u8>) {
        let numbers = [self.size, self.packed, self.place];
        let wide: Vec<u8> = numbers
            .iter()
            .filter(|n| **n >= u64::from(WIDE))
            .flat_map(|n| n.to_le_bytes())
            .collect();
        let narrow = numbers.map(|n| u32::try_from(n).unwrap_or(WIDE));
        let mut extra = Vec::new();
        if !wide.is_empty() {
            extra.extend(1u16.to_le_bytes());
            extra.extend((wide.len() as u16).to_le_bytes());
            extra.extend(&wide);
        }
        extra.extend(&self.extra);
        let version = if wide.is_empty() {
            self.version
        } else {
            self.version.max(VERSION_64)
        };
        out.extend(CENTRAL.to_le_bytes());
        for number in [self.made_by, version, self.flags, self.method] {
            out.extend(number.to_le_bytes());
        }
        out.extend(self.time);
        for number in [self.sum, narrow[1], narrow[0]] {
            out.extend(number.to_le_bytes());
        }
        for length in [self.name.len(), extra.len(), self.comment.len(), 0] {
            out.extend((length as u16).to_le_bytes());
        }
        out.extend(self.inside);
        out.extend(narrow[2].to_le_bytes());
        out.extend(&self.name);
        out.extend(extra);
        out.extend(&self.comment);
    }
}

/// The list of a ZIP, where it begins, and the comment of the whole.
fn list(zip: &mut File) -> Result<(Vec<Listed>, u64, Vec<u8>)> {
    let length = zip.seek(SeekFrom::End(0))?;
    let last = length.min(22 + 0xffff + 20);
    let mut tail = vec![0; last as usize];
    zip.seek(SeekFrom::Start(length - last))?;
    zip.read_exact(&mut tail)?;
    let at = (0..tail.len().saturating_sub(21))
        .rev()
        .find(|&at| tail[at..at + 4] == END.to_le_bytes())
        .ok_or_else(broken)?;
    let mut end = Bytes(&tail[at + 10..]);
    let (mut count, mut size, mut start) = (
        u64::from(end.two()?),
        u64::from(end.four()?),
        u64::from(end.four()?),
    );
    let comment = usize::from(end.two()?);
    let comment = end.take(comment)?.to_vec();
    let place = at.checked_sub(20).map(|at| &tail[at..at + 20]);
    if let Some(place) = place.filter(|place| place[..4] == END_64_PLACE.to_le_bytes()) {
        let mut wide = [0; 56];
        zip.seek(SeekFrom::Start(u64::from_le_bytes(
            place[8..16].try_into().expect("8 bytes"),
        )))?;
        zip.read_exact(&mut wide)?;
        let mut wide = Bytes(&wide[32..]);
        (count, size, start) = (wide.eight()?, wide.eight()?, wide.eight()?);
    }
    if start.checked_add(size).is_none_or(|end| end > length) {
        return Err(broken());
    }
    let mut bytes = vec![0; size as usize];
    zip.seek(SeekFrom::Start(start))?;
    zip.read_exact(&mut bytes)?;
    let mut bytes = Bytes(&bytes);
    let listed = (0..count)
        .map(|_| Listed::read(&mut bytes))
        .collect::<Result<Vec<_>>>()?;
    Ok((listed, start, comment))
}

/// Counts and sums what goes through it.
struct Counting<'a, R> {
    inner: R,
    sum: Crc,
    task: &'a Task,
    done: &'a mut u64,
    total: u64,
}

impl<R: Read> Read for Counting<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.task.is_cancelled() {
            return Err(io::Error::other("Stopped. Nothing was changed."));
        }
        let read = self.inner.read(buffer)?;
        self.sum.update(&buffer[..read]);
        *self.done += read as u64;
        self.task.step(Stage::Saving, *self.done, self.total);
        Ok(read)
    }
}

/// Copy a ZIP that Git made to `out`, with `files` in the place of their cards.
pub(crate) fn with_files(
    zip: &mut File,
    out: &mut File,
    files: &HashMap<Vec<u8>, PathBuf>,
    task: &Task,
) -> Result<()> {
    let (mut listed, end, comment) = list(zip)?;
    // Every file reaches to where the next one begins.
    let mut places: Vec<u64> = listed.iter().map(|file| file.place).chain([end]).collect();
    places.sort_unstable();
    let mut at = 0;
    for file in listed
        .iter_mut()
        .filter(|file| !files.contains_key(&file.name))
    {
        let next = places[places.partition_point(|&place| place <= file.place)];
        zip.seek(SeekFrom::Start(file.place))?;
        let copied = io::copy(&mut (&mut *zip).take(next - file.place), out)?;
        file.place = at;
        at += copied;
    }
    let mut total = 0;
    for path in files.values() {
        total += path.metadata()?.len();
    }
    let mut done = 0;
    for file in &mut listed {
        let Some(path) = files.get(&file.name) else {
            continue;
        };
        file.place = at;
        file.flags &= UTF_8;
        (file.method, file.version) = (DEFLATED, VERSION_64);
        // The sum and both sizes are only known at the end. They are written over these.
        let mut head = Vec::new();
        head.extend(LOCAL.to_le_bytes());
        for number in [file.version, file.flags, file.method] {
            head.extend(number.to_le_bytes());
        }
        head.extend(file.time);
        head.extend([0; 4]);
        head.extend([0xff; 8]);
        head.extend((file.name.len() as u16).to_le_bytes());
        head.extend(20u16.to_le_bytes());
        head.extend(&file.name);
        head.extend(1u16.to_le_bytes());
        head.extend(16u16.to_le_bytes());
        head.extend([0; 16]);
        out.write_all(&head)?;
        let mut source = Counting {
            inner: File::open(path)?,
            sum: Crc::new(),
            task,
            done: &mut done,
            total,
        };
        let mut encoder = DeflateEncoder::new(
            io::BufWriter::with_capacity(1 << 20, &mut *out),
            Compression::fast(),
        );
        let mut buffer = vec![0; 1 << 20];
        loop {
            match source.read(&mut buffer)? {
                0 => break,
                read => encoder.write_all(&buffer[..read])?,
            }
        }
        encoder.finish()?.flush()?;
        let next = out.stream_position()?;
        file.sum = source.sum.sum();
        file.size = path.metadata()?.len();
        file.packed = next - at - head.len() as u64;
        out.seek(SeekFrom::Start(at + 14))?;
        out.write_all(&file.sum.to_le_bytes())?;
        out.seek(SeekFrom::Start(at + head.len() as u64 - 16))?;
        out.write_all(&[file.size.to_le_bytes(), file.packed.to_le_bytes()].concat())?;
        out.seek(SeekFrom::Start(next))?;
        at = next;
    }
    let mut tail = Vec::new();
    listed.iter().for_each(|file| file.write(&mut tail));
    let (count, size) = (listed.len() as u64, tail.len() as u64);
    let is_wide = count >= 0xffff || size >= WIDE.into() || at >= WIDE.into();
    if is_wide {
        tail.extend(END_64.to_le_bytes());
        tail.extend(44u64.to_le_bytes());
        tail.extend([VERSION_64.to_le_bytes(), VERSION_64.to_le_bytes()].concat());
        tail.extend([0; 8]);
        for number in [count, count, size, at] {
            tail.extend(number.to_le_bytes());
        }
        tail.extend(END_64_PLACE.to_le_bytes());
        tail.extend([0; 4]);
        tail.extend((at + size).to_le_bytes());
        tail.extend(1u32.to_le_bytes());
    }
    tail.extend(END.to_le_bytes());
    tail.extend([0; 4]);
    let count = u16::try_from(count).unwrap_or(u16::MAX);
    tail.extend([count.to_le_bytes(), count.to_le_bytes()].concat());
    for number in [size, at] {
        tail.extend(u32::try_from(number).unwrap_or(WIDE).to_le_bytes());
    }
    tail.extend((comment.len() as u16).to_le_bytes());
    tail.extend(comment);
    out.write_all(&tail)?;
    Ok(())
}
